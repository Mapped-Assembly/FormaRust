//! Pinned material routes. Motion targets are commands, never evidence of a
//! delivery. The same observer and inventory journal run on every host.
mod journal;
mod plan;
mod sensors;

use super::stage::StageDecision;
use super::BodyContact;
use super::{
    fail,
    instance::Position,
    live::MAX_TICKS,
    observed,
    sequence::Sequence,
    transfer::{distance, position},
    validate_invocation, Execution, Feedback, Map,
};
use crate::{factory::inventory::Live, identifier, Error};
use journal::Stock;
use plan::{Plan, Step};
use sensors::Load;
type Sensor = BodyContact;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

type Point = [f64; 3];

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Stage,
    Feed,
    Release,
    Index,
    Approach,
    Lift,
    Carry,
    Seat,
    Withdraw,
    Clamp,
    Push,
    Reset,
}
use Phase::*;

fn invalid() -> Error {
    fail("Invalid routing plan")
}

fn point(f: &Feedback, id: &str) -> Result<Point, Error> {
    position(f, id).ok_or_else(|| fail("Missing routing body"))
}

#[derive(Clone)]
pub(super) struct Router {
    plan: Plan,
    stock: Stock,
    steps: Vec<Step>,
    loads: Vec<Load>,
    clamp: Option<Sensor>,
    stage: usize,
    status: &'static str,
    required: u64,
    settled: u64,
    axis_tolerance: f64,
    retry: bool,
    opened: bool,
    trace: Vec<Value>,
}

impl Execution {
    pub(super) fn bind_routing(&mut self, raw: &Value) -> Result<(), Error> {
        let p: Plan = serde_json::from_value(raw.clone()).map_err(|_| invalid())?;
        let s = self.interactive.as_mut().ok_or_else(invalid)?;
        let binding = s
            .agents
            .choices
            .get(&p.owner)
            .filter(|_| {
                s.target
                    .as_ref()
                    .is_some_and(|t| t["instance_id"] == p.owner)
            })
            .ok_or_else(invalid)?;
        let axes = binding.target["axes"].as_array().ok_or_else(invalid)?;
        if s.stock.is_some()
            || axes.iter().any(|a| a["unit"] != "mm" || a["minimum"] != 0.)
            || [p.minimum_n, p.tolerance_mm, p.dwell_s, p.max_speed_m_s]
                .iter()
                .any(|v| !v.is_finite() || *v <= 0.)
        {
            return Err(invalid());
        }
        let f = &self.feedback;
        let body = |axis: &str| {
            axes.iter()
                .find(|a| a["axis"] == axis)
                .and_then(|a| a["body"].as_str())
                .ok_or_else(invalid)
        };
        let stock = Stock::new(&p)?;
        let (steps, loads, clamp) = p.compile(f, &body, axes)?;
        let dwell_ticks = (p.dwell_s / self.timestep).ceil();
        if !(1.0..MAX_TICKS as f64).contains(&dwell_ticks) {
            return Err(invalid());
        }
        let required = dwell_ticks as u64 + 1;
        let mut axis_tolerance = 0.;
        let mut budget = 0.;
        for step in &steps {
            let mut goal = step.goal.clone();
            // A gate may be raised on a measured obstruction only. Validate
            // its full travel as well as each ordinary machine invocation.
            if step.phase != Stage {
                goal.insert(p.gate().0.to_owned(), p.gate().1);
            }
            let (action, _) = validate_invocation(
                &s.definitions,
                &self.axes,
                f,
                binding.invocation(Position::Axes(goal))?,
            )?;
            let c = &action.completion;
            if !c.positions
                || !c.conditions.is_empty()
                || c.tolerance <= 0.
                || c.tolerance >= p.tolerance_mm
                || c.dwell_s < p.dwell_s
            {
                return Err(invalid());
            }
            axis_tolerance = c.tolerance;
            budget += (c.timeout_s / self.timestep).ceil() + 1.;
            if step.phase == Stage {
                budget += (c.timeout_s / self.timestep).ceil() + 1.;
            }
        }
        if budget > MAX_TICKS as f64 {
            return Err(invalid());
        }
        s.sequence = Some(Sequence::Routing(Box::new(Router {
            plan: p,
            stock,
            steps,
            loads,
            clamp,
            stage: 0,
            status: "running",
            required,
            settled: 0,
            axis_tolerance,
            retry: false,
            opened: false,
            trace: vec![],
        })));
        Ok(())
    }
}

impl Router {
    pub(super) fn running(&self) -> bool {
        self.status == "running"
    }

    pub(super) fn next_goal(&self) -> (&str, &Map) {
        (&self.plan.owner, &self.steps[self.stage].goal)
    }

    pub(super) fn snapshot(&self) -> Value {
        let step = &self.steps[self.stage];
        let load = &self.loads[step.lane];
        json!({"status":self.status,"phase":step.phase,"stage":self.stage,"operator":load.operator,
            "lot":load.lot,"verified":self.stock.verified,"held":self.loads.len()-self.stock.verified,
            "virtual":0,"retry":self.retry,"stock":super::receipts::Controller::Routing.snapshot(&self.stock.live),"conflicts":self.stock.conflicts,
            "loads":self.loads,"trace":self.trace,"required_ticks":self.required,"settled_ticks":self.settled})
    }

    pub(super) fn sample(
        &mut self,
        f: &Feedback,
        tick: u64,
        boundary: Option<bool>,
    ) -> Result<(), Error> {
        if !self.running() || !BodyContact::complete(f) {
            return Err(fail("Missing routing contact evidence"));
        }
        let step = &self.steps[self.stage];
        let lane = step.lane;
        let phase = step.phase;
        let mut failed = None;
        for (i, load) in self.loads.iter_mut().enumerate() {
            if !load.observe(f, &self.plan, step, i)? {
                failed.get_or_insert(i);
            }
        }
        let clamp_n = self.clamp.as_ref().map_or(Ok(0.), |s| s.force(f))?;
        let mut clamp_failed = false;
        if self.clamp.is_some() {
            let engaged = matches!(phase, Clamp | Push | Withdraw);
            if engaged && clamp_n < self.plan.minimum_n || !engaged && clamp_n > 0. {
                clamp_failed = true;
                if matches!(phase, Push | Withdraw) {
                    self.loads[lane].lost_support = true;
                }
            }
        }
        self.settled = if failed.is_none() && !clamp_failed {
            self.settled + 1
        } else {
            0
        };
        let Some(done) = boundary else { return Ok(()) };
        let load = &self.loads[lane];
        let obstruction = load.gate.force(f)?;
        let stalled = !done
            && matches!(phase, Carry | Push)
            && obstruction >= self.plan.minimum_n
            && load.peak_n >= self.plan.minimum_n
            && (f.positions[&load.drive_axis] - step.goal[&load.drive_axis]).abs()
                > self.axis_tolerance;
        let cause = if stalled {
            Some("obstruction")
        } else if !done {
            Some("motion timeout")
        } else if self.settled < self.required {
            Some(if clamp_failed {
                "clamp"
            } else {
                failed.map_or("dwell", |i| self.loads[i].payload.as_str())
            })
        } else {
            None
        };
        let stage = StageDecision::new(done, self.settled >= self.required);
        self.trace.push(stage.record(
            json!({"phase":phase,"tick":tick,"stage":self.stage,"operator":load.operator,
            "lot":load.lot,"cause":cause,"retry":self.retry,
            "obstruction_n":obstruction,
            "settled_ticks":self.settled,"loads":self.loads,"clamp_n":clamp_n}),
        ));
        self.settled = 0;
        // The retry changes only the contacting gate. A failed retry leaves
        // the original lot and tool claim intact on the same solver clock.
        if stalled && !self.opened && !self.loads.iter().any(|l| l.lost_support) {
            self.retry = true;
            self.opened = true;
            let (axis, height) = self.plan.gate();
            for next in &mut self.steps[self.stage..] {
                next.goal.insert(axis.into(), height);
            }
            return Ok(());
        }
        if !stage.verified() {
            self.status = "blocked";
            return Ok(());
        }
        let mut candidate = self.stock.clone();
        let next = self.steps.get(self.stage + 1);
        candidate.finish(&self.plan, step, next, tick)?;
        if let Some(action) = next {
            candidate.authorize(&self.plan, action)?;
        }
        self.stock = candidate;
        if phase == Release {
            for &i in &step.feed {
                self.loads[i].at_dock = true;
            }
        }
        if matches!(phase, Seat | Reset) {
            self.loads[lane].delivered = true;
        }
        self.retry = false;
        if self.stage + 1 == self.steps.len() {
            if self.stock.verified != self.loads.len()
                || self.stock.live.state["reservations"] != json!({})
            {
                return Err(fail("Unsettled routing journal"));
            }
            self.status = "completed";
        } else {
            self.stage += 1;
            if matches!(self.steps[self.stage].phase, Lift | Push) {
                self.loads[self.steps[self.stage].lane].peak_n = 0.;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
