//! A local handoff leaves the vehicle and all stock in the world. The
//! controller only sets wheel, steering and ram commands. Docking and release
//! depend on the measured chassis pose and the individual free bodies.
use super::{
    body, fail, force, Contacts, Dispatch, Dwell, Error, Execution, Feedback, Map, Phase, Spec,
    Transfer, Vehicle, DWELL_MS, RETURN_MM_S, SUPPORT_N,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    f64::consts::TAU,
};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bay {
    slide: String,
    pusher: String,
    face: String,
    pub(super) bed: String,
    pub(super) slot_y_mm: f64,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Route {
    pub(super) target_x_mm: f64,
    pub(super) target_y_mm: f64,
    pub(super) receiver_x_mm: f64,
    pub(super) rear_axle_mm: f64,
    pub(super) wheelbase_mm: f64,
    pub(super) straight_mm: f64,
    pub(super) turn_mm: f64,
    pub(super) unload_mm: f64,
    pub(super) steering: BTreeMap<String, String>,
    pub(super) bays: BTreeMap<String, Bay>,
}

#[derive(Clone, Default)]
pub(super) struct Run {
    pub(super) origin_x: f64,
    pub(super) peak_steer: f64,
    pub(super) peak_yaw: f64,
    peak_error: f64,
    pub(super) arrival: Option<u32>,
    pub(super) parking: Value,
    released: BTreeMap<String, Dwell>,
    peak_push: Map,
    pub(super) gates: BTreeMap<String, u32>,
    pub(super) unloads: BTreeMap<String, Value>,
}

pub(super) fn yaw(f: &Feedback, id: &str) -> Result<f64, Error> {
    let (sin, cos) = (body(f, id, "rotation_3")?, body(f, id, "rotation_0")?);
    if (sin.hypot(cos) - 1.).abs() > 1e-6 {
        return Err(fail("Invalid vehicle orientation"));
    }
    Ok(sin.atan2(cos))
}

impl Route {
    pub(super) fn bind<'a>(
        &'a self,
        s: &Spec,
        e: &Execution,
        owned: &mut BTreeSet<&'a String>,
    ) -> Result<Box<Run>, Error> {
        let axis = |id: &str| {
            e.axes
                .iter()
                .find(|a| a.axis_id == id)
                .ok_or_else(|| fail("Missing delivery axis"))
        };
        if self.steering.len() != 2
            || self.bays.len() != s.lanes.len()
            || self.wheelbase_mm <= 0.
            || self.rear_axle_mm >= 0.
            || self.straight_mm < 2. * s.rear_mm
            || self.turn_mm <= self.wheelbase_mm
            || self.straight_mm + self.turn_mm + 2. * s.rear_mm > s.travel_mm
            || self.target_x_mm - self.receiver_x_mm <= s.deck_half_width_mm + 15.
            || !(0.0..=300.).contains(&self.unload_mm)
            || self.unload_mm == 0.
        {
            return Err(fail("Invalid delivery geometry or manifest"));
        }
        for (wheel, id) in &self.steering {
            let a = axis(id)?;
            if !s.wheels.contains(wheel)
                || !owned.insert(id)
                || a.neutral != 0.
                || a.minimum > -35.
                || a.maximum < 35.
                || a.max_rate < 100.
            {
                return Err(fail("Invalid steering axis"));
            }
        }
        for (job, l) in &s.lanes {
            let b = self
                .bays
                .get(job)
                .ok_or_else(|| fail("Missing receiving bay"))?;
            let a = axis(&b.slide)?;
            if !owned.insert(&b.slide)
                || a.neutral != 0.
                || a.maximum < self.unload_mm
                || a.max_rate < RETURN_MM_S
                || (b.slot_y_mm - self.target_y_mm - l.slot_y_mm).abs() > 1e-6
            {
                return Err(fail("Invalid unloading axis or bay"));
            }
        }
        let origin_x = body(&e.feedback, &s.truck, "x_mm")?;
        Ok(Box::new(Run {
            origin_x,
            ..Run::default()
        }))
    }

    pub(super) fn stowed(&self, job: &str, c: &Contacts, f: &Feedback) -> Result<bool, Error> {
        let b = &self.bays[job];
        Ok(f.positions[&b.slide].abs() <= 0.5
            && force(f, &c.payload_geom, &b.face)? == 0.
            && force(f, &c.payload_geom, &b.bed)? == 0.)
    }

    // A smooth lane change parameterized by the *measured* rear-axle Y.
    // Derivatives give the path heading and curvature. The wheel servos
    // receive angles only. Tire contact determines motion and yaw.
    pub(super) fn track(
        &self,
        origin_x: f64,
        v: &Vehicle,
        distance: f64,
        reverse: bool,
    ) -> (f64, f64) {
        let (sin, cos) = v.yaw.sin_cos();
        let rear_x = v.x - self.rear_axle_mm * sin;
        let progress = distance + self.rear_axle_mm * (cos - 1.);
        let u = ((progress - self.straight_mm) / self.turn_mm).clamp(0., 1.);
        let (s, c) = (TAU * u).sin_cos();
        let width = self.target_x_mm - origin_x;
        let error = origin_x + width * (u - s / TAU) - rear_x;
        let slope = width * (1. - c) / self.turn_mm;
        let curvature = width * TAU * s / (self.turn_mm.powi(2) * (1. + slope * slope).powf(1.5));
        // Motion reversal changes the sign of heading feedback.
        let heading = (slope.atan() + v.yaw) * if reverse { -1. } else { 1. };
        // Cross-track and heading gains expressed in inverse millimeters.
        let steer = -(self.wheelbase_mm * (curvature + 0.000006 * error + 0.004 * heading)).atan();
        (steer.clamp(-0.6, 0.6).to_degrees(), error)
    }

    fn at_bay(&self, v: &Vehicle) -> bool {
        v.grounded
            && (v.x - self.target_x_mm).abs() <= 4.
            && (v.y - self.target_y_mm).abs() <= 10.
            && v.yaw.to_degrees().abs() <= 0.25
    }
}

impl Run {
    pub(super) fn next_trip(&mut self) {
        *self = Self {
            origin_x: self.origin_x,
            ..Self::default()
        };
    }
    pub(super) fn steer(
        &mut self,
        r: &Route,
        v: &Vehicle,
        distance: f64,
        f: &Feedback,
        controls: &mut Map,
    ) -> bool {
        let (angle, error) = r.track(self.origin_x, v, distance, false);
        self.peak_error = self.peak_error.max(error.abs());
        self.peak_yaw = self.peak_yaw.max(v.yaw.to_degrees().abs());
        // Both steering joints must actually deflect. Limit the change to
        // 100 degrees/s on the 2 ms clock, even under tracking error.
        let mut measured = f64::INFINITY;
        for id in r.steering.values() {
            let command = controls.get_mut(id).unwrap();
            *command += (angle - *command).clamp(-0.2, 0.2);
            measured = measured.min(f.positions[id].abs());
        }
        self.peak_steer = self.peak_steer.max(measured);
        error.abs() <= 45. && (distance < r.straight_mm + r.turn_mm * 0.25 || self.peak_steer >= 8.)
    }

    pub(super) fn aligned(&self, r: &Route, v: &Vehicle, f: &Feedback) -> bool {
        r.at_bay(v)
            && self.peak_steer >= 8.
            && self.peak_yaw >= 5.
            && r.steering.values().all(|id| f.positions[id].abs() <= 1.)
    }

    pub(super) fn park(
        &mut self,
        r: &Route,
        v: &Vehicle,
        f: &Feedback,
        t: u32,
        controls: &mut Map,
    ) {
        let mut angle = 0.0_f64;
        for id in r.steering.values() {
            angle = angle.max(f.positions[id].abs());
            controls.insert(id.clone(), 0.);
        }
        self.arrival = Some(t);
        self.parking = json!({"tick":t,"x_mm":v.x,"y_mm":v.y,"yaw_deg":v.yaw.to_degrees(),
            "speed_mm_s":v.speed,"steer_deg":angle,"dwell_ms":DWELL_MS});
    }

    pub(super) fn snapshot(
        &self,
        d: &Dispatch,
        binding: &Transfer,
        status: &str,
        time: f64,
        receipts: &[Value],
    ) -> Result<Value, Error> {
        binding.delivery_snapshot(
            status,
            time,
            receipts,
            &d.spec.truck,
            &d.spec.destination,
            &d.gates,
            self.arrival,
            &self.gates,
        )
    }

    pub(super) fn report(&self, report: &mut Value, d: &Dispatch, f: &Feedback) {
        report["arrival_tick"] = json!(self.arrival);
        report["arrival"] = self.parking.clone();
        report["unloads"] = json!(self.unloads);
        report["peak_steer_deg"] = json!(self.peak_steer);
        report["peak_yaw_deg"] = json!(self.peak_yaw);
        report["max_track_error_mm"] = json!(self.peak_error);
        if let Ok(v) = d.vehicle(f) {
            report["lateral_mm"] = json!(v.x - self.origin_x);
            report["rear_y_mm"] = json!(v.rear(&d.spec));
            report["yaw_deg"] = json!(v.yaw.to_degrees());
        }
    }
}

impl Dispatch {
    pub(super) fn unload(
        &mut self,
        v: &Vehicle,
        f: &Feedback,
        controls: &mut Map,
        t: u32,
        elapsed: u32,
    ) -> Result<bool, Error> {
        let route = self.spec.delivery.as_ref().unwrap();
        if !route.at_bay(v) || v.speed > 5. {
            return Err(fail("Truck moved away from the receiving bay"));
        }
        let pushing = self.phase == Phase::Unloading;
        let offset = self.receiver_offset();
        let stroke = route.unload_mm - offset;
        let command = if pushing {
            (85. * elapsed as f64 / 1000.).min(stroke)
        } else {
            (stroke - RETURN_MM_S * elapsed as f64 / 1000.).max(0.)
        };
        let mut crossed = true;
        for (job, bay) in &route.bays {
            let c = self.cargo(f, job)?;
            let item = &self.contacts[job].payload_geom;
            let support = force(f, item, &bay.bed)?;
            let push = force(f, item, &bay.face)?;
            let slide = f.positions[&bay.slide];
            controls.insert(bay.slide.clone(), command);
            let run = self.delivery.as_mut().unwrap();
            if pushing {
                let peak = run.peak_push.entry(job.clone()).or_default();
                *peak = peak.max(push);
                crossed &= slide > stroke - 0.5 && support > 0. && c.deck_n == 0.;
                continue;
            }
            let home = body(f, &bay.pusher, "x_mm")?;
            let released = run.peak_push[job] > 0.
                && slide.abs() <= 0.5
                && home > v.x + 65.
                && (c.x_mm - (route.receiver_x_mm + offset)).abs() <= 8.
                && (c.y_mm - bay.slot_y_mm).abs() <= 12.
                && (12.0..=17.).contains(&c.z_mm)
                && c.still()
                && v.speed <= 1.
                && push == 0.
                && support >= SUPPORT_N
                && c.deck_n == 0.
                && c.dock_n == 0.
                && c.pusher_n == 0.
                && c.barrier_n == 0.;
            if run.gates.contains_key(job) {
                if !released {
                    return Err(fail("Delivered carton moved after release"));
                }
            } else if run
                .released
                .entry(job.clone())
                .or_default()
                .ready(t, released)
            {
                run.unloads.insert(
                    job.clone(),
                    json!({"tick":t,"dwell_ms":DWELL_MS,
                    "x_mm":c.x_mm,"y_mm":c.y_mm,"z_mm":c.z_mm,"speed_m_s":c.speed_m_s,
                    "spin_rad_s":c.spin_rad_s,"pusher_n":push,"peak_pusher_n":run.peak_push[job],
                    "receiver_n":support,"deck_n":c.deck_n,"slide_mm":slide,"pusher_x_mm":home}),
                );
                run.gates.insert(job.clone(), t);
            }
        }
        if pushing {
            // A blocked stroke retracts too, allowing verified neighbors to
            // finish while the missed carton remains reserved in the truck.
            if self.ready.ready(t, crossed) || elapsed >= 4000 {
                self.change(Phase::Returning, t);
            }
        } else if self.delivery.as_ref().unwrap().gates.len() == route.bays.len() {
            return Ok(true);
        } else if elapsed >= 2700 {
            return Err(fail("Unloading incomplete"));
        }
        Ok(false)
    }
}
