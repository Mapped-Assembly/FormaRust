//! Measured assembly and proof load of the two-pocket locator (issues #81 and #124).
//! The host feeds completed native actions directly. Queries cannot supply poses,
//! select a control arm, change tolerances or advance the simulation.
pub mod forming;
mod load;
use crate::observation::Observation;
pub(crate) use load::calibration;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const ORDER: &str = include_str!("../../../fixtures/production/locator/order.json");
const LOAD: &str = include_str!("../../../fixtures/production/locator/load.json");
const BATCH: &str = include_str!("../../../fixtures/production/locator/batch.json");
const GRIP_N: f64 = 0.01;
const LIFT_M: f64 = 0.035;
type Check<T> = Result<T, &'static str>;

#[derive(Clone, Deserialize)]
struct Acceptance {
    max_center_error_m: f64,
    max_angle_deg: f64,
    max_speed_m_s: f64,
    max_angular_speed_rad_s: f64,
    support_tolerance_n: f64,
    dwell_s: f64,
    min_withdrawal_m: f64,
}

#[derive(Clone, Deserialize)]
struct Joint {
    sockets_x_m: BTreeMap<String, f64>,
    jaw_size_m: [f64; 3],
    lip_size_m: [f64; 3],
    key_size_m: [f64; 3],
    jaw_mass_kg: f64,
    lip_mass_kg: f64,
    key_mass_kg: f64,
}

#[derive(Clone, Deserialize)]
struct Base {
    size_m: [f64; 3],
}

#[derive(Clone, Deserialize)]
struct Order {
    id: String,
    base: Base,
    join: Joint,
    acceptance: Acceptance,
    stops: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Batch {
    jaw_width_m: f64,
    jaw_length_m: f64,
    base_length_m: f64,
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

fn point(obs: &Observation, id: &str) -> Check<[f64; 3]> {
    obs.objects
        .get(id)
        .and_then(|o| o.body_origin_scene_m)
        .filter(|p| p.iter().all(|v| v.is_finite()))
        .ok_or("Missing or invalid body position")
}

fn angle_deg(obs: &Observation, id: &str) -> Check<f64> {
    let q = obs
        .objects
        .get(id)
        .and_then(|o| o.rotation_scene_xyzw)
        .ok_or("Missing orientation")?;
    let norm = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if !norm.is_finite() || (norm - 1.).abs() > 1e-6 {
        return Err("Invalid orientation");
    }
    // MJCF +Z is scene +Y. Compare to the nominal -90 degree X rotation.
    Ok(2.
        * ((q[3] - q[0]).abs() / std::f64::consts::SQRT_2)
            .min(1.)
            .acos()
            .to_degrees())
}

fn contacts(obs: &Observation) -> Check<impl Iterator<Item = (&[String; 2], f64)>> {
    let pairs = obs.contact_pairs.as_ref().ok_or("Missing contacts")?;
    let forces = obs
        .contact_pair_force_n
        .as_ref()
        .ok_or("Missing contact forces")?;
    let mut seen = BTreeSet::new();
    if pairs.len() != forces.len()
        || forces.iter().any(|f| !f.is_finite() || *f < 0.)
        || pairs
            .iter()
            .any(|[a, b]| a == b || !seen.insert((a.min(b), a.max(b))))
    {
        return Err("Invalid or duplicate contact");
    }
    Ok(pairs.iter().zip(forces.iter().copied()))
}

fn contact(obs: &Observation, a: &str, b: &str) -> Check<f64> {
    Ok(contacts(obs)?
        .find(|([x, y], _)| (x == a && y == b) || (x == b && y == a))
        .map_or(0., |(_, f)| f))
}

fn pads(obs: &Observation, id: &str) -> Check<[f64; 2]> {
    obs.gripper_contact_force_n
        .get(id)
        .copied()
        .flatten()
        .filter(|p| p.iter().all(|v| v.is_finite() && *v >= 0.))
        .ok_or("Missing gripper evidence")
}

#[derive(Clone, PartialEq)]
enum Step {
    Wait,
    Pull,
    Other,
}

#[derive(Clone)]
struct Segment {
    step: Step,
    frames: Vec<Observation>,
}

/// Bounded observer for one continuous solver session. Only the last three actions
/// and peak bilateral lifts survive. Neither motion nor a lease can be issued here.
#[derive(Clone)]
pub struct Trial {
    order: Order,
    load: load::Load,
    initial: Observation,
    peak: BTreeMap<String, f64>,
    tail: VecDeque<Segment>,
    revision: u64,
    time_s: f64,
    error: Option<&'static str>,
}

impl Trial {
    /// Start before the first physics step, with the native projection of loose stock.
    pub fn new(initial: Observation) -> Check<Self> {
        let mut order: Order = serde_json::from_str(ORDER).map_err(|_| "Invalid locator order")?;
        let load = serde_json::from_str(LOAD).map_err(|_| "Invalid locator protocol")?;
        let batch: Batch = serde_json::from_str(BATCH).map_err(|_| "Invalid batch dimensions")?;
        if initial.scene_id != order.id
            || initial.source != "simulated_feedback"
            || initial.identity.runtime_revision != 0
            || initial.time_s != 0.
            || initial.identity.configuration_sha256.len() != 64
            || initial.identity.epoch.is_empty()
            || initial.frame.rotation != [[1., 0., 0.], [0., 0., 1.], [0., -1., 0.]]
            || initial.frame.translation_m != [0.; 3]
        {
            return Err("Expected initial locator feedback in the gantry frame");
        }
        let length = initial
            .objects
            .get("bed")
            .ok_or("Missing bed")?
            .dimensions_xyz_m[1];
        // The batch variant widens each jaw outwards, preserving the inside gap.
        let joint = &mut order.join;
        if length == batch.base_length_m {
            let delta = (batch.jaw_width_m - joint.jaw_size_m[0]) / 2.;
            for offset in joint.sockets_x_m.values_mut() {
                *offset += delta.copysign(*offset);
            }
            joint.jaw_size_m[0] = batch.jaw_width_m;
            joint.jaw_size_m[1] = batch.jaw_length_m;
        } else if length != order.base.size_m[1] {
            return Err("Unknown locator bed");
        }
        point(&initial, "blank")?;
        let mut peak = BTreeMap::new();
        for (id, stock) in &order.stops {
            let [x, y]: [f64; 2] = serde_json::from_value(stock["source_xy_m"].clone())
                .map_err(|_| "Invalid stock")?;
            let source = [x, joint.jaw_size_m[2] / 2. + joint.key_size_m[2], -y];
            if distance(point(&initial, id)?, source) > 1e-8
                || (initial.objects[id].dimensions_xyz_m[0]
                    - joint.jaw_size_m[0]
                    - 2. * joint.lip_size_m[0])
                    .abs()
                    > 1e-8
                || initial.objects[id].dimensions_xyz_m[1] != joint.jaw_size_m[1]
            {
                return Err("Expected loose locator stops");
            }
            peak.insert(id.clone(), 0.);
        }
        Ok(Self {
            order,
            load,
            initial,
            peak,
            tail: VecDeque::new(),
            revision: 0,
            time_s: 0.,
            error: None,
        })
    }

    /// Consume only the fresh frames generated by this completed mutation. Errors
    /// invalidate evidence for the rest of the session without affecting physics.
    pub fn record(&mut self, command: &Value, frames: &[Observation]) {
        if self.error.is_none() {
            self.error = self.ingest(command, frames).err();
        }
    }

    fn ingest(&mut self, command: &Value, frames: &[Observation]) -> Check<()> {
        let endpoint = frames.last().ok_or("Unrecorded action")?;
        let (auth, step) = match command["op"].as_str() {
            Some("wait") => (command, Step::Wait),
            Some("move_end_effector")
                if serde_json::from_value::<[f64; 3]>(command["position_scene_m"].clone()).ok()
                    == Some(self.load.pull_tcp_scene_m) =>
            {
                (&command["action"], Step::Pull)
            }
            Some("move_end_effector" | "set_gripper") => (&command["action"], Step::Other),
            _ => return Err("Unexpected physical operation"),
        };
        let pin = &self.initial.identity;
        if auth["epoch"] != pin.epoch || auth["expected_revision"] != self.revision {
            return Err("Stale locator command");
        }
        for obs in frames {
            let id = &obs.identity;
            let dt = obs.time_s - self.time_s;
            if obs.source != "simulated_feedback"
                || obs.scene_id != self.initial.scene_id
                || id.epoch != pin.epoch
                || id.configuration_sha256 != pin.configuration_sha256
                || id.scene_revision != pin.scene_revision
                || id.runtime_revision <= self.revision
                || !(dt > 0. && dt <= self.load.max_interval_s)
            {
                return Err("Missing, stale or mismatched locator observation");
            }
            for key in self
                .order
                .stops
                .keys()
                .map(String::as_str)
                .chain(["blank", "bed"])
            {
                let obj = obs.objects.get(key).ok_or("Missing locator body")?;
                let original = &self.initial.objects[key];
                if original.source_digest.is_empty()
                    || obj.source_digest != original.source_digest
                    || obj.asset_id != original.asset_id
                    || obj.dimensions_xyz_m != original.dimensions_xyz_m
                {
                    return Err("Changed component identity");
                }
            }
            for (key, peak) in &mut self.peak {
                let [a, b] = pads(obs, key)?;
                if a.min(b) >= GRIP_N {
                    *peak = peak.max(point(obs, key)?[1] - point(&self.initial, key)?[1]);
                }
                if (step == Step::Pull || self.tail.back().is_some_and(|s| s.step == Step::Pull))
                    && a.max(b) >= GRIP_N
                {
                    return Err("Gripper assisted the load test");
                }
            }
            self.revision = id.runtime_revision;
            self.time_s = obs.time_s;
        }
        if self.tail.len() == 3 {
            self.tail.pop_front();
        }
        let frames = if step == Step::Wait {
            frames.to_vec()
        } else {
            vec![endpoint.clone()]
        };
        self.tail.push_back(Segment { step, frames });
        Ok(())
    }

    /// Lateral acceptance bound pinned to the same protocol as the verdict.
    pub(crate) fn max_x_error_m(&self) -> f64 {
        self.load.max_x_error_m
    }

    /// Classify both arms identically at the current native revision. An invalid
    /// trace is inconclusive, distinct from a measured mechanical failure.
    pub fn verdict(&self, revision: u64) -> Value {
        self.score(revision)
            .unwrap_or_else(|error| json!({"status":"inconclusive","error":error}))
    }

    fn score(&self, revision: u64) -> Check<Value> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if revision != self.revision
            || self.tail.len() != 3
            || self.tail[0].step != Step::Wait
            || self.tail[1].step != Step::Pull
            || self.tail[2].step != Step::Wait
        {
            return Err("Missing current settle, pull or hold");
        }
        let release = &self.tail[0].frames;
        let baseline = release.last().ok_or("Missing unloaded baseline")?;
        let (assembly, stop) = self.assembly(release, baseline)?;
        let hold: Vec<_> = self.tail[1]
            .frames
            .iter()
            .chain(&self.tail[2].frames)
            .collect();
        let mut report = load::assess(&self.load, baseline, &hold, stop.as_deref())?;
        report["assembly_evidence"] = assembly;
        report["authority"] = json!("forma-core/locator-v1");
        Ok(report)
    }

    fn assembly(
        &self,
        release: &[Observation],
        end: &Observation,
    ) -> Check<(Value, Option<String>)> {
        let limits = &self.order.acceptance;
        let joint = &self.order.join;
        let weight = (joint.jaw_mass_kg + joint.key_mass_kg + 2. * joint.lip_mass_kg) * 9.81;
        let start = release
            .iter()
            .rposition(|s| end.time_s - s.time_s >= limits.dwell_s - 1e-8)
            .ok_or("Insufficient release dwell")?;
        let window = &release[start..];
        let mut components = BTreeMap::new();
        let mut occupied = BTreeMap::new();
        let mut loose = Vec::new();
        for (key, &lift) in &self.peak {
            let geom = format!("{key}_key");
            let mut socket = None;
            let mut peak_error: f64 = 0.;
            let mut peak_angle: f64 = 0.;
            let mut min_clearance = f64::INFINITY;
            let mut min_support = f64::INFINITY;
            let mut on_floor = false;
            for sample in window {
                let obj = &sample.objects[key];
                let pos = point(sample, key)?;
                let clearance = distance(sample.tcp_scene_m.ok_or("Missing TCP")?, pos);
                if !obj
                    .linear_speed_m_s
                    .is_some_and(|v| (0.0..=limits.max_speed_m_s).contains(&v))
                    || !obj
                        .angular_speed_rad_s
                        .is_some_and(|v| (0.0..=limits.max_angular_speed_rad_s).contains(&v))
                    || pads(sample, key)?.iter().any(|f| *f >= GRIP_N)
                    || !clearance.is_finite()
                    || clearance < limits.min_withdrawal_m
                {
                    return Err("Stop moving, held or insufficiently released");
                }
                let mut supports =
                    contacts(sample)?.filter(|(pair, f)| pair.contains(&geom) && *f > GRIP_N);
                let (pair, force) = supports.next().ok_or("Unsupported stop")?;
                if supports.next().is_some() {
                    return Err("Ambiguous key support");
                }
                if pair.iter().any(|k| k == "floor") && socket.is_none() {
                    on_floor = true;
                    continue;
                }
                if on_floor
                    || !pair.iter().any(|k| k == "bed_deck")
                    || (force - weight).abs() > limits.support_tolerance_n
                    || lift < LIFT_M
                {
                    return Err("Missing bilateral lift or independent deck support");
                }
                let [x, y, z] = point(sample, "bed")?;
                let center_y = y
                    + self.order.base.size_m[2] / 2.
                    + joint.key_size_m[2]
                    + joint.jaw_size_m[2] / 2.;
                let mut matches = joint
                    .sockets_x_m
                    .iter()
                    .map(|(slot, offset)| (slot, distance(pos, [x + offset, center_y, z])))
                    .filter(|(_, err)| *err <= limits.max_center_error_m);
                let (slot, error) = matches.next().ok_or("Misaligned stop")?;
                let angle = angle_deg(sample, key)?;
                if matches.next().is_some()
                    || socket.replace(slot).is_some_and(|s| s != slot)
                    || angle > limits.max_angle_deg
                {
                    return Err("Unstable or ambiguous seating");
                }
                peak_error = peak_error.max(error);
                peak_angle = peak_angle.max(angle);
                min_clearance = min_clearance.min(clearance);
                min_support = min_support.min(force);
            }
            let Some(slot) = socket else {
                loose.push(key);
                continue;
            };
            if occupied.insert(slot.as_str(), key.clone()).is_some() {
                return Err("Duplicate socket occupancy");
            }
            components.insert(
                key,
                json!({"socket":slot,"measured":end.objects[key],
                "peak_bilateral_lift_m":lift,"max_center_error_m":peak_error,
                "max_angle_deg":peak_angle,"min_withdrawal_m":min_clearance,
                "min_support_n":min_support}),
            );
        }
        if !occupied.contains_key("left") {
            return Err("Missing reference stop");
        }
        let report = json!({"components":components,"loose":loose,"occupied":occupied,
            "all_seated":occupied.len()==joint.sockets_x_m.len(),"bed":end.objects["bed"],
            "start":window[0].identity,"end":end.identity,"samples":window.len(),
            "retained_s":end.time_s-window[0].time_s});
        Ok((report, occupied.remove("right")))
    }
}

#[cfg(test)]
mod tests;
