//! Transactional fixed-step motion for tasks with explicit position bindings.
//! The host owns MuJoCo. It must step disposable engine data and install those
//! exact data only together with the candidate returned by a successful trial.
mod restart;
use super::{Execution, Physics};
use crate::{
    non_penetration::sweep::{
        default_queries, deserialize_queries, FrameTarget, GeometryError, Interpolation,
        MotionReport, SweepReport, SweepRequest,
    },
    Error, Scene, Transform,
};
pub use restart::GuardedCheckpoint;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Complete scene and mapping for the starting engine state. Each scalar
/// position drives one local channel relative to that captured starting pose.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MotionGuard {
    scene: Scene,
    bindings: Vec<Binding>,
    #[serde(default)]
    errors: Vec<GeometryError>,
    #[serde(default = "default_queries", deserialize_with = "deserialize_queries")]
    max_queries: usize,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    axis_id: String,
    frame_id: String,
    channel: Channel,
    #[serde(default)]
    reversed: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum Channel {
    TranslationX,
    TranslationY,
    TranslationZ,
    RotationX,
    RotationY,
    RotationZ,
}

impl Channel {
    fn index(self) -> usize {
        match self {
            Self::TranslationX | Self::RotationX => 0,
            Self::TranslationY | Self::RotationY => 1,
            Self::TranslationZ | Self::RotationZ => 2,
        }
    }

    fn linear(self) -> bool {
        matches!(
            self,
            Self::TranslationX | Self::TranslationY | Self::TranslationZ
        )
    }

    fn value(self, pose: &mut Transform) -> &mut f64 {
        if self.linear() {
            &mut pose.translation_m[self.index()]
        } else {
            &mut pose.rotation_xyz_deg[self.index()]
        }
    }
}

#[derive(Clone)]
struct Drive {
    binding: Binding,
    initial_position: f64,
    initial_channel: f64,
}

/// Owns the scheduler, verified scene, fixed work limits and initial calibration.
/// No unguarded scheduler methods are exposed after binding.
pub struct GuardedExecution {
    restart: Option<restart::Binding>,
    accepted_tick: u64,
    execution: Execution,
    scene: Scene,
    drives: Vec<Drive>,
    errors: Vec<GeometryError>,
    max_queries: usize,
}

/// A trial describes a possible commit. Preview never consumes the candidate.
#[derive(Debug, Serialize)]
pub struct TickReport {
    /// Integer tick before the trial. Rejected trials consume no time.
    pub start_tick: u64,
    /// Projected accepted tick if the candidate is published.
    pub resulting_tick: u64,
    /// Continuous mesh evidence. Engine contact measurements stay in Feedback.
    pub sweep: SweepReport,
    /// Only a verified whole tick is eligible for publication.
    pub accepted: bool,
    /// Projected revision, unchanged on rejection.
    pub resulting_revision: u64,
    /// Time of the committed state before this trial.
    pub start_time_s: f64,
    /// Time of the disposable sample, including when it was rejected.
    pub trial_time_s: f64,
}

fn invalid(path: &str, message: &str) -> Error {
    Error::new("NON_PENETRATION_BINDING", path, message)
}

// The scene has already passed parent-graph validation.
fn contains(scene: &Scene, root: &str, frame: &str) -> Result<bool, Error> {
    let mut current = Some(frame);
    while let Some(id) = current {
        if id == root {
            return Ok(true);
        }
        current = scene.frame_step(id)?.1;
    }
    Ok(false)
}

impl GuardedExecution {
    /// Bind once, before the first tick. The full axis set must be accounted
    /// for and each driven frame must carry an actively protected surface.
    pub fn new(execution: Execution, config: &Value, guard: MotionGuard) -> Result<Self, Error> {
        if !execution.is_running() || execution.remainder != 0. {
            return Err(invalid(
                "execution",
                "Expected a running task at a tick boundary",
            ));
        }
        let MotionGuard {
            scene,
            bindings,
            errors,
            max_queries,
        } = guard;
        let initial = scene.verify_sweep(&SweepRequest {
            scene_revision: scene.revision,
            interpolation: Interpolation::LinearXyz,
            frames: vec![],
            deformations: vec![],
            errors: errors.clone(),
            max_queries,
        })?;
        if !initial.path_verified {
            return Err(Error::new(
                "NON_PENETRATION_UNRESOLVED",
                "scene",
                "Initial clearance could not be established with the declared bounds",
            ));
        }
        let policy = scene.non_penetration.as_ref().expect("verified scene");
        let mut protected = BTreeSet::new();
        for rule in policy
            .rules
            .iter()
            .filter(|r| r.active_phases.contains(&policy.phase))
        {
            for selector in [&rule.a, &rule.b] {
                let surface = policy
                    .surfaces
                    .iter()
                    .find(|s| s.id == selector.surface_id)
                    .expect("validated selector");
                let mut current = Some(surface.instance_id.as_str());
                while let Some(id) = current {
                    protected.insert(id);
                    current = scene.frame_step(id)?.1;
                }
            }
        }
        let definitions = config["definition"]["axes"]
            .as_array()
            .ok_or_else(|| invalid("axes", "Missing configuration axes"))?;
        let mut axes = execution.feedback.positions.clone();
        let mut channels = BTreeSet::new();
        let mut drives = Vec::new();
        for binding in bindings {
            let id = &binding.axis_id;
            let initial_position = axes
                .remove(id)
                .ok_or_else(|| invalid(id, "Unknown or duplicate axis binding"))?;
            let unit = if binding.channel.linear() {
                "mm"
            } else {
                "degree"
            };
            if config["bindings"][id]["control"] != "position"
                || !definitions
                    .iter()
                    .any(|a| a["axis_id"] == *id && a["unit"] == unit)
            {
                return Err(invalid(
                    id,
                    "Expected a position axis matching the scene channel units",
                ));
            }
            let frame = &binding.frame_id;
            if !protected.contains(frame.as_str())
                || !channels.insert((frame.clone(), binding.channel))
            {
                return Err(invalid(
                    frame,
                    "Unprotected frame or duplicate driven channel",
                ));
            }
            let mut pose = scene.frame_step(frame)?.0.clone();
            let initial_channel = *binding.channel.value(&mut pose);
            drives.push(Drive {
                binding,
                initial_position,
                initial_channel,
            });
        }
        if !axes.is_empty() || drives.is_empty() {
            return Err(invalid(
                "bindings",
                "Expected a binding for every position axis",
            ));
        }
        Ok(Self {
            restart: None,
            accepted_tick: (execution.time_s() / execution.timestep_s()).round() as u64,
            execution,
            scene,
            drives,
            errors,
            max_queries,
        })
    }

    /// Resolve the actual measured joint displacement, never a command target
    /// or solver contact, into the declared linear scene interpolation.
    fn request(&self, trial: &Execution) -> Result<SweepRequest, Error> {
        let mut frames = BTreeMap::new();
        for drive in &self.drives {
            let binding = &drive.binding;
            let id = &binding.frame_id;
            let end = frames
                .entry(id.clone())
                .or_insert_with(|| self.scene.frame_step(id).expect("bound frame").0.clone());
            let position = trial.observation_feedback()?.positions[&binding.axis_id];
            let scale = if binding.channel.linear() { 0.001 } else { 1. };
            let sign = if binding.reversed { -1. } else { 1. };
            *binding.channel.value(end) =
                drive.initial_channel + sign * scale * (position - drive.initial_position);
        }
        Ok(SweepRequest {
            scene_revision: self.scene.revision,
            interpolation: Interpolation::LinearXyz,
            frames: frames
                .into_iter()
                .map(|(id, end)| FrameTarget { id, end })
                .collect(),
            deformations: vec![],
            errors: self.errors.clone(),
            max_queries: self.max_queries,
        })
    }

    /// Advance a complete scheduler clone on an isolated engine. Rejection
    /// discards even completion receipts, latches, held loads and dwell time.
    /// Retry from the same committed clock after moving an obstruction.
    pub fn trial_tick(
        &self,
        scratch: &mut impl Physics,
    ) -> Result<(TickReport, Option<Self>), Error> {
        if !self.execution.is_running() {
            return Err(invalid("execution", "No active task"));
        }
        let mut trial = self.execution.clone();
        trial.tick(scratch)?;
        let start_time_s = self.execution.time_s();
        let trial_time_s = trial.time_s();
        if trial_time_s != start_time_s + self.execution.timestep_s() {
            return Err(invalid("time_s", "Expected exactly one model timestep"));
        }
        let (result, scene) = self.scene.stage_motion(&self.request(&trial)?, false)?;
        let resulting_tick = self
            .accepted_tick
            .checked_add(u64::from(scene.is_some()))
            .ok_or_else(|| invalid("tick", "Tick counter exhausted"))?;
        let report = TickReport {
            start_tick: self.accepted_tick,
            resulting_tick,
            sweep: result.sweep,
            accepted: scene.is_some(),
            resulting_revision: result.resulting_revision,
            start_time_s,
            trial_time_s,
        };
        let candidate = scene.map(|scene| Self {
            restart: self.restart.clone(),
            accepted_tick: resulting_tick,
            execution: trial,
            scene,
            drives: self.drives.clone(),
            errors: self.errors.clone(),
            max_queries: self.max_queries,
        });
        Ok((report, candidate))
    }

    /// Move a separate rigid scene obstacle while retaining the exact engine
    /// and task state. The host cannot rewrite a driven frame or its assembly.
    pub fn move_obstacle(&mut self, request: &SweepRequest) -> Result<MotionReport, Error> {
        if request.frames.is_empty()
            || !request.deformations.is_empty()
            || !request.errors.is_empty()
        {
            return Err(invalid(
                "request",
                "Expected rigid obstacle motion with inherited bounds",
            ));
        }
        for frame in &request.frames {
            self.check_external(&frame.id)?;
        }
        let mut motion = request.clone();
        motion.errors.clone_from(&self.errors);
        motion.max_queries = self.max_queries.min(request.max_queries);
        let report = self.scene.advance_motion(&motion)?;
        if report.accepted_fraction > 0. {
            if let Some(binding) = &mut self.restart {
                for frame in &motion.frames {
                    let pose = self
                        .scene
                        .frame_step(&frame.id)
                        .expect("verified obstacle")
                        .0;
                    binding.external.insert(frame.id.clone(), pose.clone());
                }
            }
        }
        Ok(report)
    }

    fn check_external(&self, id: &str) -> Result<(), Error> {
        for drive in &self.drives {
            let driven = &drive.binding.frame_id;
            if contains(&self.scene, driven, id)? || contains(&self.scene, id, driven)? {
                return Err(invalid(id, "Cannot move a driven assembly independently"));
            }
        }
        Ok(())
    }

    /// Read the last accepted state. Speculative contacts never escape a trial.
    pub fn snapshot(&self) -> Value {
        json!({"accepted_tick":self.accepted_tick, "scene": self.scene, "execution": self.execution.snapshot()})
    }
}
