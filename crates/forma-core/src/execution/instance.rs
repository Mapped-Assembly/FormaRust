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
        Ok(
            json!({"world_id": self.world_id, "run_id": self.run_id, "scene_id": scene.id,
            "scene_revision": scene.revision, "instance_id":id, "body":target.body,
            "axis":target.axis, "asset_id":target.asset_id, "asset_version":target.asset_version,
            "source_digest":target.source_digest, "epoch":request.identity.epoch,
            "configuration_sha256":request.identity.configuration_sha256}),
        )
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
        let target = match (config.get("instance_controls"), &request.scope.control) {
            (None, None) => None,
            (Some(raw), Some(selection)) => {
                let target = Controls::read(raw)?.resolve(request, selection, &mut actions)?;
                let id = &selection.instance_id;
                let origin = request.scene.world_point(id, [0.0; 3])?;
                let measured = observation
                    .objects
                    .get(id)
                    .and_then(|o| o.body_origin_scene_m)
                    .ok_or_else(|| fail("Missing selected body origin"))?;
                if origin
                    .iter()
                    .zip(measured)
                    .any(|(a, b)| (a - b).abs() > 1e-8)
                {
                    return Err(fail("Selected body is not at the authored origin"));
                }
                Some(target)
            }
            _ => {
                return Err(fail(
                    "Instance controls and selection must be supplied together",
                ))
            }
        };
        let session = Interactive {
            epoch: request.identity.epoch.clone(),
            revision: 0,
            definitions: vec![],
            requests: BTreeMap::new(),
            active: None,
            allowed_axes: request.scope.axes.clone(),
            allowed_actions: actions,
            target,
        };
        let execution = Self::start_interactive(package, config, timestep, initial, session)?;
        request.validate_manipulation_capabilities(&execution.interactive_capabilities()?)?;
        Ok(execution)
    }
}
