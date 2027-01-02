//! Contact-verified assembly. The observer never sets a part pose or installs
//! a constraint. It can authorize the next motion or stop with the kit held.
mod plan;
#[cfg(test)]
mod tests;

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
use crate::{
    lifecycle::{Action, Amount, Entity, Event, Ledger, Opening, Unit},
    Error,
};
use plan::{Phase::*, Plan};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Default, Serialize)]
struct JointReading {
    part: String,
    driver_n: f64,
    peak_driver_n: f64,
    unlock_n: f64,
    latch_n: f64,
    bed_n: f64,
    frame_n: f64,
    pad_n: f64,
    travel_mm: f64,
    error_mm: f64,
    retained: bool,
}

#[derive(Clone, Default, Serialize)]
struct SeatReading {
    part: String,
    support: String,
    gate_n: f64,
    support_n: f64,
    drop_mm: f64,
    error_mm: f64,
    seated: bool,
}

#[derive(Clone, Default, Serialize)]
struct Measurements {
    lift_mm: f64,
    frame_support_n: f64,
    load_n: f64,
    peak_lift_mm: f64,
    proof_ticks: u64,
    minimum_load_n: f64,
    maximum_error_mm: f64,
    aligned: bool,
    retained: bool,
}

#[derive(Clone)]
struct JointSensor {
    initial_x: f64,
    driver: BodyContact,
    unlock: BodyContact,
    latch: BodyContact,
    bed: BodyContact,
    frame: BodyContact,
    pad: BodyContact,
}

#[derive(Clone)]
struct SeatSensor {
    initial_z: f64,
    gate: BodyContact,
    support: BodyContact,
    feed: usize,
}

#[derive(Clone)]
pub(super) struct Assembly {
    plan: Plan,
    ledger: Ledger,
    stage: usize,
    status: &'static str,
    trace: Vec<Value>,
    frame_z: f64,
    bed: BodyContact,
    release: usize,
    drivers: Vec<JointSensor>,
    gates: Vec<SeatSensor>,
    joints: Vec<JointReading>,
    seats: Vec<SeatReading>,
    measurements: Measurements,
    required_samples: u64,
    settled: u64,
    escaped: Option<String>,
}

fn point(f: &Feedback, body: &str) -> Result<[f64; 3], Error> {
    position(f, body).ok_or_else(|| fail("Missing assembly body"))
}

impl Execution {
    pub(super) fn bind_assembly(&mut self, raw: &Value) -> Result<(), Error> {
        let plan: Plan =
            serde_json::from_value(raw.clone()).map_err(|_| fail("Invalid assembly program"))?;
        let s = self
            .interactive
            .as_mut()
            .ok_or_else(|| fail("Expected interactive assembly"))?;
        let binding = s
            .agents
            .choices
            .get(&plan.owner)
            .filter(|_| {
                s.target
                    .as_ref()
                    .is_some_and(|t| t["instance_id"] == plan.owner)
            })
            .ok_or_else(|| fail("Expected selected assembly owner"))?;
        if s.stock.is_some()
            || s.production.is_some()
            || s.inventory.is_some()
            || plan.steps.len() > 32
        {
            return Err(fail("Invalid assembly ownership or stage count"));
        }
        let ledger = plan.inventory()?;
        let f = &self.feedback;
        let mut budget = 0.;
        let mut tolerance: f64 = 0.;
        for step in &plan.steps {
            let (action, _) = validate_invocation(
                &s.definitions,
                &self.axes,
                f,
                binding.invocation(Position::Axes(step.position.clone()))?,
            )?;
            let c = &action.completion;
            if !c.positions
                || c.dwell_s < plan.dwell_s
                || c.tolerance <= 0.
                || !c.conditions.is_empty()
            {
                return Err(fail(
                    "Assembly requires position feedback and sufficient dwell",
                ));
            }
            tolerance = tolerance.max(c.tolerance);
            budget += (c.timeout_s / self.timestep).ceil() + 1.;
        }
        if budget > MAX_TICKS as f64 {
            return Err(fail("Assembly exceeds portable tick budget"));
        }
        plan.validate(&f.positions, tolerance)?;
        let axes = binding.target["axes"]
            .as_array()
            .ok_or_else(|| fail("Missing assembly axes"))?;
        let body = |id: &str| {
            axes.iter()
                .find(|a| a["axis"] == id && a["unit"] == "mm")
                .and_then(|a| a["body"].as_str())
                .ok_or_else(|| fail("Missing assembly tool or wrong unit"))
        };
        let pair = |a: &str, b: &str| BodyContact::bind(f, a, b);
        let frame = point(f, &plan.frame)?;
        let mut drivers = vec![];
        for j in &plan.joints {
            let initial_x = point(f, &j.part)?[0];
            if (initial_x - frame[0] - j.seat_mm[0]) * f64::from(j.side) <= plan.alignment_mm {
                return Err(fail("Expected separated joint stock"));
            }
            drivers.push(JointSensor {
                initial_x,
                driver: pair(&j.part, body(&j.driver_axis)?)?,
                unlock: pair(&j.latch, body(&plan.unlock_axis)?)?,
                latch: pair(&j.part, &j.latch)?,
                bed: pair(&j.part, &plan.bed)?,
                frame: pair(&j.part, &plan.frame)?,
                pad: pair(&j.part, body(&plan.lift_axis)?)?,
            });
        }
        let mut gates = vec![];
        for item in &plan.seats {
            let initial_z = point(f, &item.part)?[2];
            if initial_z - frame[2] - item.seat_mm[2] <= plan.alignment_mm {
                return Err(fail("Expected raised feed stock"));
            }
            gates.push(SeatSensor {
                initial_z,
                gate: pair(&item.part, body(&item.gate_axis)?)?,
                support: pair(&item.part, &item.support)?,
                feed: plan
                    .steps
                    .iter()
                    .position(|s| s.position[&item.gate_axis] != f.positions[&item.gate_axis])
                    .expect("validated feed"),
            });
        }
        s.sequence = Some(Sequence::Assembly(Box::new(Assembly {
            bed: pair(&plan.frame, &plan.bed)?,
            frame_z: frame[2],
            drivers,
            gates,
            ledger,
            joints: plan
                .joints
                .iter()
                .map(|j| JointReading {
                    part: j.part.clone(),
                    ..Default::default()
                })
                .collect(),
            seats: plan
                .seats
                .iter()
                .map(|s| SeatReading {
                    part: s.part.clone(),
                    support: s.support.clone(),
                    ..Default::default()
                })
                .collect(),
            release: plan
                .steps
                .iter()
                .position(|s| s.phase == Release)
                .expect("validated release"),
            // N consecutive observations span N - 1 solver intervals.
            required_samples: super::dwell_samples(plan.dwell_s, self.timestep),
            plan,
            stage: 0,
            status: "running",
            trace: vec![],
            settled: 0,
            escaped: None,
            measurements: Measurements::default(),
        })));
        Ok(())
    }
}

impl Assembly {
    pub(super) fn running(&self) -> bool {
        self.status == "running"
    }

    pub(super) fn next_goal(&self) -> (&str, &Map) {
        (&self.plan.owner, &self.plan.steps[self.stage].position)
    }

    pub(super) fn snapshot(&self) -> Value {
        let p = &self.plan;
        let (reservations, input_ids, lineage) = if self.status == "completed" {
            let inputs = self
                .ledger
                .direct_inputs(&p.product)
                .expect("assembled product")
                .collect::<Vec<_>>();
            let ancestry = self.ledger.lineage(&p.product).expect("assembled product");
            (vec![], inputs, ancestry)
        } else {
            (
                p.kit.iter().map(|c| &c.id).collect(),
                vec![],
                Default::default(),
            )
        };
        json!({"status":self.status,"stage":self.stage,"phase":p.steps[self.stage].phase,
            "stage_count":p.steps.len(),"trace":self.trace,"measurements":self.measurements,
            "joints":self.joints,"seats":self.seats,"kit":p.kit,"product":p.product,
            "verified":input_ids.len(),"held":reservations.len(),"virtual":0,"reservations":reservations,
            "claims":crate::factory::inventory::exclusive_claims(&p.owner, reservations.iter().copied(), &[]),
            "input_ids":input_ids,"lineage":lineage,"lifecycle":self.ledger.history()})
    }

    fn assemble(&mut self, tick: u64) -> Result<(), Error> {
        let p = &self.plan;
        let mut counts = BTreeMap::new();
        for c in &p.kit {
            *counts.entry(c.material.clone()).or_default() += 1_u64;
        }
        let components = counts
            .into_iter()
            .map(|(material, quantity)| Amount {
                material,
                quantity,
                unit: Unit::Piece,
            })
            .collect();
        self.ledger.apply(Event {
            operation: "assemble".into(),
            expected_revision: 0,
            tick,
            at: p.owner.clone(),
            action: Action::Transform {
                process: "proof-load".into(),
                inputs: p.kit.iter().map(|c| c.id.clone()).collect(),
                outputs: vec![Entity {
                    id: p.product.clone(),
                    components,
                }],
            },
        })?;
        self.status = "completed";
        Ok(())
    }

    pub(super) fn sample(
        &mut self,
        f: &Feedback,
        tick: u64,
        boundary: Option<bool>,
    ) -> Result<(), Error> {
        if !self.running() || !BodyContact::complete(f) {
            return Err(fail("Invalid assembly state or incomplete contacts"));
        }
        let p = &self.plan;
        let phase = p.steps[self.stage].phase;
        let m = &mut self.measurements;
        let frame = point(f, &p.frame)?;
        let error =
            |pos: [f64; 3], seat| distance(std::array::from_fn(|i| pos[i] - frame[i]), seat);
        let stable = |id: &str| {
            observed(f, &format!("body:{id}:linear_speed_m_s")).is_some_and(|v| v <= 0.01)
        };
        m.frame_support_n = self.bed.force(f)?;
        m.lift_mm = frame[2] - self.frame_z;
        m.peak_lift_mm = m.peak_lift_mm.max(m.lift_mm);
        m.load_n = 0.;
        m.aligned = true;
        m.retained = true;
        let mut failed = None;
        for ((j, k), r) in p.joints.iter().zip(&self.drivers).zip(&mut self.joints) {
            let pos = point(f, &j.part)?;
            r.travel_mm = (k.initial_x - pos[0]) * f64::from(j.side);
            r.error_mm = error(pos, j.seat_mm);
            r.driver_n = k.driver.force(f)?;
            r.unlock_n = k.unlock.force(f)?;
            r.latch_n = k.latch.force(f)?;
            r.pad_n = k.pad.force(f)?;
            r.bed_n = k.bed.force(f)?;
            r.frame_n = k.frame.force(f)?;
            if phase == Insert {
                r.peak_driver_n = r.peak_driver_n.max(r.driver_n);
            }
            let aligned = r.error_mm <= p.alignment_mm && r.travel_mm > p.alignment_mm;
            r.retained =
                aligned && r.driver_n == 0. && r.unlock_n == 0. && r.latch_n >= p.minimum_n;
            m.aligned &= aligned;
            m.retained &= r.retained;
            m.load_n += r.pad_n;
            if self.stage > self.release {
                m.maximum_error_mm = m.maximum_error_mm.max(r.error_mm);
                // Re-engagement cannot erase a temporary loss of retention.
                if !r.retained {
                    self.escaped.get_or_insert_with(|| j.part.clone());
                }
            }
            let engaged = if self.stage >= self.release {
                r.retained
            } else if matches!(phase, Insert | Lock) {
                aligned && r.driver_n >= p.minimum_n
            } else {
                r.travel_mm.abs() <= p.alignment_mm && r.driver_n == 0.
            };
            let unlocked = if matches!(phase, Unlock | Insert) {
                r.unlock_n >= p.minimum_n
            } else {
                r.unlock_n == 0.
            };
            let supported = if phase == Proof {
                r.bed_n == 0. && r.frame_n >= p.minimum_n && r.pad_n >= p.load_n
            } else {
                r.bed_n >= p.minimum_n && r.pad_n == 0.
            };
            if !(engaged && unlocked && supported && stable(&j.part)) {
                failed.get_or_insert(j.part.as_str());
            }
        }
        for ((s, k), r) in p.seats.iter().zip(&self.gates).zip(&mut self.seats) {
            let pos = point(f, &s.part)?;
            r.error_mm = error(pos, s.seat_mm);
            // Measure the feed stroke in frame coordinates, even during lift.
            r.drop_mm = k.initial_z - (pos[2] - m.lift_mm);
            r.gate_n = k.gate.force(f)?;
            r.support_n = k.support.force(f)?;
            r.seated = r.gate_n == 0.
                && r.support_n >= p.minimum_n
                && r.error_mm <= p.alignment_mm
                && r.drop_mm > p.alignment_mm;
            m.aligned &= r.error_mm <= p.alignment_mm;
            // A part can unload momentarily during acceleration. A departure
            // from its seat, even if it settles back later, invalidates the run.
            if self.stage > k.feed {
                m.maximum_error_mm = m.maximum_error_mm.max(r.error_mm);
                if r.error_mm > p.alignment_mm || r.gate_n != 0. {
                    self.escaped.get_or_insert_with(|| s.part.clone());
                }
            }
            let supported = if self.stage >= k.feed {
                r.seated
            } else {
                r.gate_n >= p.minimum_n && r.support_n == 0. && r.drop_mm.abs() <= p.alignment_mm
            };
            if !supported || !stable(&s.part) {
                failed.get_or_insert(s.part.as_str());
            }
        }
        let supported = if phase == Proof {
            m.lift_mm >= p.minimum_lift_mm
                && m.lift_mm <= p.lift_mm + p.alignment_mm
                && m.frame_support_n == 0.
        } else {
            m.lift_mm.abs() <= p.alignment_mm && m.frame_support_n >= p.minimum_n
        };
        if !supported || !stable(&p.frame) {
            failed.get_or_insert(&p.frame);
        }
        let failure = self.escaped.as_deref().or(failed);
        self.settled = if failure.is_none() {
            self.settled + 1
        } else {
            0
        };
        if phase == Proof {
            m.proof_ticks = self.settled;
            m.minimum_load_n = match self.settled {
                0 => 0.,
                1 => m.load_n,
                _ => m.minimum_load_n.min(m.load_n),
            };
        }
        let Some(completed) = boundary else {
            return Ok(());
        };
        let cause = if !completed {
            Some("motion timeout")
        } else if self.settled < self.required_samples {
            Some(failure.unwrap_or("insufficient dwell"))
        } else {
            None
        };
        let stage = StageDecision::new(completed, self.settled >= self.required_samples);
        let mut row = json!({"stage":self.stage,"phase":phase,"tick":tick,
            "cause":cause,"settled_ticks":self.settled,
            "lift_mm":m.lift_mm,"frame_support_n":m.frame_support_n,"load_n":m.load_n,
            "aligned":m.aligned,"retained":m.retained});
        if phase == Proof {
            row["joints"] = json!(self.joints);
            row["seats"] = json!(self.seats);
        }
        self.trace.push(stage.record(row));
        if !stage.verified() {
            self.status = "blocked";
        } else if phase == Return {
            self.assemble(tick)?;
        } else {
            self.stage += 1;
            self.settled = 0;
        }
        Ok(())
    }
}
