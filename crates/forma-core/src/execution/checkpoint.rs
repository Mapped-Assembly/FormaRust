//! A closed save point for single-machine simulated moves. Never deserialize
//! an Execution (which could import capabilities or a hardware session).
use super::*;

/// The first export is mid-dwell. Version two also supports later paused ticks and completion.
/// All clocks here are simulation seconds except the integer physics tick.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DwellCheckpoint {
    format: String,
    version: u32,
    binding: String,
    tick: u64,
    timestep_s: f64,
    action_index: usize,
    action_id: String,
    elapsed: f64,
    satisfied_since: Option<f64>,
    #[serde(default)]
    completed: bool,
    remaining_dwell_s: f64,
    starts: Map,
    controls: Map,
    receipts: Vec<Value>,
    feedback: Feedback,
    integration: Vec<f64>,
}

impl DwellCheckpoint {
    pub(crate) fn continues(&self, previous: &Self) -> bool {
        self.binding == previous.binding
            && self.tick >= previous.tick
            && self.receipts.starts_with(&previous.receipts)
            && (!previous.completed || self.completed)
    }

    /// Exact mjSTATE_INTEGRATION vector for the pinned ABI.
    pub fn integration(&self) -> &[f64] {
        &self.integration
    }
    /// Compare installed actuator controls to the scheduler before stepping.
    pub fn control(&self, axis: &str) -> Option<f64> {
        self.controls.get(axis).copied()
    }
    /// Number of completed physics steps.
    pub fn tick(&self) -> u64 {
        self.tick
    }
}

fn binding(manifest: &Value) -> Result<String, Error> {
    let runtime = &manifest["runtime"];
    if manifest["format"] != "forma.html.experimental"
        || manifest["version"] != 1
        || manifest["mode"] != "live"
        || runtime["native_mujoco"] != "4.1.0"
        || runtime["wasm_mujoco_package"] != "4.1.0"
        || !runtime["modules"].is_object()
        || !manifest["files"].is_object()
    {
        return Err(fail("Incompatible checkpoint manifest"));
    }
    let pins = json!([manifest["source_sha256"], manifest["files"], runtime]);
    Ok(format!("{:x}", Sha256::digest(pins.to_string())))
}

impl Execution {
    fn check_save_point(&self, index: usize, guarded: bool) -> Result<(), Error> {
        if self.cycle.is_some()
            || self.interactive.is_some()
            || self.factory.is_some()
            || !self.lanes.is_empty()
            || self.leg.is_some()
            || self.actions.iter().any(|(a, _)| {
                a.completion.bilateral.is_some() || a.completion.contact_control.is_some()
            })
        {
            return Err(fail(
                "Only single-machine simulated position moves support dwell checkpoints",
            ));
        }
        if (!guarded && index == 0) || index >= self.actions.len() {
            return Err(fail(
                "Choose a later action with at least two ticks of dwell",
            ));
        }
        Ok(())
    }

    /// Run one tick at a time to a supported, nonterminal boundary. The
    /// requested action number is one-based, including repeated invocations.
    pub fn pause_in_dwell<P: Physics>(&mut self, number: usize, host: &mut P) -> Result<(), Error> {
        let index = number
            .checked_sub(1)
            .ok_or_else(|| fail("Action numbers start at one"))?;
        self.check_save_point(index, false)?;
        if self.actions[index].0.completion.dwell_s < 2. * self.timestep {
            return Err(fail("Choose an action with at least two ticks of dwell"));
        }
        if self.status != "ready" || self.feedback.time_s != 0. {
            return Err(fail("Expected a fresh machine task"));
        }
        self.start()?;
        while self.status == "running" && self.current <= index {
            self.advance(self.timestep, host)?;
            if self.current == index
                && self.satisfied.is_some_and(|since| {
                    self.time_s() - since + 1e-9 >= self.actions[index].0.completion.dwell_s / 2.
                })
            {
                self.pause();
                return Ok(());
            }
        }
        Err(fail("Requested action did not reach a supported dwell"))
    }

    /// Capture the scheduler together with MuJoCo 4.1 mjSTATE_INTEGRATION.
    pub fn save_dwell(
        &self,
        manifest: &Value,
        integration: Vec<f64>,
    ) -> Result<DwellCheckpoint, Error> {
        self.save_cursor(binding(manifest)?, integration, false)
    }

    /// The guarded profile can also pause during the first position move.
    pub(super) fn save_cursor(
        &self,
        binding: String,
        integration: Vec<f64>,
        guarded: bool,
    ) -> Result<DwellCheckpoint, Error> {
        let completed = self.status == "completed";
        let index = self
            .current
            .checked_sub(usize::from(completed))
            .ok_or_else(|| fail("Invalid cursor"))?;
        self.check_save_point(index, guarded)?;
        let since = self.satisfied;
        let action = &self.actions[index].0;
        let remaining = if completed {
            0.
        } else {
            action.completion.dwell_s - (self.time_s() - since.unwrap_or(self.time_s()))
        };
        if !completed && (self.status != "paused" || self.remainder != 0.)
            || integration.first() != Some(&self.time_s())
            || integration.iter().any(|v| !v.is_finite())
        {
            return Err(fail("Expected an aligned, paused or completed engine"));
        }
        Ok(DwellCheckpoint {
            format: "forma.execution.dwell".into(),
            version: 2,
            completed,
            binding,
            tick: self.integrated_steps,
            timestep_s: self.timestep,
            action_index: self.current,
            action_id: action.action_id.clone(),
            elapsed: self.elapsed,
            satisfied_since: since,
            remaining_dwell_s: remaining,
            starts: self.starts.clone(),
            controls: self.controls.clone(),
            receipts: self.receipts.clone(),
            feedback: self.feedback.clone(),
            integration,
        })
    }

    /// Restore into a freshly validated task, without dispatching a single tick.
    /// Rebuild immutable actions, rate limits and durations from the original inputs.
    pub fn restore_dwell(
        &mut self,
        manifest: &Value,
        saved: DwellCheckpoint,
        actual: Feedback,
    ) -> Result<(), Error> {
        self.restore_cursor(&binding(manifest)?, saved, actual, false)
    }

    /// Restore a checked cursor against a binding derived from trusted inputs.
    pub(super) fn restore_cursor(
        &mut self,
        expected_binding: &str,
        saved: DwellCheckpoint,
        actual: Feedback,
        guarded: bool,
    ) -> Result<(), Error> {
        let bad = || fail("Inconsistent or incompatible dwell checkpoint");
        let i = saved
            .action_index
            .checked_sub(usize::from(saved.completed))
            .ok_or_else(bad)?;
        self.check_save_point(i, guarded)?;
        let now = saved.feedback.time_s;
        let dt = self.timestep;
        let close = |x: f64, y: f64| (x - y).abs() < 1e-8;
        if self.status != "ready"
            || saved.format != "forma.execution.dwell"
            || !matches!(saved.version, 1 | 2)
            || (saved.completed && saved.action_index != self.actions.len())
            || saved.binding != expected_binding
            || saved.timestep_s != dt
            || saved.receipts.len() != saved.action_index
            || self.actions[i].0.action_id != saved.action_id
            || !close(saved.tick as f64 * dt, now)
            || now != actual.time_s
            || saved.integration.first() != Some(&now)
            || !actual.positions.iter().all(|(k, v)| {
                saved
                    .feedback
                    .positions
                    .get(k)
                    .is_some_and(|x| close(*v, *x))
            })
        {
            return Err(bad());
        }
        self.validate_feedback(&saved.feedback)?;
        self.validate_feedback(&actual)?;
        let mut restored = self.clone();
        let mut last = 0.;
        for (r, (a, targets)) in saved.receipts.iter().take(i).zip(&self.actions) {
            let t = r["time_s"].as_f64().ok_or_else(bad)?;
            if r["action_id"] != a.action_id
                || r["status"] != "completed"
                || t <= last
                || t > now
                || !close((t / dt).round() * dt, t)
                || r["dwell_s"]
                    .as_f64()
                    .is_none_or(|d| d + 1e-9 < a.completion.dwell_s)
            {
                return Err(bad());
            }
            for (axis, target) in targets {
                let start = restored.controls[axis];
                restored
                    .controls
                    .insert(axis.clone(), start + (target - start));
            }
            last = t;
        }
        restored.current = i;
        restored.begin();
        let since = saved.satisfied_since;
        let dwell = self.actions[i].0.completion.dwell_s;
        if saved.starts != restored.starts
            || !close(now - last, saved.elapsed)
            || since.is_some_and(|s| {
                s < last + restored.duration - 1e-9 || s > now || !close((s / dt).round() * dt, s)
            })
            || !close(
                (dwell - (now - since.unwrap_or(now))).max(0.),
                saved.remaining_dwell_s,
            )
            || saved.elapsed < 0.
            || (!saved.completed && saved.elapsed >= self.actions[i].0.completion.timeout_s)
        {
            return Err(bad());
        }
        restored.integrated_steps = saved.tick;
        restored.feedback = actual;
        restored.receipts = saved.receipts[..i].to_vec();
        restored.status = "paused".into();
        if saved.elapsed > 0. {
            // Validate this sample against the same control and completion rules.
            // No call to Physics::step, and no replay from tick zero.
            restored.elapsed = saved.elapsed - dt;
            let fraction = restored.command();
            restored.elapsed = saved.elapsed;
            restored.satisfied = since;
            restored.consume(fraction)?;
        }
        if restored.current != saved.action_index
            || restored.satisfied != since
            || !restored
                .controls
                .iter()
                .all(|(k, v)| saved.controls.get(k).is_some_and(|x| close(*v, *x)))
            || saved.controls.len() != restored.controls.len()
            || (saved.completed
                && (restored.receipts[i]["action_id"] != saved.receipts[i]["action_id"]
                    || saved.receipts[i]["time_s"].as_f64() != Some(now)
                    || saved.receipts[i]["status"] != "completed"
                    || saved.receipts[i]["positions"] != json!(saved.feedback.positions)
                    || saved.receipts[i]["observations"] != json!(saved.feedback.observations)))
        {
            return Err(bad());
        }
        restored.receipts = saved.receipts;
        restored.controls = saved.controls;
        *self = restored;
        Ok(())
    }
}
