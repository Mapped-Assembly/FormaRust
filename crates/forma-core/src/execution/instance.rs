//! Resolve a trusted selection against the pinned, already loaded workcell.
use super::{fail, Execution, Feedback, Interactive};
use crate::{observation::ObservationRequest, Error};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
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
    action: String,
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
                || !axes.insert(&target.axis)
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
            || request.scope.axes.len() != 1
            || !request.scope.axes.contains(&target.axis)
            || request.scope.tcp_site.is_some()
            || !request.scope.gripper_axes.is_empty()
        {
            return Err(fail(
                "Expected selected instance and its single position axis",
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
            agents: Default::default(),
            epoch: request.identity.epoch.clone(),
            revision: 0,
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
        Ok(execution)
    }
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
        position: f64,
    },
    /// Release an idle session or cancel an in-flight run.
    Stop {
        /// Opaque handle returned at attachment.
        session_id: String,
    },
}

#[derive(Clone, Default)]
pub(super) struct Agents {
    choices: BTreeMap<String, Binding>,
    pub(super) active: Option<Binding>,
    generation: u64,
}

#[derive(Clone)]
pub(super) struct Binding {
    pub(super) target: Value,
    pub(super) action: String,
    pub(super) axis: String,
    parameter: String,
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
            // Fixed-target, gripper and multi-parameter packages retain their original API.
            if action.handler != "move"
                || action.parameters.len() != 1
                || !action.targets.is_empty()
                || !action.completion.positions
                || action.completion.timeout_s > 30.0
            {
                continue;
            }
            let (key, p) = action.parameters.first_key_value().unwrap();
            let axis = self
                .axes
                .iter()
                .find(|a| a.axis_id == declared.axis)
                .ok_or_else(|| fail("Unknown agent axis"))?;
            if action.parameter_axes.get(key) != Some(&declared.axis)
                || p.minimum > p.maximum
                || p.minimum < axis.minimum
                || p.maximum > axis.maximum
            {
                continue;
            }
            super::validate_invocation(
                &session.definitions,
                &self.axes,
                &self.feedback,
                super::Invocation {
                    action_id: declared.action.clone(),
                    parameters: BTreeMap::from([(key.clone(), p.minimum)]),
                },
            )?;
            let unit = config["definition"]["axes"]
                .as_array()
                .and_then(|axes| axes.iter().find(|a| a["axis_id"] == declared.axis))
                .and_then(|a| a["unit"].as_str())
                .ok_or_else(|| fail("Missing axis unit"))?;
            target["minimum"] = json!(p.minimum);
            target["maximum"] = json!(p.maximum);
            target["unit"] = json!(unit);
            session.agents.choices.insert(
                id,
                Binding {
                    target,
                    action: declared.action.clone(),
                    axis: declared.axis.clone(),
                    parameter: key.clone(),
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
                binding.target["session_id"] = json!(format!("{nonce}-{}", agents.generation));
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
                let position = self
                    .feedback
                    .positions
                    .get(&binding.axis)
                    .ok_or_else(|| fail("Missing position"))?;
                Ok(json!({"position":position,"revision":session.revision,
                    "unit":binding.target["unit"],"minimum":binding.target["minimum"],"maximum":binding.target["maximum"]}))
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
                    request_id: format!("agent-{session_id}-{revision}"),
                    epoch: session.epoch.clone(),
                    expected_revision: revision,
                    action_id: binding.action.clone(),
                    parameters: BTreeMap::from([(binding.parameter.clone(), position)]),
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
