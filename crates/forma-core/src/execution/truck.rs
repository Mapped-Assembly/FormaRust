//! Continue a parallel dock transfer in the same physics instance. A carton
//! remains a free body throughout. Pack and departure times are observations,
//! never deadlines or commands supplied by the machine package.
use super::{fail, transfer_contacts::Contacts, Error, Execution, Feedback, Map};
use crate::{
    factory::{measured_tick, Transfer},
    observation::contact_key,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

mod delivery;
mod reverse;
mod rounds;

const DWELL_MS: u32 = 180;
const SUPPORT_N: f64 = 0.70;
const RETURN_MM_S: f64 = 160.0;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    slide: String,
    pusher: String,
    barrier_geom: String,
    slot_y_mm: f64,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    truck: String,
    destination: String,
    deck: String,
    road: String,
    tires: Vec<String>,
    wheels: Vec<String>,
    wheel_radius_mm: f64,
    rear_mm: f64,
    deck_half_width_mm: f64,
    exit_y_mm: f64,
    travel_mm: f64,
    dock_mm: f64,
    stroke_mm: f64,
    speed_mm_s: f64,
    acceleration_mm_s2: f64,
    lanes: BTreeMap<String, Slot>,
    delivery: Option<delivery::Route>,
    round_trips: Option<rounds::Plan>,
}

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Dock,
    Loading,
    Retracting,
    Driving,
    Braking,
    Dispatched,
    Unloading,
    Returning,
    ReturningEmpty,
    ReverseDocking,
    ResettingSlides,
    Feeding,
    Withdrawing,
    Staging,
    Delivered,
    Held,
}

#[derive(Clone, Default)]
struct Dwell(Option<u32>);
impl Dwell {
    fn ready(&mut self, tick: u32, valid: bool) -> bool {
        if !valid {
            self.0 = None;
            return false;
        }
        tick - *self.0.get_or_insert(tick) >= DWELL_MS
    }
}

#[derive(Clone)]
pub(super) struct Dispatch {
    spec: Spec,
    cycles: Option<Box<rounds::Cycles>>,
    delivery: Option<Box<delivery::Run>>,
    contacts: BTreeMap<String, Contacts>,
    origin: f64,
    phase: Phase,
    began: u32,
    ready: Dwell,
    released: BTreeMap<String, Dwell>,
    peak_push: Map,
    loads: BTreeMap<String, Value>,
    gates: BTreeMap<String, u32>,
    departed: Option<u32>,
    events: Vec<Value>,
    peak_speed: f64,
    peak_wheel: f64,
    max_drift: f64,
    min_support: Option<f64>,
    brake_reason: Option<&'static str>,
}

fn body(f: &Feedback, id: &str, field: &str) -> Result<f64, Error> {
    f.observations
        .get(&format!("body:{id}:{field}"))
        .copied()
        .ok_or_else(|| fail("Missing truck or cargo observation"))
}

// A sparse pair map may omit zeroes. Unknown geometry or incomplete
// collection is never evidence that the pusher has released a carton.
fn force(f: &Feedback, a: &str, b: &str) -> Result<f64, Error> {
    if f.observations.get("contact_pairs_complete") != Some(&1.)
        || [a, b].iter().any(|g| {
            !f.observations
                .get(&format!("geom:{g}:normal_force_n"))
                .is_some_and(|n| *n >= 0.)
        })
    {
        return Err(fail("Incomplete truck contact collection"));
    }
    let n = f
        .observations
        .get(&contact_key(a, b))
        .copied()
        .unwrap_or_default();
    if n < 0. {
        return Err(fail("Negative truck contact force"));
    }
    Ok(n)
}

struct Vehicle {
    x: f64,
    y: f64,
    z: f64,
    speed: f64,
    grounded: bool,
    yaw: f64,
}

impl Vehicle {
    // Coordinates in the moving frame of the deck, in millimeters.
    fn relative(&self, c: &Cargo) -> (f64, f64) {
        let (sin, cos) = self.yaw.sin_cos();
        let (x, y) = (c.x_mm - self.x, c.y_mm - self.y);
        (x * cos + y * sin, y * cos - x * sin)
    }

    fn rear(&self, s: &Spec) -> f64 {
        self.y - s.rear_mm * self.yaw.cos() - s.deck_half_width_mm * self.yaw.sin().abs()
    }
}

#[derive(Serialize)]
struct Cargo {
    x_mm: f64,
    y_mm: f64,
    z_mm: f64,
    speed_m_s: f64,
    spin_rad_s: f64,
    dock_n: f64,
    deck_n: f64,
    pusher_n: f64,
    barrier_n: f64,
    slide_mm: f64,
    pusher_x_mm: f64,
}
impl Cargo {
    fn still(&self) -> bool {
        (0.0..=0.005).contains(&self.speed_m_s) && (0.0..=0.1).contains(&self.spin_rad_s)
    }
    fn retained(&self, v: &Vehicle, spec: &Spec, slot: &Slot) -> bool {
        let (across, along) = v.relative(self);
        across.abs() <= 8.
            && (along - slot.slot_y_mm).abs() <= 6.
            && (13.0..=17.).contains(&(self.z_mm - v.z))
            && (self.slide_mm - spec.dock_mm).abs() <= 0.5
            && self.pusher_x_mm + 8. < v.x - spec.deck_half_width_mm
            && self.pusher_n == 0.
            && self.dock_n == 0.
            && self.barrier_n == 0.
            && self.deck_n >= SUPPORT_N
    }
}

impl Dispatch {
    pub(super) fn bind(config: &Value, run: &Execution) -> Result<Self, Error> {
        let spec: Spec = serde_json::from_value(config["truck_dispatch"].clone())
            .map_err(|e| fail(&format!("Invalid truck dispatch: {e}")))?;
        let contacts: BTreeMap<String, Contacts> =
            serde_json::from_value(config["transfer_contacts"].clone())
                .map_err(|_| fail("Truck requires contact-gated dock transfers"))?;
        let factory = run
            .factory
            .as_ref()
            .ok_or_else(|| fail("Truck requires a factory"))?;
        match (&spec.round_trips, &spec.delivery) {
            (Some(_), None) => return Err(fail("Round trips require local receiving")),
            (Some(_), Some(_)) => {} // Verify the full supply below.
            (None, Some(_)) => factory.validate_delivery(&spec.truck, &spec.destination)?,
            (None, None) => factory.validate_dispatch(&spec.truck, &spec.destination)?,
        }
        let ids = factory.ids();
        let axis = |id: &str| {
            run.axes
                .iter()
                .find(|a| a.axis_id == id)
                .ok_or_else(|| fail("Unknown truck axis"))
        };
        let mut owned = BTreeSet::new();
        let mut slots = Vec::<f64>::new();
        if run.timestep != 0.002
            || spec.lanes.len() != ids.len()
            || contacts.len() != ids.len()
            || spec.wheels.len() < 2
            || spec.wheels.len() != spec.tires.len()
            || spec.tires.iter().collect::<BTreeSet<_>>().len() != spec.tires.len()
            || spec.road == spec.deck
            || spec.dock_mm >= spec.stroke_mm
            || [
                spec.wheel_radius_mm,
                spec.rear_mm,
                spec.deck_half_width_mm,
                spec.travel_mm,
                spec.speed_mm_s,
                spec.acceleration_mm_s2,
            ]
            .iter()
            .any(|v| *v <= 0.)
        {
            return Err(fail("Invalid truck geometry, clock or manifest"));
        }
        for wheel in &spec.wheels {
            let a = axis(wheel)?;
            if !owned.insert(wheel)
                || a.neutral != 0.
                || a.maximum < spec.speed_mm_s / spec.wheel_radius_mm
                || a.max_rate < spec.acceleration_mm_s2 / spec.wheel_radius_mm
                || config["bindings"][wheel]["control"] != "velocity"
            {
                return Err(fail("Invalid truck wheel drive"));
            }
        }
        for (job, (action, targets)) in ids.iter().zip(&run.actions) {
            let l = spec
                .lanes
                .get(job)
                .ok_or_else(|| fail("Missing truck lane"))?;
            let c = &contacts[job]; // transfer_contacts::validate checked job identity
            let a = axis(&l.slide)?;
            if action.action_id != *job
                || targets.len() != 1
                || targets.get(&l.slide) != Some(&spec.dock_mm)
                || !owned.insert(&l.slide)
                || a.maximum < spec.stroke_mm
                || a.max_rate < RETURN_MM_S
                || l.slot_y_mm.abs() + 15. > spec.rear_mm
                || slots.iter().any(|y| (y - l.slot_y_mm).abs() < 30.)
                || c.minimum_support_n < SUPPORT_N
                || c.minimum_dwell_s < DWELL_MS as f64 / 1000.
            {
                return Err(fail("Invalid truck action, contact gate or cargo slot"));
            }
            slots.push(l.slot_y_mm);
        }
        let delivery = spec
            .delivery
            .as_ref()
            .map(|route| route.bind(&spec, run, &mut owned))
            .transpose()?;
        let cycles = spec
            .round_trips
            .as_ref()
            .map(|plan| plan.bind(&spec, &contacts, run, &mut owned))
            .transpose()?;
        if run.clearances.iter().any(|(_, c)| owned.contains(&c.axis)) {
            return Err(fail("Clearance must not control a truck axis"));
        }
        let origin = body(&run.feedback, &spec.truck, "y_mm")?;
        Ok(Self {
            spec,
            cycles,
            delivery,
            contacts,
            origin,
            phase: Phase::Dock,
            began: 0,
            ready: Dwell::default(),
            released: BTreeMap::new(),
            peak_push: Map::new(),
            loads: BTreeMap::new(),
            gates: BTreeMap::new(),
            departed: None,
            events: vec![json!({"phase":Phase::Dock,"tick":0})],
            peak_speed: 0.,
            peak_wheel: 0.,
            max_drift: 0.,
            min_support: None,
            brake_reason: None,
        })
    }

    fn vehicle(&self, f: &Feedback) -> Result<Vehicle, Error> {
        let s = &self.spec;
        let mut road = 0.;
        for tire in &s.tires {
            road += force(f, tire, &s.road)?;
        }
        Ok(Vehicle {
            x: body(f, &s.truck, "x_mm")?,
            y: body(f, &s.truck, "y_mm")?,
            z: body(f, &s.truck, "z_mm")?,
            speed: 1000. * body(f, &s.truck, "linear_speed_m_s")?,
            grounded: road > 1.,
            yaw: if self.delivery.is_some() {
                delivery::yaw(f, &s.truck)?
            } else {
                0.
            },
        })
    }

    fn cargo(&self, f: &Feedback, job: &str) -> Result<Cargo, Error> {
        let c = &self.contacts[job];
        let slot = &self.spec.lanes[job];
        let position = |key| body(f, &c.payload, key);
        let contact = |other: &str| force(f, &c.payload_geom, other);
        Ok(Cargo {
            x_mm: position("x_mm")?,
            y_mm: position("y_mm")?,
            z_mm: position("z_mm")?,
            speed_m_s: position("linear_speed_m_s")?,
            spin_rad_s: position("angular_speed_rad_s")?,
            dock_n: contact(&c.support_geom)?,
            deck_n: contact(&self.spec.deck)?,
            pusher_n: contact(&c.driver_geom)?,
            barrier_n: contact(&slot.barrier_geom)?,
            slide_mm: f.positions[&slot.slide],
            pusher_x_mm: body(f, &slot.pusher, "x_mm")?,
        })
    }

    fn change(&mut self, phase: Phase, tick: u32) {
        self.phase = phase;
        self.began = tick;
        self.ready = Dwell::default();
        self.events.push(json!({"phase":phase,"tick":tick}));
    }

    pub(super) fn active(&self) -> bool {
        self.phase != Phase::Dock
    }

    pub(super) fn begin(&mut self, f: &Feedback) -> Result<(), Error> {
        let v = self.vehicle(f)?;
        let s = &self.spec;
        if let Some(route) = &s.delivery {
            if (route.target_y_mm - self.origin - s.travel_mm).abs() > 0.5
                || (route.target_x_mm - v.x).abs() < s.deck_half_width_mm
            {
                return Err(fail("Receiving pose does not match the route"));
            }
        }
        if (v.y - self.origin).abs() >= 1.
            || v.speed >= 1.
            || !v.grounded
            || v.y + s.rear_mm >= s.exit_y_mm
            || v.y + s.travel_mm - s.rear_mm <= s.exit_y_mm
        {
            return Err(fail("Truck is not parked at a reachable exit"));
        }
        for (job, l) in &s.lanes {
            let c = self.cargo(f, job)?;
            if !c.still()
                || (c.slide_mm - s.dock_mm).abs() > 0.5
                || (c.y_mm - v.y - l.slot_y_mm).abs() > 3.
                || c.x_mm >= v.x - s.deck_half_width_mm
                || c.dock_n < SUPPORT_N
                || c.pusher_n != 0.
                || c.deck_n != 0.
            {
                return Err(fail("Dock transfer moved before loading"));
            }
        }
        self.change(Phase::Loading, measured_tick(f.time_s, 0));
        Ok(())
    }

    pub(super) fn step(&mut self, f: &Feedback, controls: &mut Map) -> Result<bool, Error> {
        let t = measured_tick(f.time_s, 0);
        let elapsed = t - self.began;
        let v = self.vehicle(f)?;
        let s = &self.spec;
        let distance = v.y - self.origin;
        if self.cycles.is_some() {
            self.check_storage(f)?;
            match self.phase {
                Phase::ReturningEmpty | Phase::ReverseDocking => {
                    return self.reverse_drive(&v, f, controls, t);
                }
                Phase::ResettingSlides | Phase::Feeding | Phase::Withdrawing | Phase::Staging => {
                    self.reload(&v, f, controls, t, elapsed)?;
                    return Ok(false);
                }
                _ => {}
            }
        }
        if matches!(self.phase, Phase::Unloading | Phase::Returning) {
            let done = self.unload(&v, f, controls, t, elapsed)?;
            if done && self.cycles.is_some() {
                self.start_return(t);
                return Ok(false);
            }
            return Ok(done);
        }
        if matches!(self.phase, Phase::Loading | Phase::Retracting) {
            if distance.abs() >= 1. || !v.grounded {
                return Err(fail("Truck moved while loading"));
            }
            let pushing = self.phase == Phase::Loading;
            let target = if pushing {
                (s.dock_mm + 85. * elapsed as f64 / 1000.).min(s.stroke_mm)
            } else {
                (s.stroke_mm - RETURN_MM_S * elapsed as f64 / 1000.).max(s.dock_mm)
            };
            let mut crossed = true;
            for (job, l) in &s.lanes {
                let c = self.cargo(f, job)?;
                controls.insert(l.slide.clone(), target);
                if pushing {
                    let peak = self.peak_push.entry(job.clone()).or_default();
                    *peak = peak.max(c.pusher_n);
                    crossed &= c.slide_mm > s.stroke_mm - 0.5
                        && c.x_mm >= v.x - 8.
                        && c.deck_n > 0.
                        && c.dock_n == 0.;
                    continue;
                }
                let released =
                    c.retained(&v, s, l) && c.still() && v.speed < 1. && self.peak_push[job] > 0.;
                if self.gates.contains_key(job) {
                    if !released {
                        return Err(fail("Packed cargo moved before launch"));
                    }
                } else if self
                    .released
                    .entry(job.clone())
                    .or_default()
                    .ready(t, released)
                {
                    let mut evidence = json!(c);
                    evidence["tick"] = json!(t);
                    evidence["dwell_ms"] = json!(DWELL_MS);
                    evidence["peak_pusher_n"] = json!(self.peak_push[job]);
                    self.loads.insert(job.clone(), evidence);
                    self.gates.insert(job.clone(), t);
                }
            }
            if pushing {
                // A timeout retracts the pushers. Only the subsequent physical
                // release dwell can account for a successful partial load.
                if self.ready.ready(t, crossed) || elapsed >= 3200 {
                    self.change(Phase::Retracting, t);
                }
            } else if self.gates.len() == s.lanes.len() {
                self.change(Phase::Driving, t);
            } else if elapsed >= 2000 {
                return Err(fail("Loading incomplete"));
            }
            return Ok(false);
        }
        if self.phase == Phase::Braking {
            if self.ready.ready(t, v.speed < 5.) || elapsed >= 1600 {
                return Err(fail(self.brake_reason.unwrap_or("Truck stopped")));
            }
            return Ok(false);
        }
        self.peak_speed = self.peak_speed.max(v.speed);
        for wheel in &s.wheels {
            self.peak_wheel = self.peak_wheel.max(f.positions[wheel].abs());
        }
        let mut retained = true;
        let mut still = true;
        for (job, l) in &s.lanes {
            let c = self.cargo(f, job)?;
            self.min_support = Some(self.min_support.map_or(c.deck_n, |n| n.min(c.deck_n)));
            self.max_drift = self.max_drift.max((v.relative(&c).1 - l.slot_y_mm).abs());
            if let Some(route) = &s.delivery {
                retained &= route.stowed(job, &self.contacts[job], f)?;
            }
            retained &= c.retained(&v, s, l);
            still &= c.still();
        }
        let mut aligned = true;
        let mut timeout = 6500;
        let mut tracking = true;
        if let (Some(route), Some(run)) = (&s.delivery, &mut self.delivery) {
            timeout = 15000;
            tracking = run.steer(route, &v, distance, f, controls);
            aligned = run.aligned(route, &v, f);
        }
        let fault = if !retained {
            Some("Cargo retention lost")
        } else if !v.grounded {
            Some("Truck lost road contact")
        } else if !tracking {
            Some("Steering missed the receiving route")
        } else if (elapsed > 1400 && distance < 60.) || elapsed > timeout {
            Some("Truck failed to clear the exit")
        } else {
            None
        };
        let speed = if fault.is_some() {
            0.
        } else {
            (s.acceleration_mm_s2 * elapsed as f64 / 1000.)
                .min(s.speed_mm_s)
                .min((2. * 780. * (s.travel_mm - distance).max(0.)).sqrt())
        };
        for wheel in &s.wheels {
            controls.insert(wheel.clone(), speed / s.wheel_radius_mm);
        }
        if let Some(reason) = fault {
            self.brake_reason = Some(reason);
            self.change(Phase::Braking, t);
            return Ok(false);
        }
        let arrived = self.ready.ready(
            t,
            aligned
                && v.rear(s) > s.exit_y_mm
                && distance >= s.travel_mm - 50.
                && v.speed < 5.
                && speed < 5.
                && self.peak_wheel > 0.1
                && still,
        );
        if arrived {
            if let (Some(route), Some(run)) = (&s.delivery, &mut self.delivery) {
                run.park(route, &v, f, t, controls);
                self.change(Phase::Unloading, t);
                return Ok(false);
            }
        }
        Ok(arrived)
    }

    pub(super) fn commit(
        &mut self,
        factory: &Transfer,
        time: f64,
        receipts: &[Value],
    ) -> Result<(), Error> {
        let t = measured_tick(time, 1);
        if self.delivery.is_some() {
            self.snapshot(factory, "completed", time, receipts)?;
            self.change(Phase::Delivered, t);
            return Ok(());
        }
        factory.dispatch_snapshot(
            "completed",
            time,
            receipts,
            &self.spec.truck,
            &self.spec.destination,
            &self.gates,
            Some(t),
        )?;
        self.departed = Some(t);
        self.change(Phase::Dispatched, t);
        Ok(())
    }

    pub(super) fn snapshot(
        &self,
        factory: &Transfer,
        status: &str,
        time: f64,
        receipts: &[Value],
    ) -> Result<Value, Error> {
        if let Some(cycles) = &self.cycles {
            return cycles.snapshot(self, factory, status, time, receipts);
        }
        if let Some(run) = &self.delivery {
            return run.snapshot(self, factory, status, time, receipts);
        }
        factory.dispatch_snapshot(
            status,
            time,
            receipts,
            &self.spec.truck,
            &self.spec.destination,
            &self.gates,
            self.departed,
        )
    }

    pub(super) fn report(&self, status: &str, f: &Feedback) -> Value {
        let mut events = self.events.clone();
        let phase = if matches!(status, "faulted" | "cancelled") {
            events.push(json!({"phase": Phase::Held, "tick":measured_tick(f.time_s, 0)}));
            Phase::Held
        } else {
            self.phase
        };
        let y = body(f, &self.spec.truck, "y_mm").ok();
        let mut report = json!({"phase":phase,"truck":self.spec.truck,"loads":self.loads,"dispatch_tick":self.departed,
            "peak_speed_mm_s":self.peak_speed,"peak_wheel_rad_s":self.peak_wheel,"max_drift_mm":self.max_drift,
            "minimum_deck_n_in_transit":self.min_support,"travel_mm":y.map(|y|y-self.origin),
            "rear_y_mm":y.map(|y|y-self.spec.rear_mm),"events":events});
        if let Some(run) = &self.delivery {
            run.report(&mut report, self, f);
        }
        if let Some(cycles) = &self.cycles {
            cycles.report(self, &mut report);
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_bad_sample_restarts_the_release_dwell() {
        let mut dwell = Dwell::default();
        for t in (0..180).step_by(2) {
            assert!(!dwell.ready(t, true));
        }
        assert!(!dwell.ready(180, false));
        for t in (182..362).step_by(2) {
            assert!(!dwell.ready(t, true));
        }
        assert!(dwell.ready(362, true));
    }

    #[test]
    fn missing_evidence_cannot_prove_release_or_support() {
        let mut f = Feedback {
            time_s: 1.,
            fault: None,
            positions: Map::new(),
            joints: vec![],
            observations: [
                ("geom:load:normal_force_n".into(), 0.8),
                ("geom:face:normal_force_n".into(), 0.),
                ("contact_pairs_complete".into(), 1.),
            ]
            .into(),
        };
        assert_eq!(force(&f, "face", "load").unwrap(), 0.);
        assert!(force(&f, "unknown", "load").is_err());
        f.observations.insert(contact_key("load", "face"), -1.);
        assert!(force(&f, "load", "face").is_err());
        f.observations.insert(contact_key("load", "face"), 0.8);
        f.observations.remove("contact_pairs_complete");
        assert!(force(&f, "face", "load").is_err());
    }
}
