//! Resolve a trusted selection against the pinned, already loaded workcell.
use super::{fail, Execution, Feedback, Interactive};
use crate::{observation::ObservationRequest, Error};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Host selection. Never take this from a model-generated action.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    /// Persistent world identity.
    pub world_id: String,
    /// Current run, independent of the runtime epoch.
    pub run_id: String,
    /// Exact placed copy to control.
    pub instance_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Controls {
    world_id: String,
    run_id: String,
    scene_id: String,
    scene_revision: u64,
    pub(crate) instances: BTreeMap<String, Target>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    asset_id: String,
    asset_version: u64,
    source_digest: String,
    pub(crate) body: String,
    pub(crate) axis: String,
    // A fixed mount can own multiple sibling actuators. The primary axis
    // still has to be on the named link beneath that mount.
    primary_link: Option<String>,
    #[serde(default)]
    pub(crate) additional_axes: BTreeMap<String, String>,
    action: String,
}

impl Target {
    pub(crate) fn drives(&self) -> impl Iterator<Item = (&String, &String)> {
        std::iter::once((&self.axis, self.primary_link.as_ref().unwrap_or(&self.body)))
            .chain(&self.additional_axes)
    }
}

impl Controls {
    pub(crate) fn read(value: &Value) -> Result<Self, Error> {
        serde_json::from_value(value.clone()).map_err(|_| fail("Invalid instance controls"))
    }

    fn resolve(
        &self,
        request: &ObservationRequest,
        selection: &Selection,
        actions: &mut BTreeSet<String>,
    ) -> Result<Value, Error> {
        let scene = &request.scene;
        crate::identifier(&self.world_id, "world_id")?;
        crate::identifier(&self.run_id, "run_id")?;
        if self.world_id != selection.world_id
            || self.run_id != selection.run_id
            || self.scene_id != scene.id
            || self.scene_revision != scene.revision
            || request.identity.runtime_revision != 0
        {
            return Err(fail("Wrong world, run or scene revision"));
        }
        let mut bodies = BTreeSet::new();
        let mut axes = BTreeSet::new();
        let mut commands = BTreeSet::new();
        for (id, target) in &self.instances {
            let placed = scene
                .instances
                .iter()
                .find(|i| &i.id == id)
                .ok_or_else(|| fail("Missing controlled instance"))?;
            if placed.asset_id != target.asset_id
                || placed.asset_version != Some(target.asset_version)
                || placed.cloud_version_id.is_some()
                || !scene.assets.iter().any(|a| {
                    a.id == placed.asset_id
                        && a.filesystem_version == placed.asset_version
                        && a.source_digest == target.source_digest
                })
            {
                return Err(fail("Instance asset pin changed"));
            }
            let mut owners = scene.dependencies.iter().filter(|d| {
                &d.instance_id == id && d.kind == crate::dependencies::DependencyKind::Runtime
            });
            if !owners
                .next()
                .and_then(|d| d.runtime_owner.as_ref())
                .is_some_and(|owner| {
                    owner.epoch == request.identity.epoch && owner.machine_id == *id
                })
                || owners.next().is_some()
            {
                return Err(fail("Missing, ambiguous or stale runtime owner"));
            }
            if !bodies.insert(&target.body)
                || target.drives().any(|(axis, _)| !axes.insert(axis))
                || !commands.insert(&target.action)
                || !actions.contains(&target.action)
                || request
                    .scope
                    .bodies
                    .get(id)
                    .is_some_and(|body| body != &target.body)
            {
                return Err(fail("Conflicting instance control or observation"));
            }
        }
        let id = &selection.instance_id;
        let target = self
            .instances
            .get(id)
            .ok_or_else(|| fail("Unknown control instance"))?;
        if request.scope.bodies.get(id) != Some(&target.body)
            || request.scope.axes.len() != target.drives().count()
            || target
                .drives()
                .any(|(axis, _)| !request.scope.axes.contains(axis))
            || request.scope.tcp_site.is_some()
            || !request.scope.gripper_axes.is_empty()
        {
            return Err(fail(
                "Expected selected instance and its single position axis plus all declared additional axes",
            ));
        }
        actions.retain(|action| action == &target.action);
        Ok(self.describe(request, id, target))
    }

    fn describe(&self, request: &ObservationRequest, id: &str, target: &Target) -> Value {
        let scene = &request.scene;
        json!({"world_id": self.world_id, "run_id": self.run_id, "scene_id": scene.id,
            "scene_revision": scene.revision, "instance_id":id, "body":target.body,
            "axis":target.axis, "asset_id":target.asset_id, "asset_version":target.asset_version,
            "source_digest":target.source_digest, "epoch":request.identity.epoch,
            "configuration_sha256":request.identity.configuration_sha256})
    }
}

impl Execution {
    /// Start the native or WASM scheduler with the same immutable host scope.
    pub fn for_observation(
        package: &Value,
        config: &Value,
        timestep: f64,
        initial: Feedback,
        request: &ObservationRequest,
    ) -> Result<Self, Error> {
        // An observation scope names visible bodies, but does not bind joint
        // displacements to a continuous scene path. Never run it unguarded.
        if request.scene.non_penetration.is_some() {
            return Err(Error::new(
                "NON_PENETRATION_BINDING",
                "scene.non_penetration",
                "Protected scenes require a guarded task with explicit position bindings",
            ));
        }
        let observation = request.project(config, &initial)?;
        let mut actions: BTreeSet<String> =
            serde_json::from_value(config["interactive_actions"].clone())
                .map_err(|_| fail("Invalid interactive action authorization"))?;
        let controls = config
            .get("instance_controls")
            .map(Controls::read)
            .transpose()?;
        let target = match (&controls, &request.scope.control) {
            (None, None) if request.scope.agent_instances.is_empty() => None,
            (Some(table), Some(selection)) => {
                Some(table.resolve(request, selection, &mut actions)?)
            }
            _ => {
                return Err(fail(
                    "Instance controls and selection must be supplied together",
                ))
            }
        };
        let session = Interactive {
            program: None,
            batch: None,
            sequence: None,
            transfer: None,
            inventory: None,
            stock: super::stock::Stock::bind(config, &observation)?,
            production: None,
            agents: Default::default(),
            lineage: vec![],
            epoch: request.identity.epoch.clone(),
            revision: 0,
            pause_revisions: vec![],
            definitions: vec![],
            requests: BTreeMap::new(),
            active: None,
            allowed_axes: request.scope.axes.clone(),
            allowed_actions: actions,
            target,
        };
        let mut execution = Self::start_interactive(package, config, timestep, initial, session)?;
        request.validate_manipulation_capabilities(&execution.interactive_capabilities()?)?;
        if let Some(table) = controls {
            execution.prepare_agents(config, request, &observation, &table)?;
        }
        if let Some(opening) = config.get("live_inventory") {
            let session = execution
                .interactive
                .as_mut()
                .ok_or_else(|| fail("Expected interactive workcell"))?;
            if session.target.is_none()
                || session.stock.is_some()
                || config.get("live_factory").is_some()
            {
                return Err(fail(
                    "Live inventory requires exclusive ownership on a pinned workcell",
                ));
            }
            session.inventory = Some(crate::factory::inventory::Live::bind(opening, |id| {
                session.agents.choices.contains_key(id)
            })?);
        }
        if config.get("live_transfer").is_some() {
            let session = execution
                .interactive
                .as_mut()
                .ok_or_else(|| fail("Expected interactive transfer"))?;
            let inv = session
                .inventory
                .as_mut()
                .ok_or_else(|| fail("Transfer requires live inventory"))?;
            session.transfer = Some(super::transfer::Transfer::bind(
                config,
                inv,
                &execution.feedback,
            )?);
        }
        if let Some(batch) = config.get("live_batch") {
            execution.bind_batch(batch)?;
        }
        if let Some(factory) = config.get("live_factory") {
            let session = execution
                .interactive
                .as_mut()
                .ok_or_else(|| fail("Expected interactive workcell"))?;
            if session.target.is_none() {
                return Err(fail("Live factory requires pinned instances"));
            }
            let production = crate::factory::live::Live::bind(factory, |id, goal| {
                let binding = session
                    .agents
                    .choices
                    .get(id)
                    .ok_or_else(|| fail("Unauthorized factory machine"))?;
                super::validate_invocation(
                    &session.definitions,
                    &execution.axes,
                    &execution.feedback,
                    binding.invocation(Position::Axes(goal.clone()))?,
                )?;
                Ok(())
            })?;
            session.production = Some(production);
        }
        if super::sequence::pinned(config) {
            if super::sequence::PROFILES
                .iter()
                .filter(|p| config.get(p.input).is_some())
                .count()
                != 1
                || [
                    "live_program",
                    "cartesian",
                    "live_inventory",
                    "live_factory",
                    "live_batch",
                    "live_transfer",
                ]
                .iter()
                .any(|key| config.get(key).is_some())
            {
                return Err(fail("Expected one exclusive position sequence"));
            }
            if let Some(raw) = config.get("live_production") {
                execution.bind_production(raw)?;
            }
            if let Some(raw) = config.get("live_assembly") {
                execution.bind_assembly(raw)?;
            }
            if let Some(raw) = config.get("live_process") {
                execution.bind_process(raw)?;
            }
            if let Some(raw) = config.get("live_routing") {
                execution.bind_routing(raw)?;
            }
            if let Some(raw) = config.get("live_assay") {
                execution.bind_assay(raw)?;
            }
        }
        if config.get("live_program").is_some() {
            let program = super::program::Program::bind(&execution, config, request, observation)?;
            execution.interactive.as_mut().unwrap().program = Some(Box::new(program));
        }
        Ok(execution)
    }
}

/// Absolute positions in declared units. Scalars only apply to single-axis machines.
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Position {
    /// Legacy scalar goal.
    Scalar(f64),
    /// Complete vector keyed by axis ID.
    Axes(BTreeMap<String, f64>),
}

/// Commands from the trusted host. A goal cannot specify a machine or an actuator.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum AgentCommand {
    /// List authorized machine copies without changing execution.
    Discover,
    /// Bind the selected instance at the displayed runtime revision.
    Attach {
        /// Stable scene instance ID.
        instance_id: String,
        /// Unique host-generated session nonce.
        nonce: String,
        /// Runtime revision seen by the host.
        revision: u64,
    },
    /// Return the active axis reading before requesting a model decision.
    Observe {
        /// Current session handle.
        session_id: String,
    },
    /// Submit a goal in the axis's declared units.
    Goal {
        /// Opaque handle returned at attachment.
        session_id: String,
        /// Revision at which the policy observed the machine.
        revision: u64,
        /// Desired absolute position.
        position: Position,
    },
    /// Check every waypoint before allowing the host to begin playback.
    ValidateProgram {
        /// Current attachment.
        session_id: String,
        /// Current runtime revision.
        revision: u64,
        /// Ordered absolute waypoints.
        steps: Vec<Position>,
    },
    /// Release an idle session or cancel an in-flight run.
    Stop {
        /// Opaque handle returned at attachment.
        session_id: String,
    },
}

#[derive(Clone, Default)]
pub(super) struct Agents {
    pub(super) choices: BTreeMap<String, Binding>,
    pub(super) active: Option<Binding>,
    generation: u64,
}

#[derive(Clone)]
pub(super) struct Binding {
    pub(super) target: Value,
    pub(super) action: String,
    pub(super) parameters: BTreeMap<String, String>,
}

impl Binding {
    pub(super) fn invocation(&self, position: Position) -> Result<super::Invocation, Error> {
        let mut parameters = BTreeMap::new();
        for (axis, key) in &self.parameters {
            let value = match &position {
                Position::Scalar(v) if self.parameters.len() == 1 => Some(*v),
                Position::Axes(map) if map.len() == self.parameters.len() => map.get(axis).copied(),
                _ => None,
            }
            .ok_or_else(|| fail("Expected a complete position for the bound axes"))?;
            parameters.insert(key.clone(), value);
        }
        Ok(super::Invocation {
            action_id: self.action.clone(),
            parameters,
        })
    }
}

impl Execution {
    // Capture the eligible bindings at the verified neutral pose. Never recompute
    // placement from a moving body or create another execution to try a selection.
    fn prepare_agents(
        &mut self,
        config: &Value,
        request: &ObservationRequest,
        observation: &crate::observation::Observation,
        controls: &Controls,
    ) -> Result<(), Error> {
        let session = self
            .interactive
            .as_mut()
            .ok_or_else(|| fail("Not interactive"))?;
        let selection = request
            .scope
            .control
            .as_ref()
            .ok_or_else(|| fail("Missing selection"))?;
        let mut ids = request.scope.agent_instances.clone();
        ids.insert(selection.instance_id.clone());
        for id in ids {
            let declared = controls
                .instances
                .get(&id)
                .ok_or_else(|| fail("Unknown agent instance"))?;
            let mut target = controls.describe(request, &id, declared);
            let origin = request.scene.world_point(&id, [0.; 3])?;
            let measured = observation
                .objects
                .get(&id)
                .and_then(|o| o.body_origin_scene_m)
                .ok_or_else(|| fail("Missing selected body origin"))?;
            if origin
                .iter()
                .zip(measured)
                .any(|(a, b)| (a - b).abs() > 1e-8)
            {
                return Err(fail("Selected body is not at the authored origin"));
            }
            let Some(action) = session
                .definitions
                .iter()
                .find(|a| a.action_id == declared.action)
            else {
                return Err(fail("Unknown agent action"));
            };
            if action.handler != "move"
                || action.parameters.len() != declared.drives().count()
                || action.parameter_axes.len() != action.parameters.len()
                || !action.targets.is_empty()
                || !action.completion.positions
                || action.completion.timeout_s > 30.0
            {
                continue;
            }
            let mut parameters = BTreeMap::new();
            let mut descriptors = vec![];
            let mut minima = BTreeMap::new();
            for (id, body) in declared.drives() {
                let axis = self
                    .axes
                    .iter()
                    .find(|a| &a.axis_id == id)
                    .ok_or_else(|| fail("Unknown agent axis"))?;
                let (key, p) = action
                    .parameters
                    .iter()
                    .find(|(k, _)| action.parameter_axes.get(*k) == Some(id))
                    .ok_or_else(|| fail("Agent action does not match declared axes"))?;
                if p.minimum > p.maximum || p.minimum < axis.minimum || p.maximum > axis.maximum {
                    return Err(fail("Invalid agent limits"));
                }
                let unit = config["definition"]["axes"]
                    .as_array()
                    .and_then(|axes| axes.iter().find(|a| a["axis_id"] == *id))
                    .and_then(|a| a["unit"].as_str())
                    .ok_or_else(|| fail("Missing axis unit"))?;
                parameters.insert(id.clone(), key.clone());
                minima.insert(key.clone(), p.minimum);
                descriptors.push(json!({"axis":id,"body":body,"minimum":p.minimum,"maximum":p.maximum,"unit":unit}));
            }
            super::validate_invocation(
                &session.definitions,
                &self.axes,
                &self.feedback,
                super::Invocation {
                    action_id: declared.action.clone(),
                    parameters: minima,
                },
            )?;
            for field in ["minimum", "maximum", "unit"] {
                target[field] = descriptors[0][field].clone();
            }
            target["axes"] = Value::Array(descriptors);
            session.agents.choices.insert(
                id,
                Binding {
                    target,
                    action: declared.action.clone(),
                    parameters,
                },
            );
        }
        Ok(())
    }

    /// Apply a local position policy to the already loaded interactive execution.
    /// The worker advances accepted commands and consumes the normal measured receipts.
    pub fn agent_command(&mut self, command: AgentCommand) -> Result<Value, Error> {
        let session = self
            .interactive
            .as_mut()
            .ok_or_else(|| fail("No interactive workcell"))?;
        let agents = &mut session.agents;
        match command {
            AgentCommand::Discover => Ok(
                json!({"instances":agents.choices.values().map(|b|&b.target).collect::<Vec<_>>(),
                "revision":session.revision,"active":agents.active.as_ref().map(|b|&b.target)}),
            ),
            AgentCommand::Attach {
                instance_id,
                nonce,
                revision,
            } => {
                if self.status != "waiting_for_action"
                    || agents.active.is_some()
                    || revision != session.revision
                    || nonce.trim().is_empty()
                    || nonce.len() > 64
                {
                    return Err(fail("Busy or stale agent attachment"));
                }
                let mut binding = agents
                    .choices
                    .get(&instance_id)
                    .cloned()
                    .ok_or_else(|| fail("Instance is not authorized"))?;
                agents.generation = agents
                    .generation
                    .checked_add(1)
                    .ok_or_else(|| fail("Session limit"))?;
                let lease = format!("{nonce}-{}", agents.generation);
                binding.target["session_id"] = match session.lineage.last() {
                    Some(edge) => json!(format!(
                        "{:x}",
                        Sha256::digest(format!("{}:{lease}", edge.run_id))
                    )),
                    None => json!(lease),
                };
                let result = binding.target.clone();
                agents.active = Some(binding);
                Ok(result)
            }
            AgentCommand::Observe { session_id } => {
                if self.status != "waiting_for_action" {
                    return Err(fail("Agent is not idle"));
                }
                let binding = agents
                    .active
                    .as_ref()
                    .filter(|a| a.target["session_id"] == session_id)
                    .ok_or_else(|| fail("Stale agent session"))?;
                let mut positions = BTreeMap::new();
                for id in binding.parameters.keys() {
                    positions.insert(
                        id,
                        self.feedback
                            .positions
                            .get(id)
                            .ok_or_else(|| fail("Missing position"))?,
                    );
                }
                if positions.len() == 1 {
                    return Ok(
                        json!({"position":positions.values().next(),"revision":session.revision,
                        "unit":binding.target["unit"],"minimum":binding.target["minimum"],"maximum":binding.target["maximum"]}),
                    );
                }
                Ok(
                    json!({"position":positions,"revision":session.revision,"axes":binding.target["axes"]}),
                )
            }
            AgentCommand::ValidateProgram {
                session_id,
                revision,
                steps,
            } => {
                let binding = agents
                    .active
                    .as_ref()
                    .filter(|b| b.target["session_id"] == session_id)
                    .ok_or_else(|| fail("Stale agent session"))?;
                if self.status != "waiting_for_action"
                    || revision != session.revision
                    || !(1..=32).contains(&steps.len())
                    || session.requests.len() + steps.len() > 256
                {
                    return Err(fail("Busy, stale or invalid program size"));
                }
                for step in steps {
                    super::validate_invocation(
                        &session.definitions,
                        &self.axes,
                        &self.feedback,
                        binding.invocation(step)?,
                    )?;
                }
                Ok(json!({"revision":revision}))
            }
            AgentCommand::Goal {
                session_id,
                revision,
                position,
            } => {
                let binding = agents
                    .active
                    .as_ref()
                    .filter(|b| b.target["session_id"] == session_id)
                    .cloned()
                    .ok_or_else(|| fail("Stale agent session"))?;
                let request = super::ActionRequest {
                    request_id: session.lineage.last().map_or_else(
                        || format!("agent-{session_id}-{revision}"),
                        |edge| edge.request_id(revision),
                    ),
                    epoch: session.epoch.clone(),
                    expected_revision: revision,
                    action_id: binding.action.clone(),
                    parameters: binding.invocation(position)?.parameters,
                };
                let mut result = self.dispatch_bound(request, Some(&binding))?;
                result.as_object_mut().unwrap().remove("feedback");
                Ok(result)
            }
            AgentCommand::Stop { session_id } => {
                if !agents
                    .active
                    .as_ref()
                    .is_some_and(|b| b.target["session_id"] == session_id)
                {
                    return Err(fail("Stale agent session"));
                }
                agents.active = None;
                if self.is_running() {
                    self.cancel();
                }
                Ok(json!({"status":self.status}))
            }
        }
    }
}

impl Agents {
    pub(super) fn select_run(&mut self, run_id: &str) {
        for choice in self.choices.values_mut() {
            choice.target["run_id"] = json!(run_id);
        }
    }

    pub(super) fn binding(&self, instance: &str, action: &str) -> Result<Binding, Error> {
        self.choices
            .get(instance)
            .filter(|binding| binding.action == action)
            .cloned()
            .ok_or_else(|| fail("Checkpoint action is not authorized on this instance"))
    }
}
