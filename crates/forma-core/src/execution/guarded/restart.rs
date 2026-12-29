//! Restart a position task between accepted ticks without replaying the prefix.
//! Reconstruct calibration and immutable scheduling inputs from the fresh host.
use super::{GuardedExecution, MotionGuard};
use crate::{
    execution::{DwellCheckpoint, Execution, Feedback},
    non_penetration::sweep::FrameTarget,
    Error, Transform,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const PROFILE: &str = "forma.guarded-motion/1";
const ABI: &str = "mujoco-4.1.0/mjSTATE_INTEGRATION-32767";

#[derive(Clone)]
pub(super) struct Binding {
    pin: String,
    revision: u64,
    pub(super) external: BTreeMap<String, Transform>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    profile: String,
    binding: String,
    scene_revision: u64,
    external: BTreeMap<String, Transform>,
    cursor: DwellCheckpoint,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    sha256: String,
    payload: Payload,
}

/// A decoded, checked save point. The host may install the engine vector
/// on scratch data, then return actual feedback for scheduler validation.
pub struct GuardedCheckpoint(Payload);

impl GuardedCheckpoint {
    /// The complete, ABI-pinned MuJoCo integration vector.
    pub fn integration(&self) -> &[f64] {
        self.0.cursor.integration()
    }

    /// Expected scheduler control in authored axis units.
    pub fn control(&self, id: &str) -> Option<f64> {
        self.0.cursor.control(id)
    }
}

fn invalid(message: &str) -> Error {
    Error::new("GUARDED_CHECKPOINT", "checkpoint", message)
}

fn digest(input: &impl Serialize) -> Result<String, Error> {
    let bytes = serde_json::to_vec(input).map_err(|_| invalid("Cannot encode state"))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

// Presentation and table ordering cannot affect eligibility. Never reorder
// action sequences, triangle streams, or the contents of a pinned surface.
fn canonical_guard(mut guard: MotionGuard) -> MotionGuard {
    guard.bindings.sort_by(|a, b| a.axis_id.cmp(&b.axis_id));
    guard.errors.sort_by(|a, b| a.surface_id.cmp(&b.surface_id));
    let scene = &mut guard.scene;
    scene.instances.sort_by(|a, b| a.id.cmp(&b.id));
    scene.assets.sort_by(|a, b| a.id.cmp(&b.id));
    scene.regions.sort_by(|a, b| a.id.cmp(&b.id));
    for instance in &mut scene.instances {
        instance.visible = true;
    }
    scene.animation = None;
    if let Some(policy) = &mut scene.non_penetration {
        policy.surfaces.sort_by(|a, b| a.id.cmp(&b.id));
        policy.rules.sort_by(|a, b| a.id.cmp(&b.id));
        policy.phases.sort();
        for rule in &mut policy.rules {
            rule.active_phases.sort();
            rule.contacts.sort_by(|a, b| {
                (&a.phase, &a.a_feature, &a.b_feature).cmp(&(&b.phase, &b.a_feature, &b.b_feature))
            });
        }
    }
    guard
}

impl GuardedExecution {
    /// Start a restartable task from trusted inputs and its initial measured pose.
    /// A pre-existing Execution passed to new() has no such provenance.
    pub fn start(
        package: &Value,
        task: &Value,
        config: &Value,
        timestep: f64,
        initial: Feedback,
        guard: MotionGuard,
    ) -> Result<Self, Error> {
        if initial.time_s != 0. {
            return Err(invalid("Expected tick zero"));
        }
        let mut execution = Execution::new(package, task, config, timestep, initial)?;
        execution.start()?;
        let mut run = Self::new(execution, config, guard.clone())?;
        // Position bindings are relative to the initial measurement. Treat
        // signed zeros alike across the JSON and native feedback boundaries.
        let calibration: BTreeMap<_, _> = run
            .drives
            .iter()
            .map(|drive| {
                let x = drive.initial_position;
                (&drive.binding.axis_id, if x == 0. { 0. } else { x })
            })
            .collect();
        let pin = digest(&(
            PROFILE,
            ABI,
            package,
            task,
            config,
            timestep,
            calibration,
            canonical_guard(guard),
        ))?;
        run.restart = Some(Binding {
            pin,
            revision: run.scene.revision,
            external: BTreeMap::new(),
        });
        Ok(run)
    }

    fn binding(&self) -> Result<&Binding, Error> {
        self.restart
            .as_ref()
            .ok_or_else(|| invalid("Missing original task inputs"))
    }

    /// Export a nonterminal accepted tick. A blocked trial has no state here.
    pub fn checkpoint(&self, integration: Vec<f64>) -> Result<String, Error> {
        let binding = self.binding()?;
        if self.accepted_tick == 0 || !self.execution.is_running() || self.execution.remainder != 0.
        {
            return Err(invalid("Expected a running task after an accepted tick"));
        }
        let mut paused = self.execution.clone();
        paused.pause();
        let cursor = paused.save_cursor(binding.pin.clone(), integration, true)?;
        if cursor.tick() != self.accepted_tick
            || (self.accepted_tick as f64 * self.execution.timestep_s() - self.execution.time_s())
                .abs()
                >= 1e-8
        {
            return Err(invalid("Scheduler and integration clock disagree"));
        }
        let payload = Payload {
            profile: PROFILE.into(),
            binding: binding.pin.clone(),
            scene_revision: self.scene.revision,
            external: binding.external.clone(),
            cursor,
        };
        serde_json::to_string(&Envelope {
            sha256: digest(&payload)?,
            payload,
        })
        .map_err(|_| invalid("Cannot encode checkpoint"))
    }

    fn check_destination(&self, payload: &Payload) -> Result<(), Error> {
        let binding = self.binding()?;
        if self.accepted_tick != 0
            || self.scene.revision != binding.revision
            || !self.execution.is_running()
        {
            return Err(invalid("Restore requires a fresh guarded session"));
        }
        if payload.profile != PROFILE || payload.binding != binding.pin {
            return Err(invalid(
                "Checkpoint profile, task, engine or protection binding differs",
            ));
        }
        let tick = payload.cursor.tick();
        let edits = payload
            .scene_revision
            .checked_sub(binding.revision)
            .and_then(|v| v.checked_sub(tick));
        if tick == 0 || edits.is_none_or(|n| (n == 0) != payload.external.is_empty()) {
            return Err(invalid("Inconsistent scene revision or tick"));
        }
        for (id, pose) in &payload.external {
            self.check_external(id)?;
            pose.validate(id)?;
        }
        Ok(())
    }

    /// Validate the envelope and trusted input pins before touching the engine.
    pub fn read_checkpoint(&self, text: &str) -> Result<GuardedCheckpoint, Error> {
        let envelope: Envelope =
            serde_json::from_str(text).map_err(|_| invalid("Malformed checkpoint"))?;
        if digest(&envelope.payload)? != envelope.sha256 {
            return Err(invalid("Checkpoint digest mismatch"));
        }
        self.check_destination(&envelope.payload)?;
        Ok(GuardedCheckpoint(envelope.payload))
    }

    /// Verify a staged engine against the saved cursor. The host publishes
    /// this candidate and its matching engine together, after all checks pass.
    pub fn restore(&self, saved: GuardedCheckpoint, actual: Feedback) -> Result<Self, Error> {
        let payload = saved.0;
        self.check_destination(&payload)?;
        let mut binding = self.binding()?.clone();
        let accepted_tick = payload.cursor.tick();
        let mut execution = self.execution.clone();
        execution.status = "ready".into();
        execution.restore_cursor(&binding.pin, payload.cursor, actual, true)?;
        if execution.status() != "paused" {
            return Err(invalid("Expected an unfinished position task"));
        }
        execution.start()?;
        // Driven channels come from measured positions and the original
        // calibration. Only explicitly independent obstacles come from the save.
        let mut pose = self.request(&execution)?;
        binding.external = payload.external;
        pose.frames
            .extend(binding.external.iter().map(|(id, end)| FrameTarget {
                id: id.clone(),
                end: end.clone(),
            }));
        let mut scene = self.scene.sample_sweep(&pose, 1.)?;
        scene.revision = payload.scene_revision;
        scene.validate_world_frames()?;
        pose.scene_revision = scene.revision;
        pose.frames.clear();
        if !scene.verify_sweep(&pose)?.path_verified {
            return Err(invalid("Restored pose lacks clearance evidence"));
        }
        Ok(Self {
            execution,
            scene,
            accepted_tick,
            restart: Some(binding),
            drives: self.drives.clone(),
            errors: self.errors.clone(),
            max_queries: self.max_queries,
        })
    }
}
