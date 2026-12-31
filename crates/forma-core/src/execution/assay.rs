//! Guided delivery and metered colorimetry. One pinned machine owns the rail
//! and all heads. A bench may stop or retry without consuming its peers' lots.
mod chemistry;
mod instruments;

use super::{
    fail,
    instance::Position,
    live::MAX_TICKS,
    observed,
    sequence::Sequence,
    transfer::{distance, position},
    validate_invocation, Execution, Feedback, Map,
};
use crate::{identifier, observation::contact_key, Error};
use chemistry::{Assay, Method, Settings};
use instruments::{Bottle, Meter};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    owner: String,
    carrier: String,
    shuttle_axis: String,
    reach_axis: String,
    fork_axis: String,
    clearance_mm: f64,
    travel_mm: f64,
    alignment_mm: f64,
    minimum_n: f64,
    dwell_s: f64,
    mg_per_mm: f64,
    gap_mm: f64,
    method: Method,
    benches: Vec<Bench>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bench {
    settings: Settings,
    intake: String,
    receiver: String,
    origin_mm: [f64; 3],
    destination_mm: [f64; 3],
    index_mm: f64,
    pick_mm: f64,
    place_mm: f64,
    // Method lot order followed by the drain gate.
    pumps: [Pump; 5],
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pump {
    axis: String,
    piston: String,
}

#[derive(Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Stage,
    Index,
    Approach,
    Lift,
    Carry,
    Seat,
    Withdraw,
    Dispense,
    Release,
    Drain,
    Reset,
}
use Phase::*;

impl Phase {
    fn analytical(self) -> bool {
        matches!(self, Dispense | Release | Drain | Reset)
    }
}

#[derive(Clone)]
struct Station {
    assay: Assay,
    request: Option<[u64; 4]>,
    correction_mm: f64,
    settled: u64,
}

#[derive(Clone)]
pub(super) struct Analyzer {
    plan: Plan,
    stations: Vec<Station>,
    bottles: Vec<Bottle>,
    meters: Vec<Meter>,
    fork: String,
    goal: Map,
    phase: Phase,
    lane: usize,
    round: usize,
    status: &'static str,
    trace: Vec<Value>,
    required: u64,
    settled: u64,
}

fn point(f: &Feedback, body: &str) -> Result<[f64; 3], Error> {
    position(f, body).ok_or_else(|| fail("Missing assay body"))
}

fn pair(f: &Feedback, a: &str, b: &str) -> Result<String, Error> {
    let key = contact_key(a, b).replacen("contact:", "body_contact:", 1);
    observed(f, &key).ok_or_else(|| fail("Unavailable assay contact"))?;
    Ok(key)
}

impl Execution {
    pub(super) fn bind_assay(&mut self, raw: &Value) -> Result<(), Error> {
        let p: Plan =
            serde_json::from_value(raw.clone()).map_err(|_| fail("Invalid assay plan"))?;
        let s = self
            .interactive
            .as_mut()
            .ok_or_else(|| fail("Expected interactive assay"))?;
        let binding = s
            .agents
            .choices
            .get(&p.owner)
            .filter(|_| {
                s.target
                    .as_ref()
                    .is_some_and(|t| t["instance_id"] == p.owner)
            })
            .ok_or_else(|| fail("Expected selected assay owner"))?;
        let f = &self.feedback;
        identifier(&p.carrier, "assay.carrier")?;
        if s.stock.is_some()
            || !(1..=8).contains(&p.benches.len())
            || [
                p.minimum_n,
                p.mg_per_mm,
                p.gap_mm,
                p.clearance_mm,
                p.alignment_mm,
                p.dwell_s,
                p.travel_mm,
            ]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.)
            || p.clearance_mm <= p.alignment_mm
            || p.travel_mm <= p.clearance_mm + p.alignment_mm
        {
            return Err(fail("Invalid assay limits or ownership"));
        }
        let axes = binding.target["axes"]
            .as_array()
            .ok_or_else(|| fail("Missing assay axes"))?;
        let axis = |id: &str| {
            axes.iter()
                .find(|a| a["axis"] == id && a["unit"] == "mm" && a["minimum"] == 0.)
                .ok_or_else(|| fail("Assay requires independent millimetre axes"))
        };
        let body = |id: &str| {
            axis(id)?["body"]
                .as_str()
                .ok_or_else(|| fail("Missing assay tool"))
        };
        let fork = body(&p.fork_axis)?.to_owned();
        let home = point(f, &fork)?;
        let mut stations = vec![];
        let mut bottles = vec![];
        let mut meters = vec![];
        let mut names = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut targets = Map::from([(p.fork_axis.clone(), p.travel_mm)]);
        for (i, b) in p.benches.iter().enumerate() {
            let at = |reach: f64| {
                [
                    home[0] + b.index_mm,
                    home[1] + reach,
                    home[2] + p.clearance_mm,
                ]
            };
            if !names.insert(&b.settings.id)
                || matches!(p.carrier.as_str(), "Intake" | "waste" | "cell")
                || b.settings.id == p.carrier
                || !ids.insert(&b.settings.sample)
                || (i == 0 && b.index_mm != 0.)
                || (i > 0 && b.index_mm <= p.benches[i - 1].index_mm + p.alignment_mm)
                || b.pick_mm <= p.alignment_mm
                || b.place_mm <= b.pick_mm + 2. * p.alignment_mm
                || distance(at(b.pick_mm), b.origin_mm) > p.alignment_mm
                || distance(at(b.place_mm), b.destination_mm) > p.alignment_mm
            {
                return Err(fail("Invalid bottle route or repeated assay station"));
            }
            targets.insert(p.shuttle_axis.clone(), b.index_mm);
            let reach = targets.entry(p.reach_axis.clone()).or_default();
            *reach = reach.max(b.place_mm);
            let assay = Assay::new(&p.method, &b.settings)?;
            stations.push(Station {
                assay,
                request: None,
                correction_mm: 0.,
                settled: 0,
            });
            bottles.push(Bottle::new(f, b, &fork, p.alignment_mm)?);
            for pump in &b.pumps {
                let max = axis(&pump.axis)?["maximum"]
                    .as_f64()
                    .ok_or_else(|| fail("Missing travel limit"))?;
                meters.push(Meter::new(f, pump, body(&pump.axis)?, max)?);
                targets.insert(
                    pump.axis.clone(),
                    p.gap_mm + p.method.charge_mg() as f64 / p.mg_per_mm,
                );
            }
        }
        if targets.len() != 3 + meters.len() || targets.len() != axes.len() {
            return Err(fail("Duplicate or missing assay drive"));
        }
        // All ordinary goals lie between zero and the simultaneous maxima.
        // A short-draw correction is checked against the remaining travel at run time.
        let (action, _) = validate_invocation(
            &s.definitions,
            &self.axes,
            f,
            binding.invocation(Position::Axes(targets.clone()))?,
        )?;
        let c = &action.completion;
        let required = (p.dwell_s / self.timestep).ceil() + 1.;
        // Six carrier stages per lane and four stages for each of eight
        // readings, one independent control retry and one short-fill retry.
        let budget =
            (6 * stations.len() + 4 * 10) as f64 * ((c.timeout_s / self.timestep).ceil() + 1.);
        if !c.positions
            || !c.conditions.is_empty()
            || c.tolerance <= 0.
            || c.tolerance >= p.alignment_mm
            || c.dwell_s < p.dwell_s
            || budget > MAX_TICKS as f64
        {
            return Err(fail("Invalid assay dwell, travel or tick budget"));
        }
        targets.values_mut().for_each(|v| *v = 0.);
        s.sequence = Some(Sequence::Assay(Box::new(Analyzer {
            plan: p,
            stations,
            bottles,
            meters,
            fork,
            goal: targets,
            phase: Stage,
            lane: 0,
            round: 0,
            status: "running",
            trace: vec![],
            required: required as u64,
            settled: 0,
        })));
        Ok(())
    }
}

impl Analyzer {
    pub(super) fn running(&self) -> bool {
        self.status == "running"
    }

    pub(super) fn next_goal(&self) -> (&str, &Map) {
        (&self.plan.owner, &self.goal)
    }

    pub(super) fn snapshot(&self) -> Value {
        let benches: Vec<_> = self.stations.iter().map(|s| s.assay.snapshot()).collect();
        let reservations: Vec<_> = self
            .stations
            .iter()
            .zip(&self.plan.benches)
            .filter(|(s, _)| !s.assay.accepted())
            .map(|(_, b)| &b.settings.sample)
            .collect();
        json!({"phase":self.phase,"stage":self.trace.len()-usize::from(!self.running()),"round":self.round,
            "lane":self.lane,"status":self.status,"verified":benches.len()-reservations.len(),
            "held":reservations.len(),"virtual":0,"reservations":reservations,
            "benches":benches,"trace":self.trace,"bottles":self.bottles,"meters":self.meters,
            "method":self.plan.method,"mg_per_mm":self.plan.mg_per_mm})
    }

    fn begin_round(&mut self) {
        for s in &mut self.stations {
            s.request = s.assay.request();
        }
        if self.stations.iter().all(|s| s.request.is_none()) {
            self.status = if self.stations.iter().all(|s| s.assay.accepted()) {
                "completed"
            } else {
                "blocked"
            };
        } else {
            if self.phase == Reset {
                self.round += 1;
            }
            self.phase = Dispense;
        }
    }

    fn advance(&mut self) {
        self.settled = 0;
        match self.phase {
            Stage | Index => self.phase = Approach,
            Approach => self.phase = Lift,
            Lift => self.phase = Carry,
            Carry => self.phase = Seat,
            Seat => self.phase = Withdraw,
            Withdraw if self.lane + 1 < self.stations.len() => {
                self.lane += 1;
                self.phase = Index;
            }
            Withdraw | Reset => self.begin_round(),
            Dispense => self.phase = Release,
            Release => self.phase = Drain,
            Drain => self.phase = Reset,
        }
        if !self.running() {
            return;
        }
        let p = &self.plan;
        let b = &p.benches[self.lane];
        self.goal.values_mut().for_each(|v| *v = 0.);
        self.goal.insert(p.shuttle_axis.clone(), b.index_mm);
        if matches!(self.phase, Approach | Lift | Carry | Seat) {
            self.goal.insert(
                p.reach_axis.clone(),
                if matches!(self.phase, Approach | Lift) {
                    b.pick_mm
                } else {
                    b.place_mm
                },
            );
        }
        if matches!(self.phase, Lift | Carry) {
            self.goal.insert(p.fork_axis.clone(), p.travel_mm);
        }
        for (s, bank) in self.stations.iter_mut().zip(self.meters.as_chunks::<5>().0) {
            s.settled = 0;
            let Some(doses) = s.request else { continue };
            if self.phase == Drain {
                self.goal.insert(
                    bank[4].axis.clone(),
                    p.gap_mm + p.method.charge_mg() as f64 / p.mg_per_mm,
                );
            } else if self.phase == Dispense {
                for (i, &mg) in doses.iter().enumerate().filter(|(_, mg)| **mg > 0) {
                    let mut stroke = p.gap_mm + mg as f64 / p.mg_per_mm;
                    if i == 3 && s.assay.stroke_correction() {
                        stroke += s.correction_mm;
                    }
                    if stroke > bank[i].limit_mm {
                        s.assay.block("insufficient_travel");
                        s.request = None;
                        break;
                    }
                    self.goal.insert(bank[i].axis.clone(), stroke);
                }
            }
        }
    }

    pub(super) fn sample(
        &mut self,
        f: &Feedback,
        tick: u64,
        boundary: Option<bool>,
    ) -> Result<(), Error> {
        if !self.running()
            || observed(f, "contact_pairs_complete") != Some(1.)
            || observed(f, "body_contact_pairs_complete") != Some(1.)
        {
            return Err(fail("Invalid assay state or incomplete contacts"));
        }
        let p = &self.plan;
        let fork = point(f, &self.fork)?;
        let mut failure = None;
        for (i, bottle) in self.bottles.iter_mut().enumerate() {
            let valid = bottle.observe(f, p, i, self.lane, self.phase, fork)?;
            if !valid {
                failure.get_or_insert(bottle.part.as_str());
            }
        }
        self.settled = if failure.is_none() {
            self.settled + 1
        } else {
            0
        };
        for (s, bank) in self
            .stations
            .iter_mut()
            .zip(self.meters.as_chunks_mut::<5>().0)
        {
            let mut valid = true;
            for meter in bank {
                valid &= meter.observe(f, self.goal[&meter.axis] > 0., p.minimum_n)?;
            }
            s.settled = if valid { s.settled + 1 } else { 0 };
        }
        let Some(completed) = boundary else {
            return Ok(());
        };
        let mut cause = if !completed {
            Some("motion timeout".to_owned())
        } else if self.settled < self.required {
            Some(failure.unwrap_or("bottle dwell").to_owned())
        } else {
            None
        };
        let mut row = json!({"stage":self.trace.len(),"phase":self.phase,"tick":tick,"lane":self.lane,
            "round":self.round,"settled_ticks":self.settled,
            "motion":if completed{"completed"}else{"timed_out"}});
        // A local pressure or stroke failure holds only the affected sample.
        // Record it in this row even when the other benches can continue.
        let mut local_failure = None;
        if self.phase.analytical() {
            let mut draws = vec![];
            let mut holds = vec![];
            for (s, bank) in self.stations.iter_mut().zip(self.meters.as_chunks::<5>().0) {
                holds.push(s.settled);
                let fault = s.meter_failure(p, bank, self.phase, self.required);
                local_failure = local_failure.or(fault);
                let dose = s.finish(p, bank, tick, self.phase, cause.as_deref().or(fault))?;
                draws.push(dose);
            }
            row["meter_ticks"] = json!(holds);
            if self.phase == Dispense {
                row["doses_mg"] = json!(draws);
            }
            if matches!(self.phase, Dispense | Drain) {
                row["meters"] = json!(self.meters);
            }
        } else {
            if self.stations.iter().any(|s| s.settled < self.required) {
                cause.get_or_insert("meter not home".into());
            }
            if cause.is_none() {
                let a = &mut self.stations[self.lane].assay;
                let bottle = &mut self.bottles[self.lane];
                match self.phase {
                    Lift => {
                        a.pickup(tick, &p.carrier)?;
                        bottle.location = p.carrier.clone();
                    }
                    Seat => {
                        a.deliver(tick, &p.carrier)?;
                        bottle.location = p.benches[self.lane].settings.id.clone();
                    }
                    _ => {}
                }
            }
            row["bottles"] = json!(self.bottles);
        }
        let verdict = cause.as_deref().or(local_failure);
        row["verified"] = json!(verdict.is_none());
        row["cause"] = json!(verdict);
        self.trace.push(row);
        if let Some(why) = cause {
            for s in &mut self.stations {
                if !s.assay.accepted() {
                    s.assay.block(&why);
                }
            }
            self.status = "blocked";
        } else {
            self.advance();
        }
        Ok(())
    }
}

impl Station {
    fn meter_failure(
        &self,
        p: &Plan,
        bank: &[Meter; 5],
        phase: Phase,
        required: u64,
    ) -> Option<&'static str> {
        self.request?;
        // Capping the debit to the stock on hand must never disguise an
        // oversized stroke as a correct dose from a nearly empty source.
        if phase == Dispense
            && bank
                .iter()
                .zip(self.assay.available())
                .any(|(meter, available)| meter.mass(p.mg_per_mm) > available)
        {
            return Some("overdraw");
        }
        if phase == Drain
            && (self.settled < required
                || bank[4].mass(p.mg_per_mm).abs_diff(p.method.charge_mg())
                    > p.method.tolerance_mg())
        {
            return Some("drain");
        }
        (self.settled < required).then_some("meter")
    }

    // Commit the observed displacement even on a short draw. A missing drain
    // stroke leaves the actual aliquot in the cell and stops only this bench.
    fn finish(
        &mut self,
        p: &Plan,
        bank: &[Meter; 5],
        tick: u64,
        phase: Phase,
        failure: Option<&str>,
    ) -> Result<Option<[u64; 4]>, Error> {
        let Some(wanted) = self.request else {
            return Ok(None);
        };
        let mut dose = None;
        if phase == Dispense {
            let stock = self.assay.available();
            let masses = std::array::from_fn(|i| bank[i].mass(p.mg_per_mm).min(stock[i]));
            self.assay.fill(tick, masses)?;
            if masses[3] < wanted[3] && !self.assay.stroke_correction() {
                self.correction_mm = (wanted[3] - masses[3]) as f64 / p.mg_per_mm;
            }
            dose = Some(masses);
        }
        if let Some(cause) = failure {
            self.assay.block(cause);
            self.request = None;
        } else if phase == Release {
            self.assay.read(tick)?;
        } else if phase == Drain {
            self.assay.drain(tick)?;
        } else if phase == Reset {
            self.assay.reset(tick)?;
        }
        Ok(dose)
    }
}
