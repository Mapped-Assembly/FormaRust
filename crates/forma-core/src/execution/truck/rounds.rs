//! Re-arm only the transfer gates. The engine, actuator commands, clock,
//! reservations and every free body survive both returns and reloads.
use super::{
    body, fail, force, reverse::Reverse, Contacts, Dispatch, Dwell, Error, Execution, Feedback,
    Map, Phase, Spec, Transfer, Vehicle, DWELL_MS, RETURN_MM_S, SUPPORT_N,
};
use crate::factory::TripGates;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stock {
    payload: String,
    payload_geom: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reload {
    feed_mm: f64,
    fingers: BTreeMap<String, String>,
    stock: BTreeMap<String, Stock>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    feeder: String,
    pitch_mm: f64,
    reloads: Vec<Reload>,
}

#[derive(Clone, Default)]
struct Staging {
    feed_peak: Map,
    push_peak: Map,
    dwell: BTreeMap<String, Dwell>,
    receipts: BTreeMap<String, Value>,
}

#[derive(Clone)]
pub(super) struct Cycles {
    gates: Vec<TripGates>,
    history: Vec<Value>,
    staged: Staging,
    reverse: Reverse,
    reverse_start: u32,
    parking: Option<Value>,
    stored: Vec<(String, String, String, f64)>,
}

impl Plan {
    pub(super) fn bind<'a>(
        &'a self,
        spec: &Spec,
        contacts: &BTreeMap<String, Contacts>,
        e: &Execution,
        owned: &mut BTreeSet<&'a String>,
    ) -> Result<Box<Cycles>, Error> {
        let r = spec.delivery.as_ref().unwrap();
        let axis = |id: &str| {
            e.axes
                .iter()
                .find(|a| a.axis_id == id)
                .ok_or_else(|| fail("Missing reload axis"))
        };
        let feed = axis(&self.feeder)?;
        let span = self.pitch_mm * self.reloads.len() as f64;
        if !(1..=2).contains(&self.reloads.len())
            || self.pitch_mm < 40.
            || r.receiver_x_mm + span + 15. >= r.target_x_mm - spec.deck_half_width_mm
            || r.unload_mm <= span
            || !owned.insert(&self.feeder)
            || feed.neutral != 0.
            || feed.max_rate < 80.
        {
            return Err(fail("Invalid reload plan or receiving capacity"));
        }
        for wheel in &spec.wheels {
            if axis(wheel)?.minimum > -spec.speed_mm_s / spec.wheel_radius_mm {
                return Err(fail("Truck wheel cannot reverse"));
            }
        }
        for l in spec.lanes.values() {
            let a = axis(&l.slide)?;
            if a.neutral != 0. || spec.dock_mm != 100. || a.maximum < 101. {
                return Err(fail("Invalid reload slide"));
            }
        }
        let mut batches = vec![contacts
            .iter()
            .map(|(job, c)| (job.clone(), c.payload.clone()))
            .collect()];
        for b in &self.reloads {
            if !(feed.minimum..=feed.maximum).contains(&b.feed_mm)
                || !(30.0..=40.).contains(&b.feed_mm.abs())
                || !b.stock.keys().eq(contacts.keys())
                || !b.fingers.keys().eq(contacts.keys())
            {
                return Err(fail("Incomplete reload manifest"));
            }
            batches.push(
                b.stock
                    .iter()
                    .map(|(j, c)| (j.clone(), c.payload.clone()))
                    .collect(),
            );
        }
        e.factory.as_ref().unwrap().validate_round_trips(
            &spec.truck,
            &spec.destination,
            &batches,
        )?;
        Ok(Box::new(Cycles {
            gates: batches
                .into_iter()
                .map(|payloads| TripGates {
                    payloads,
                    ..Default::default()
                })
                .collect(),
            history: vec![],
            stored: vec![],
            staged: Staging::default(),
            reverse: Reverse::default(),
            reverse_start: 0,
            parking: None,
        }))
    }
}

impl Cycles {
    fn current(&self, d: &Dispatch) -> Value {
        let run = d.delivery.as_ref().unwrap();
        json!({"payloads":self.gates[self.history.len()].payloads,
            "staging":self.staged.receipts,"loads":d.loads,"arrival":run.parking,
            "peak_steer_deg":run.peak_steer,"peak_yaw_deg":run.peak_yaw,
            "minimum_deck_n_in_transit":d.min_support,"unloads":run.unloads,"return":self.parking})
    }

    pub(super) fn snapshot(
        &self,
        d: &Dispatch,
        factory: &Transfer,
        status: &str,
        time: f64,
        receipts: &[Value],
    ) -> Result<Value, Error> {
        let mut gates = self.gates.clone();
        let current = &mut gates[self.history.len()];
        let run = d.delivery.as_ref().unwrap();
        current.loads.clone_from(&d.gates);
        current.arrival = run.arrival;
        current.unloads.clone_from(&run.gates);
        factory.round_trip_snapshot(
            status,
            time,
            receipts,
            &d.spec.truck,
            &d.spec.destination,
            &gates,
        )
    }

    pub(super) fn report(&self, d: &Dispatch, report: &mut Value) {
        let mut trips = self.history.clone();
        trips.push(self.current(d));
        report["trip"] = json!(trips.len());
        report["trip_count"] = json!(self.gates.len());
        report["received"] =
            json!(self.history.len() * d.contacts.len() + d.delivery.as_ref().unwrap().gates.len());
        report["trips"] = json!(trips);
    }
}

impl Dispatch {
    pub(super) fn receiver_offset(&self) -> f64 {
        self.cycles.as_ref().map_or(0., |c| {
            c.history.len() as f64 * self.spec.round_trips.as_ref().unwrap().pitch_mm
        })
    }

    // Released loads must remain on their own beds even as the next truckload
    // arrives. A previous receipt never grants permission to reuse its space.
    pub(super) fn check_storage(&self, f: &Feedback) -> Result<(), Error> {
        for (job, id, geom, x) in &self.cycles.as_ref().unwrap().stored {
            let bay = &self.spec.delivery.as_ref().unwrap().bays[job];
            if force(f, geom, &bay.bed)? < SUPPORT_N
                || (body(f, id, "x_mm")? - x).abs() > 8.
                || (body(f, id, "y_mm")? - bay.slot_y_mm).abs() > 12.
                || force(f, geom, &self.spec.deck)? != 0.
            {
                return Err(fail("Received stock left its assigned space"));
            }
        }
        Ok(())
    }

    pub(super) fn start_return(&mut self, t: u32) {
        let x = self.spec.delivery.as_ref().unwrap().receiver_x_mm + self.receiver_offset();
        let cycles = self.cycles.as_mut().unwrap();
        cycles.stored.extend(
            self.contacts
                .iter()
                .map(|(job, c)| (job.clone(), c.payload.clone(), c.payload_geom.clone(), x)),
        );
        cycles.reverse_start = t;
        self.change(Phase::ReturningEmpty, t);
    }

    pub(super) fn reverse_drive(
        &mut self,
        v: &Vehicle,
        f: &Feedback,
        controls: &mut Map,
        t: u32,
    ) -> Result<bool, Error> {
        let home = (self.delivery.as_ref().unwrap().origin_x, self.origin);
        let cycles = self.cycles.as_mut().unwrap();
        let result =
            cycles
                .reverse
                .step(&self.spec, v, f, controls, t - cycles.reverse_start, home);
        let parking = match result {
            Ok(Some(p)) => p,
            Ok(None) => {
                if self.phase == Phase::ReturningEmpty && cycles.reverse.parking() {
                    self.change(Phase::ReverseDocking, t);
                }
                return Ok(false);
            }
            Err(reason) => {
                for wheel in &self.spec.wheels {
                    controls.insert(wheel.clone(), 0.);
                }
                self.brake_reason = Some("Empty truck failed to return to the dock");
                self.change(Phase::Braking, t);
                if !v.grounded {
                    return Err(reason);
                }
                return Ok(false);
            }
        };
        let index = cycles.history.len();
        cycles.gates[index].returned = Some(t);
        cycles.parking = Some(parking);
        if index + 1 == cycles.gates.len() {
            return Ok(true);
        }
        let summary = self.cycles.as_ref().unwrap().current(self);
        let cycles = self.cycles.as_mut().unwrap();
        let gate = &mut cycles.gates[index];
        let run = self.delivery.as_ref().unwrap();
        gate.loads = std::mem::take(&mut self.gates);
        gate.arrival = run.arrival;
        gate.unloads.clone_from(&run.gates);
        cycles.history.push(summary);
        cycles.parking = None;
        cycles.reverse = Reverse::default();
        cycles.staged = Staging::default();
        let next = &self.spec.round_trips.as_ref().unwrap().reloads[index];
        for (job, c) in &mut self.contacts {
            let item = &next.stock[job];
            c.payload.clone_from(&item.payload);
            c.payload_geom.clone_from(&item.payload_geom);
        }
        self.delivery.as_mut().unwrap().next_trip();
        self.released.clear();
        self.loads.clear();
        self.peak_push.clear();
        self.min_support = None;
        self.peak_wheel = 0.;
        self.change(Phase::ResettingSlides, t);
        Ok(false)
    }
}

impl Dispatch {
    pub(super) fn reload(
        &mut self,
        v: &Vehicle,
        f: &Feedback,
        controls: &mut Map,
        t: u32,
        elapsed: u32,
    ) -> Result<(), Error> {
        if !v.grounded
            || v.speed > 1.
            || (v.y - self.origin).abs() >= 1.
            || (v.x - self.delivery.as_ref().unwrap().origin_x).abs() > 2.
            || v.yaw.to_degrees().abs() > 0.1
        {
            return Err(fail("Truck moved during replenishment"));
        }
        let plan = self.spec.round_trips.as_ref().unwrap();
        let index = self.cycles.as_ref().unwrap().history.len();
        let batch = &plan.reloads[index - 1];
        let feed = f.positions[&plan.feeder];
        let seconds = elapsed as f64 / 1000.;
        match self.phase {
            Phase::ResettingSlides => {
                let mut clear = feed.abs() < 0.5;
                let target = (self.spec.dock_mm - RETURN_MM_S * seconds).max(0.);
                for l in self.spec.lanes.values() {
                    controls.insert(l.slide.clone(), target);
                    clear &= f.positions[&l.slide].abs() <= 0.5;
                }
                if self.ready.ready(t, clear) {
                    self.change(Phase::Feeding, t);
                } else if elapsed > 1600 {
                    return Err(fail("Loading slides did not clear"));
                }
            }
            Phase::Feeding | Phase::Withdrawing => {
                let feeding = self.phase == Phase::Feeding;
                let distance = batch.feed_mm.abs();
                let goal = if feeding {
                    (40. * seconds).min(distance)
                } else {
                    (distance - 80. * seconds).max(0.)
                };
                controls.insert(plan.feeder.clone(), goal * batch.feed_mm.signum());
                let mut seated = if feeding {
                    (feed - batch.feed_mm).abs() <= 0.5
                } else {
                    feed.abs() <= 0.5
                };
                for (job, slot) in &self.spec.lanes {
                    let c = self.cargo(f, job)?;
                    let push = force(f, &self.contacts[job].payload_geom, &batch.fingers[job])?;
                    let peak = self
                        .cycles
                        .as_mut()
                        .unwrap()
                        .staged
                        .feed_peak
                        .entry(job.clone())
                        .or_default();
                    *peak = peak.max(push);
                    seated &= *peak > 0.
                        && (feeding || push == 0.)
                        && c.still()
                        && c.dock_n >= SUPPORT_N
                        && c.deck_n == 0.
                        && c.pusher_n == 0.
                        && c.slide_mm.abs() <= 0.5
                        && (c.y_mm - self.origin - slot.slot_y_mm).abs() <= 2.
                        && (c.x_mm - 65.).abs() <= 2.;
                }
                if self.ready.ready(t, seated) {
                    self.change(
                        if feeding {
                            Phase::Withdrawing
                        } else {
                            Phase::Staging
                        },
                        t,
                    );
                } else if elapsed >= 2200 {
                    return Err(fail("Reload feeder incomplete"));
                }
            }
            Phase::Staging => {
                // Overtravel one millimeter, then withdraw for a measured release.
                let end = self.spec.dock_mm;
                let stage = ((end + 1.) / 85. - seconds).max(0.);
                let target = if stage > 0. {
                    85. * seconds
                } else {
                    (end + 1. - 10. * (seconds - (end + 1.) / 85.)).max(end)
                };
                for (job, slot) in &self.spec.lanes {
                    controls.insert(slot.slide.clone(), target);
                    let c = self.cargo(f, job)?;
                    let cycles = self.cycles.as_mut().unwrap();
                    let staged = &mut cycles.staged;
                    let peak = staged.push_peak.entry(job.clone()).or_default();
                    *peak = peak.max(c.pusher_n);
                    let valid = *peak > 0.
                        && feed.abs() <= 0.5
                        && (c.slide_mm - end).abs() <= 0.5
                        && (120.0..=126.).contains(&c.x_mm)
                        && (c.y_mm - self.origin - slot.slot_y_mm).abs() <= 3.
                        && (13.0..=17.).contains(&c.z_mm)
                        && c.still()
                        && c.dock_n >= SUPPORT_N
                        && c.pusher_n == 0.
                        && c.deck_n == 0.
                        && c.barrier_n == 0.
                        && force(f, &self.contacts[job].payload_geom, &batch.fingers[job])? == 0.;
                    let dock = &mut cycles.gates[index].dock;
                    if dock.contains_key(job) {
                        if !valid {
                            return Err(fail("Reload stock moved before loading"));
                        }
                    } else if staged.dwell.entry(job.clone()).or_default().ready(t, valid) {
                        let mut evidence = json!(c);
                        evidence["tick"] = json!(t);
                        evidence["dwell_ms"] = json!(DWELL_MS);
                        evidence["peak_pusher_n"] = json!(*peak);
                        evidence["peak_feed_n"] = json!(staged.feed_peak[job]);
                        evidence["feed_mm"] = json!(feed);
                        staged.receipts.insert(job.clone(), evidence);
                        dock.insert(job.clone(), t);
                    }
                }
                if self.cycles.as_ref().unwrap().gates[index].dock.len() == self.contacts.len() {
                    self.begin(f)?;
                } else if elapsed >= 2600 {
                    return Err(fail("Reload staging incomplete"));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
