//! A closed save point for single-machine simulated moves. Never deserialize
//! an Execution (which could import capabilities or a hardware session).
use super::*;

/// Version one requires a completed prefix and a partially satisfied dwell.
/// All clocks here are simulation seconds except the integer physics tick.
#[derive(Serialize, Deserialize)]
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
    satisfied_since: f64,
    remaining_dwell_s: f64,
    starts: Map,
    controls: Map,
    receipts: Vec<Value>,
    feedback: Feedback,
    integration: Vec<f64>,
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
    fn check_save_point(&self, index: usize) -> Result<(), Error> {
        if self.interactive.is_some()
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
        if index == 0
            || index >= self.actions.len()
            || self.actions[index].0.completion.dwell_s < 2. * self.timestep
        {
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
        self.check_save_point(index)?;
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
        self.check_save_point(self.current)?;
        let since = self.satisfied.ok_or_else(|| fail("Not in a dwell"))?;
        let action = &self.actions[self.current].0;
        let remaining = action.completion.dwell_s - (self.time_s() - since);
        if self.status != "paused"
            || self.remainder != 0.
            || remaining <= 0.
            || self.time_s() <= since
            || integration.first() != Some(&self.time_s())
            || integration.iter().any(|v| !v.is_finite())
        {
            return Err(fail("Expected an aligned, paused mid-dwell engine"));
        }
        Ok(DwellCheckpoint {
            format: "forma.execution.dwell".into(),
            version: 1,
            binding: binding(manifest)?,
            tick: (self.time_s() / self.timestep).round() as u64,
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
        let bad = || fail("Inconsistent or incompatible dwell checkpoint");
        let i = saved.action_index;
        self.check_save_point(i)?;
        let now = saved.feedback.time_s;
        let dt = self.timestep;
        let close = |x: f64, y: f64| (x - y).abs() < 1e-8;
        if self.status != "ready"
            || saved.format != "forma.execution.dwell"
            || saved.version != 1
            || saved.binding != binding(manifest)?
            || saved.timestep_s != dt
            || saved.receipts.len() != i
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
        for (r, (a, targets)) in saved.receipts.iter().zip(&self.actions) {
            let t = r["time_s"].as_f64().ok_or_else(bad)?;
            if r["action_id"] != a.action_id
                || r["status"] != "completed"
                || t <= last
                || t >= now
                || !close((t / dt).round() * dt, t)
                || r["dwell_s"]
                    .as_f64()
                    .is_none_or(|d| d + 1e-9 < a.completion.dwell_s)
            {
                return Err(bad());
            }
            restored.controls.extend(targets.clone());
            last = t;
        }
        restored.current = i;
        restored.begin();
        let since = saved.satisfied_since;
        let dwell = self.actions[i].0.completion.dwell_s;
        if saved.starts != restored.starts
            || !close(now - last, saved.elapsed)
            || since < last + restored.duration - 1e-9
            || since >= now
            || !close((since / dt).round() * dt, since)
            || saved.remaining_dwell_s <= 0.
            || !close(dwell - (now - since), saved.remaining_dwell_s)
            || saved.elapsed >= self.actions[i].0.completion.timeout_s
        {
            return Err(bad());
        }
        restored.elapsed = saved.elapsed - dt;
        let fraction = restored.command();
        if fraction != 1. || restored.controls != saved.controls {
            return Err(bad());
        }
        restored.elapsed = saved.elapsed;
        restored.feedback = actual;
        restored.receipts = saved.receipts;
        restored.satisfied = Some(since);
        restored.consume(fraction)?;
        if restored.current != i || restored.satisfied != Some(since) {
            return Err(bad());
        }
        restored.status = "paused".into();
        *self = restored;
        Ok(())
    }
}
