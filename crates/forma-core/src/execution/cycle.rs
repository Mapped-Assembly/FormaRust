//! Bounded repetition for a closed two-stroke shaft test. Reuse the validated
//! scheduler and its physical gates. Never reset positions, velocities or time.
use super::*;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cycle {
    count: u64,
    start_tick: u64,
    leg_tick: u64,
    last_ticks: u64,
    home_deg: f64,
    max_home_deg: f64,
    pub(super) rate: u32,
    requested: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    cycle: Cycle,
    tick: u64,
    leg: usize,
    elapsed: f64,
    satisfied: Option<f64>,
    control: f64,
}

impl Execution {
    /// Enable repetition for the radial lab only, before the first physical tick.
    pub fn repeat_shaft(&mut self, rate: u32) -> Result<(), Error> {
        if self.status != "ready"
            || self.time_s() != 0.
            || self.timestep != 0.001
            || self.factory.is_some()
            || self.interactive.is_some()
            || !self.lanes.is_empty()
            || self.axes.len() != 1
            || self.axes[0].axis_id != "shaft"
            || self.axes[0].neutral != 0.
            || self.axes[0].max_rate != 3600.
            || self.actions.len() != 2
            || !self
                .actions
                .iter()
                .zip([360., 0.])
                .all(|((action, targets), goal)| {
                    action.handler == "move"
                        && targets.get("shaft") == Some(&goal)
                        && action.rates.get("shaft") == Some(&3600.)
                        && action.completion.bilateral.is_none()
                        && action.completion.contact_control.is_none()
                })
            || !(180..=3600).contains(&rate)
            || self.cycle.is_some()
        {
            return Err(fail(
                "Expected a fresh closed shaft cycle and 30 to 600 rpm",
            ));
        }
        self.cycle = Some(Cycle {
            count: 0,
            start_tick: 0,
            leg_tick: 0,
            last_ticks: 0,
            home_deg: 0.,
            max_home_deg: 0.,
            rate,
            requested: rate,
        });
        self.begin();
        Ok(())
    }

    /// Apply a new ramp only at the next reversal, without jumping the target.
    pub fn queue_shaft_rate(&mut self, rate: u32) -> Result<(), Error> {
        if !(180..=3600).contains(&rate)
            || !matches!(self.status.as_str(), "paused" | "running" | "ready")
        {
            return Err(fail("Invalid shaft speed or cycle status"));
        }
        self.cycle
            .as_mut()
            .ok_or_else(|| fail("No active cycle"))?
            .requested = rate;
        Ok(())
    }

    fn shaft_tick(&self) -> u64 {
        (self.time_s() / self.timestep).round() as u64
    }

    pub(super) fn next_stroke(&mut self) {
        let tick = self.shaft_tick();
        let cycle = self.cycle.as_mut().expect("repeating task");
        self.current = 1 - self.current;
        if self.current == 0 {
            cycle.count += 1;
            cycle.last_ticks = tick - cycle.start_tick;
            cycle.start_tick = tick;
            cycle.home_deg = self.feedback.positions["shaft"];
            cycle.max_home_deg = cycle.max_home_deg.max(cycle.home_deg.abs());
        }
        cycle.leg_tick = tick;
        cycle.rate = cycle.requested;
        self.begin();
    }

    /// Compact progress avoids copying every measured body into each display frame.
    pub fn shaft_progress(&self) -> Value {
        json!({"status":self.status,"tick":self.shaft_tick(),"leg":self.current,
            "cycle":self.cycle,"shaft":self.feedback.positions.get("shaft"),
            "error":self.error,"fault":self.fault_diagnostic})
    }

    /// Save only the cursor and counters. The host must separately pin the model
    /// and capture mjSTATE_INTEGRATION at this same paused tick.
    pub fn save_shaft(&self) -> Result<String, Error> {
        if self.status != "paused" || self.remainder != 0. {
            return Err(fail("Pause before saving"));
        }
        let cycle = self.cycle.clone().ok_or_else(|| fail("No active cycle"))?;
        serde_json::to_string(&Cursor {
            cycle,
            tick: self.shaft_tick(),
            leg: self.current,
            elapsed: self.elapsed,
            satisfied: self.satisfied,
            control: self.controls["shaft"],
        })
        .map_err(|_| fail("Invalid shaft cursor"))
    }

    /// Restore a paused controller from a fresh task and actual, remeasured physics.
    pub fn restore_shaft(&mut self, cursor: &str, actual: Feedback) -> Result<(), Error> {
        let bad = || fail("Inconsistent shaft checkpoint");
        let saved: Cursor = serde_json::from_str(cursor).map_err(|_| bad())?;
        let c = saved.cycle;
        let dt = self.timestep;
        if saved.leg > 1
            || c.leg_tick > saved.tick
            || c.start_tick > c.leg_tick
            || (c.start_tick == c.leg_tick) != (saved.leg == 0)
            || c.count > c.start_tick / 2
            || (c.count == 0) != (c.start_tick == 0)
            || c.last_ticks > c.start_tick
            || c.max_home_deg < c.home_deg.abs()
            || !(180..=3600).contains(&c.requested)
            || (actual.time_s - saved.tick as f64 * dt).abs() > 0.25 * dt
            || (saved.elapsed - (saved.tick - c.leg_tick) as f64 * dt).abs() > 1e-8
            || saved.elapsed < 0.
            || saved
                .satisfied
                .is_some_and(|s| s > actual.time_s || s < actual.time_s - saved.elapsed - 1e-8)
        {
            return Err(bad());
        }
        let mut r = self.clone();
        r.repeat_shaft(c.rate)?;
        r.validate_feedback(&actual)?;
        r.feedback = actual;
        r.current = saved.leg;
        r.cycle = Some(c);
        r.controls
            .insert("shaft".into(), if saved.leg == 0 { 0. } else { 360. });
        r.begin();
        let completion = &r.actions[saved.leg].0.completion;
        if saved.elapsed >= completion.timeout_s
            || saved.satisfied.is_some_and(|s| {
                s < r.time_s() - saved.elapsed + r.duration - 1e-8
                    || r.time_s() - s + 1e-9 >= completion.dwell_s
            })
        {
            return Err(bad());
        }
        r.elapsed = saved.elapsed;
        r.satisfied = saved.satisfied;
        if saved.elapsed > 0. {
            r.elapsed -= dt;
            let fraction = r.command();
            r.elapsed = saved.elapsed;
            r.consume(fraction)?;
        }
        if r.current != saved.leg
            || r.satisfied != saved.satisfied
            || (r.controls["shaft"] - saved.control).abs() > 1e-9
        {
            return Err(bad());
        }
        r.status = "paused".into();
        *self = r;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Isolate scheduler behavior with an ideal actuator. Full contact and
    // integration-state equality are covered by scripts/test-radial-cycles.mjs.
    struct Ideal(u64);
    impl Physics for Ideal {
        fn step(&mut self, controls: &Map) -> Result<Feedback, Error> {
            self.0 += 1;
            Ok(Feedback {
                time_s: self.0 as f64 / 1000.,
                positions: controls.clone(),
                observations: Map::new(),
                joints: vec![],
                fault: None,
            })
        }
    }

    fn fresh() -> Execution {
        let def = json!({"machine_id":"radial","axes":[{"axis_id":"shaft","label":"Camshaft",
            "minimum":-1,"maximum":361,"max_rate":3600,"unit":"degree","neutral":0}]});
        let config = json!({"format":"forma.mujoco-joints","version":1,"definition":def});
        let pin = format!("{:x}", Sha256::digest(config.to_string()));
        let action = |id: &str, angle: i32| {
            json!({"action_id":id,"handler":"move","parameters":{},
            "parameter_axes":{},"targets":{"shaft":angle},"rates":{"shaft":3600},"tool_parameters":[],
            "completion":{"source":"simulated","positions":true,"tolerance":0.2,"dwell_s":0.08,
                "timeout_s":5,"conditions":[]}})
        };
        let package = json!({"format":"forma.machine-package","version":1,"definition":def,
            "adapter":{"configuration_sha256":pin},"actions":[action("out",360),action("back",0)]});
        let task = json!({"format":"forma.native-runtime-task","version":1,"machine_id":"radial",
            "configuration_sha256":pin,"actions":[{"action_id":"out","parameters":{}},
              {"action_id":"back","parameters":{}}]});
        Execution::new(
            &package,
            &task,
            &config,
            0.001,
            Feedback {
                time_s: 0.,
                positions: Map::from([("shaft".into(), 0.)]),
                observations: Map::new(),
                fault: None,
                joints: vec![],
            },
        )
        .unwrap()
    }

    #[test]
    fn repeat_only_when_requested_and_never_collect_unbounded_receipts() {
        let mut normal = fresh();
        let mut engine = Ideal(0);
        normal.start().unwrap();
        for _ in 0..4 {
            normal.advance(0.1, &mut engine).unwrap();
        }
        assert_eq!(normal.status, "completed");
        assert_eq!(normal.receipts.len(), 2);
        let mut run = fresh();
        let mut engine = Ideal(0);
        assert!(run.repeat_shaft(179).is_err());
        run.repeat_shaft(3600).unwrap();
        run.start().unwrap();
        for _ in 0..360 {
            run.advance(0.1, &mut engine).unwrap();
        }
        assert_eq!(run.shaft_progress()["cycle"]["count"], 100);
        assert_eq!(run.shaft_progress()["tick"], 36000);
        assert!(run.receipts.is_empty());
        assert!(run.is_running());
        run.cancel();
        assert!(run.start().is_err());
    }

    #[test]
    fn change_speed_at_reversal_and_restore_inside_dwell() {
        let mut run = fresh();
        run.repeat_shaft(3600).unwrap();
        let mut engine = Ideal(0);
        run.start().unwrap();
        run.advance(0.09, &mut engine).unwrap();
        assert!(run.queue_shaft_rate(3601).is_err());
        run.queue_shaft_rate(360).unwrap();
        run.advance(0.05, &mut engine).unwrap();
        run.pause();
        assert_eq!(run.shaft_progress()["cycle"]["rate"], 3600);
        assert!(run.satisfied.is_some());
        let saved = run.save_shaft().unwrap();
        let mut restored = fresh();
        restored
            .restore_shaft(&saved, run.feedback.clone())
            .unwrap();
        assert_eq!(run.shaft_progress(), restored.shaft_progress());
        restored.start().unwrap();
        restored.advance(0.05, &mut engine).unwrap();
        assert_eq!(restored.shaft_progress()["cycle"]["rate"], 360);
        assert!((restored.controls["shaft"] - 356.4).abs() < 1e-9);
    }
}
