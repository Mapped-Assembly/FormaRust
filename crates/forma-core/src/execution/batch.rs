//! Bounded transfer programs. One solver owns every body for the entire run.
//! Checkpoints contain observations and receipts, never authority to dispatch.
use super::stage::StageDecision;
use super::{
    fail,
    instance::{Binding, Position},
    live::MAX_TICKS,
    observed,
    transfer::{distance, position},
    validate_invocation, ActionRequest, Execution, Feedback, Map,
};
use super::{
    recovery::{RecoveryPolicy, Window},
    BodyContact,
};
use crate::{factory::inventory::Live, identifier, Error};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Program {
    owner: String,
    steps: Vec<Step>,
    loads: Vec<Load>,
    tolerance_mm: [f64; 3],
    minimum_support_n: f64,
    minimum_separation_mm: f64,
    max_linear_m_s: f64,
    max_angular_rad_s: f64,
    dwell_s: f64,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    position: Map,
    // A single retry with the obstructing mechanism actuated by the same solver.
    clearance: Option<Map>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Load {
    stage: usize,
    lot: String,
    payload: String,
    driver_axis: String,
    support: String,
    destination: String,
    destination_mm: [f64; 3],
    receive_material: Option<String>,
    departure_mm: Option<[f64; 3]>,
}

#[derive(Clone)]
struct Stop {
    axis: String,
    contact: BodyContact,
    jam: Window,
}

#[derive(Clone)]
struct Witness {
    source: [f64; 3],
    driver: String,
    push: BodyContact,
    stops: Vec<Stop>,
    support: BodyContact,
    peak: f64,
    settled: u64,
    status: &'static str,
    loaded_at: Option<[f64; 3]>,
    lost_support: bool,
    last: [f64; 3],
    separation: f64,
    force: f64,
    linear: f64,
    angular: f64,
}

#[derive(Clone)]
pub(super) struct Batch {
    program: Program,
    evidence: Vec<Witness>,
    stage: usize,
    retry: Option<Map>,
    status: &'static str,
    required_samples: u64,
    axis_tolerance: f64,
    trace: Vec<Value>,
}

/// Bound pairs may be sparse, but even one missing report invalidates
/// the continuous support history of a batch.
fn load_forces(
    f: &Feedback,
    push: &BodyContact,
    support: &BodyContact,
) -> Result<(f64, f64), Error> {
    Ok((push.force(f)?, support.force(f)?))
}

fn transact(inv: &mut Live, owner: &str, tick: u64, action: Value) -> Result<(), Error> {
    let revision = &inv.state["revision"];
    let request = json!({"apply":{"owner":owner,"operation":format!("batch-{revision}"),
        "expected_revision":revision,"tick":tick,"action":action}});
    inv.request(&request.to_string(), tick)?;
    Ok(())
}

impl Execution {
    pub(super) fn bind_batch(&mut self, raw: &Value) -> Result<(), Error> {
        let program: Program =
            serde_json::from_value(raw.clone()).map_err(|_| fail("Invalid batch program"))?;
        let session = self
            .interactive
            .as_mut()
            .ok_or_else(|| fail("Expected interactive batch"))?;
        let binding = session
            .agents
            .choices
            .get(&program.owner)
            .filter(|b| {
                session
                    .target
                    .as_ref()
                    .is_some_and(|t| t["instance_id"] == program.owner)
                    && b.target["axes"]
                        .as_array()
                        .is_some_and(|axes| axes.iter().all(|a| a["unit"] == "mm"))
            })
            .ok_or_else(|| fail("Batch requires the selected machine and millimetre axes"))?;
        let inv = session
            .inventory
            .as_mut()
            .ok_or_else(|| fail("Batch requires live inventory"))?;
        if session.transfer.is_some()
            || inv.state["warehouse"].is_null()
            || !(1..=32).contains(&program.steps.len())
            || !(1..=32).contains(&program.loads.len())
            || program
                .tolerance_mm
                .iter()
                .chain(&[
                    program.minimum_support_n,
                    program.minimum_separation_mm,
                    program.max_linear_m_s,
                    program.max_angular_rad_s,
                    program.dwell_s,
                ])
                .any(|n| *n <= 0. || !n.is_finite())
        {
            return Err(fail("Invalid batch limits or ownership"));
        }
        let mut budget = 0.;
        let mut axis_tolerance = 0.;
        for step in &program.steps {
            for goal in std::iter::once(&step.position).chain(&step.clearance) {
                let (action, _) = validate_invocation(
                    &session.definitions,
                    &self.axes,
                    &self.feedback,
                    binding.invocation(Position::Axes(goal.clone()))?,
                )?;
                let c = &action.completion;
                if c.dwell_s < program.dwell_s || c.tolerance <= 0. || !c.conditions.is_empty() {
                    return Err(fail(
                        "Batch requires positive position tolerance and sufficient dwell",
                    ));
                }
                axis_tolerance = c.tolerance;
                budget += (c.timeout_s / self.timestep).ceil() + 1.;
            }
        }
        if budget > MAX_TICKS as f64 {
            return Err(fail("Batch exceeds the portable tick budget"));
        }
        let axes = binding.target["axes"].as_array().unwrap();
        let mut lots = BTreeSet::new();
        let mut bodies = BTreeSet::new();
        let mut evidence = Vec::new();
        let mut received = 0;
        let mut occupied = BTreeSet::new();
        let mut dispatches = vec![0u64; program.steps.len()];
        for load in &program.loads {
            for id in [&load.lot, &load.payload, &load.destination, &load.support] {
                identifier(id, "live_batch")?;
            }
            let step = program
                .steps
                .get(load.stage)
                .ok_or_else(|| fail("Unknown batch stage"))?;
            occupied.insert(load.stage);
            let driver = axes
                .iter()
                .find(|a| a["axis"] == load.driver_axis)
                .and_then(|a| a["body"].as_str())
                .ok_or_else(|| fail("Unknown driver axis"))?;
            let source = position(&self.feedback, &load.payload)
                .ok_or_else(|| fail("Missing batch payload"))?;
            let contact = |other: &str| BodyContact::bind(&self.feedback, &load.payload, other);
            let push = contact(driver)?;
            let support = contact(&load.support)?;
            let distinct = |a: [f64; 3], b: [f64; 3]| {
                (0..3).any(|i| (a[i] - b[i]).abs() > 2. * program.tolerance_mm[i])
            };
            if !lots.insert(&load.lot)
                || !bodies.insert(&load.payload)
                || axes.iter().any(|a| a["body"] == load.payload)
                || driver == load.support
                || !distinct(source, load.destination_mm)
                || step
                    .clearance
                    .as_ref()
                    .is_some_and(|c| c[&load.driver_axis] != step.position[&load.driver_axis])
                || load.departure_mm.is_some_and(|end| {
                    load.receive_material.is_some()
                        || load.stage + 1 >= program.steps.len()
                        || !distinct(load.destination_mm, end)
                        || !axes.iter().any(|a| a["body"] == load.support)
                })
            {
                return Err(fail("Invalid batch station, load, driver or carrier"));
            }
            if let Some(material) = &load.receive_material {
                identifier(material, "live_batch.receive_material")?;
                if inv.state["lots"].get(&load.lot).is_some()
                    || inv.state["warehouse"]["limits"]["dock"] != load.destination
                {
                    return Err(fail("Receive requires a new lot at the declared dock"));
                }
                received += 1;
            } else {
                let when = if load.departure_mm.is_some() {
                    program.steps.len() - 1
                } else {
                    load.stage
                };
                dispatches[when] += 1;
                let lot = &inv.state["lots"][&load.lot];
                if lot["quantity"] != 1 || lot["unit"] != "piece" {
                    return Err(fail("Batch requires one piece per reserved lot"));
                }
                transact(
                    inv,
                    &program.owner,
                    0,
                    json!({"kind":"reserve","lot":load.lot,"amount":lot}),
                )?;
            }
            evidence.push(Witness {
                source,
                driver: driver.into(),
                push,
                stops: axes
                    .iter()
                    .filter(|a| {
                        step.clearance.as_ref().is_some_and(|c| {
                            let id = a["axis"].as_str().unwrap();
                            c[id] != step.position[id]
                        })
                    })
                    .map(|a| {
                        Ok(Stop {
                            axis: a["axis"].as_str().unwrap().into(),
                            contact: contact(a["body"].as_str().unwrap())?,
                            jam: Window::default(),
                        })
                    })
                    .collect::<Result<_, Error>>()?,
                support,
                peak: 0.,
                settled: 0,
                status: if load.receive_material.is_some() {
                    "pending"
                } else {
                    "reserved"
                },
                loaded_at: None,
                lost_support: false,
                last: source,
                separation: 0.,
                force: 0.,
                linear: 0.,
                angular: 0.,
            });
        }
        let limits = &inv.state["warehouse"]["limits"];
        if program.loads.iter().any(|l| l.departure_mm.is_some()) {
            occupied.insert(program.steps.len() - 1);
        }
        if occupied.len() != program.steps.len()
            || limits["receiving_slots"].as_u64().unwrap_or(0) < received
            || inv.state["lots"].as_object().map(|v| v.len())
                != Some(lots.len() - received as usize)
            || dispatches
                .iter()
                .any(|n| *n > limits["dispatch_per_tick"].as_u64().unwrap_or(0))
        {
            return Err(fail("Unbound stage or insufficient warehouse capacity"));
        }
        session.batch = Some(Batch {
            required_samples: super::dwell_samples(program.dwell_s, self.timestep),
            program,
            evidence,
            stage: 0,
            retry: None,
            status: "running",
            axis_tolerance,
            trace: vec![],
        });
        Ok(())
    }

    pub(super) fn continue_sequence(&mut self) -> Result<(), Error> {
        let s = self.interactive.as_mut().unwrap();
        let (owner, goal) = if let Some(batch) = s.batch.as_ref().filter(|b| b.running()) {
            (batch.program.owner.as_str(), batch.goal())
        } else if let Some(sequence) = s.sequence.as_ref().filter(|p| p.running()) {
            sequence.next_goal()
        } else {
            return Ok(());
        };
        let binding = s.agents.choices[owner].clone();
        let revision = s.revision;
        let request = ActionRequest {
            epoch: s.epoch.clone(),
            expected_revision: revision,
            request_id: s.lineage.last().map_or_else(
                || format!("history-{revision}"),
                |edge| edge.request_id(revision),
            ),
            action_id: binding.action.clone(),
            parameters: binding.invocation(Position::Axes(goal.clone()))?.parameters,
        };
        s.agents.active = Some(binding.clone());
        self.dispatch_bound(request, Some(&binding))?;
        self.interactive.as_mut().unwrap().agents.active = None;
        Ok(())
    }
}

impl Batch {
    pub(super) fn running(&self) -> bool {
        self.status == "running"
    }

    fn goal(&self) -> &Map {
        self.retry
            .as_ref()
            .unwrap_or(&self.program.steps[self.stage].position)
    }

    pub(super) fn authorize(
        &self,
        binding: Option<&Binding>,
        request: &ActionRequest,
    ) -> Result<(), Error> {
        let binding = binding
            .filter(|b| self.running() && b.target["instance_id"] == self.program.owner)
            .ok_or_else(|| fail("Expected active batch owner"))?;
        if binding
            .invocation(Position::Axes(self.goal().clone()))?
            .parameters
            != request.parameters
        {
            return Err(fail("Position differs from pinned batch goal"));
        }
        Ok(())
    }

    pub(super) fn sample(
        &mut self,
        f: &Feedback,
        inv: &mut Live,
        tick: u64,
        boundary: Option<bool>,
    ) -> Result<(), Error> {
        let p = &self.program;
        let departing = self.stage + 1 == p.steps.len();
        let mut physical = true;
        let mut ready = Vec::new();
        let step = &p.steps[self.stage];
        let mut stops = Map::new();
        // Batch gates require positive pressure throughout the pinned dwell.
        let recovery = RecoveryPolicy {
            minimum_n: 0.,
            required_samples: self.required_samples,
        };
        for (index, (l, w)) in p.loads.iter().zip(&mut self.evidence).enumerate() {
            if l.stage > self.stage || matches!(w.status, "dispatched" | "received") {
                continue;
            }
            let reading = |name: &str| {
                observed(f, &format!("body:{}:{name}", l.payload))
                    .ok_or_else(|| fail("Missing load velocity"))
            };
            let point = |id: &str| position(f, id).ok_or_else(|| fail("Missing batch body"));
            w.last = point(&l.payload)?;
            let driver = point(&w.driver)?;
            let travel = distance(l.destination_mm, w.source);
            w.separation = (0..3)
                .map(|i| (w.last[i] - driver[i]) * (l.destination_mm[i] - w.source[i]))
                .sum::<f64>()
                / travel;
            w.linear = reading("linear_speed_m_s")?;
            w.angular = reading("angular_speed_rad_s")?;
            let (force, support) = load_forces(f, &w.push, &w.support)?;
            w.force = support;
            if l.stage == self.stage {
                w.peak = w.peak.max(force);
            }
            let supported = w.force >= p.minimum_support_n;
            if let Some(offset) = w.loaded_at {
                let carrier = point(&l.support)?;
                w.lost_support |= !supported
                    || force > 0.
                    || (0..3)
                        .any(|i| (w.last[i] - carrier[i] - offset[i]).abs() > p.tolerance_mm[i]);
                if !departing {
                    physical &= !w.lost_support;
                    continue;
                }
            }
            let target = if departing {
                l.departure_mm.unwrap_or(l.destination_mm)
            } else {
                l.destination_mm
            };
            let at_goal = (0..3).all(|i| (w.last[i] - target[i]).abs() <= p.tolerance_mm[i]);
            let axis = f
                .positions
                .get(&l.driver_axis)
                .ok_or_else(|| fail("Missing batch axis"))?;
            if l.stage == self.stage {
                let stalled = (axis - step.position[&l.driver_axis]).abs() > self.axis_tolerance;
                for stop in &mut w.stops {
                    let n = stop.contact.force(f)?;
                    if recovery.observe(&mut stop.jam, tick, stalled, force, n)
                        && boundary.is_some()
                    {
                        stops.insert(stop.axis.clone(), n);
                    }
                }
            }
            let settled = w.peak > 0.
                && force == 0.
                && supported
                && !w.lost_support
                && (axis - p.steps[l.stage].position[&l.driver_axis]).abs() <= self.axis_tolerance
                && w.separation > p.minimum_separation_mm
                && at_goal
                && w.linear.abs() <= p.max_linear_m_s
                && w.angular.abs() <= p.max_angular_rad_s;
            w.settled = if settled { w.settled + 1 } else { 0 };
            // N elapsed intervals require N+1 consecutive measured samples.
            if w.settled < self.required_samples {
                physical = false;
            } else {
                ready.push(index);
            }
        }
        let Some(completed) = boundary else {
            return Ok(());
        };
        let stage = StageDecision::new(completed, physical);
        self.trace.push(stage.record(
            json!({"tick":tick,"stage":self.stage,"clearance":self.retry.is_some(),
            "obstruction_n":stops,"measurements":self.measurements()}),
        ));
        if !completed && !physical && self.retry.is_none() && !stops.is_empty() {
            let mut retry = step.position.clone();
            let allowed = step.clearance.as_ref().expect("bound clearance axes");
            for axis in stops.keys() {
                retry.insert(axis.clone(), allowed[axis]);
            }
            for (l, w) in p.loads.iter().zip(&mut self.evidence) {
                for stop in &mut w.stops {
                    stop.jam = Window::default();
                }
                if l.stage == self.stage && w.settled < self.required_samples {
                    w.peak = 0.;
                    w.settled = 0;
                }
            }
            self.retry = Some(retry);
            return Ok(());
        }
        // A missed lane cannot erase a neighbour's independently observed
        // delivery. Departure of a common carrier is an all-load transaction.
        let carrier = departing && p.loads.iter().any(|l| l.departure_mm.is_some());
        if !carrier || stage.verified() {
            for index in ready {
                let l = &p.loads[index];
                let w = &mut self.evidence[index];
                if let Some(material) = &l.receive_material {
                    transact(
                        inv,
                        &p.owner,
                        tick,
                        json!({"kind":"receive","delivery":l.lot,
                        "entity":{"id":l.lot,"components":[{"material":material,"quantity":1,"unit":"piece"}]}}),
                    )?;
                    w.status = "received";
                } else if l.departure_mm.is_some() && !departing {
                    let support = position(f, &l.support).unwrap();
                    w.loaded_at = Some(std::array::from_fn(|i| w.last[i] - support[i]));
                    w.status = "loaded";
                    w.settled = 0;
                } else {
                    let reservation = inv.state["reservations"]
                        .as_object()
                        .unwrap()
                        .iter()
                        .find(|(_, h)| h["lot"] == l.lot)
                        .ok_or_else(|| fail("Missing load reservation"))?
                        .0;
                    transact(
                        inv,
                        &p.owner,
                        tick,
                        json!({"kind":"dispatch","shipment":l.lot,
                        "reservation":reservation,"destination":l.destination}),
                    )?;
                    w.status = "dispatched";
                }
            }
        }
        if !stage.verified() {
            self.status = "blocked";
        } else if departing {
            self.status = "completed";
        } else {
            self.stage += 1;
            self.retry = None;
        }
        Ok(())
    }

    fn measurements(&self) -> Vec<Value> {
        self.program.loads.iter().zip(&self.evidence).map(|(l,w)|json!({
            "lot":l.lot,"payload":l.payload,"status":w.status,"source_mm":w.source,"position_mm":w.last,
            "driver_contact":w.peak>0.,"peak_driver_n":w.peak,"separation_mm":w.separation,
            "support_n":w.force,"lost_support":w.lost_support,"stable_samples":w.settled,
            "linear_m_s":w.linear,"angular_rad_s":w.angular
        })).collect()
    }

    pub(super) fn snapshot(&self, inv: &Live) -> Value {
        let mut state = inv.state.clone();
        for receipt in state["receipts"].as_array_mut().unwrap() {
            receipt["mode"] = json!("mujoco");
        }
        state["batch"] = json!({"status":self.status,"stage":self.stage,"clearance":self.retry.is_some(),
            "loads":self.measurements(),"trace":self.trace});
        state
    }
}

#[test]
fn batch_rejects_partial_reports_even_with_explicit_forces() {
    let push = r#"body_contact:["carton","driver"]"#;
    let support = r#"body_contact:["bed","carton"]"#;
    let mut frame = Feedback {
        time_s: 0.,
        positions: Map::new(),
        observations: Map::from([
            ("contact_pairs_complete".into(), 1.),
            ("body_contact_pairs_complete".into(), 1.),
            ("body:carton:x_mm".into(), 0.),
            ("body:driver:x_mm".into(), 0.),
            ("body:bed:x_mm".into(), 0.),
            (push.into(), 1.),
            (support.into(), 0.49),
        ]),
        fault: None,
        joints: vec![],
    };
    let push = BodyContact::bind(&frame, "carton", "driver").unwrap();
    let support = BodyContact::bind(&frame, "carton", "bed").unwrap();
    frame.observations.remove("body_contact_pairs_complete");
    assert!(load_forces(&frame, &push, &support).is_err());
    frame
        .observations
        .insert("body_contact_pairs_complete".into(), 1.);
    assert_eq!(load_forces(&frame, &push, &support).unwrap(), (1., 0.49));
    frame.observations.remove(push.key());
    assert_eq!(load_forces(&frame, &push, &support).unwrap(), (0., 0.49));
    frame
        .observations
        .insert("contact_pairs_complete".into(), 0.);
    assert!(load_forces(&frame, &push, &support).is_err());
}

#[cfg(test)]
mod recovery_tests;
