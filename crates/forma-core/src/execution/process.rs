//! Metered web conversion and packaging. Only the physics adapter advances the
//! plant. The same observer consumes every sample during live runs and replay.
mod ledger;

use super::{
    fail, instance::Position, live::MAX_TICKS, observed, transfer::position, validate_invocation,
    Execution, Feedback, Map,
};
use crate::{observation::contact_key, Error};
use ledger::{Ledger, Recipe};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Setup,
    Weave,
    Cut,
    Transfer,
    Wrap,
    Push,
    Pack,
    Load,
    Ship,
}
use Phase::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    owner: String,
    materials: Recipe,
    equipment: Equipment,
    steps: Vec<Step>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    phase: Phase,
    position: Map,
    clearance: Option<Map>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Equipment {
    roll: String,
    skid: String,
    bed: String,
    roll_radius_mm: f64,
    feed_radius_mm: f64,
    film_radius_mm: f64,
    feed_axis: String,
    film_axis: String,
    cutter_axis: String,
    press_axis: String,
    pusher_axis: String,
    gate_axis: String,
    pallet_axis: String,
    film_x_mm: f64,
    load_x_mm: f64,
    dock_x_mm: f64,
    minimum_n: f64,
    support_n: f64,
    tolerance_mm: f64,
    dwell_s: f64,
}

#[derive(Clone)]
struct Sensors {
    feed: String,
    film: String,
    cut: String,
    press: String,
    push: String,
    gate: String,
    bed: String,
    support: String,
    cutter: String,
    pallet: String,
}

#[derive(Clone, Default, Serialize)]
struct Meter {
    drawn_mm: f64,
    contact_mm: f64,
    wound_mm: f64,
}

impl Meter {
    // A reversing servo cannot count the same material twice. Accumulate
    // signed web travel only while the pressure sensor sees the nip closed.
    fn record(&mut self, deg: f64, radius: f64, wound: f64, contact: bool) {
        let travel = deg.to_radians() * radius;
        self.drawn_mm += travel;
        if contact {
            self.contact_mm += travel;
            self.wound_mm += wound;
        }
    }
    fn engaged(&self) -> f64 {
        self.contact_mm.max(0.).min(self.drawn_mm.max(0.))
    }
    fn applied(&self) -> f64 {
        self.engaged().min(self.wound_mm.max(0.))
    }
}

#[derive(Clone, Default, Serialize)]
struct Measurements {
    feed: Meter,
    film: Meter,
    feed_mm: f64,
    film_drawn_mm: f64,
    film_applied_mm: f64,
    feed_n: f64,
    film_n: f64,
    cut_n: f64,
    press_n: f64,
    obstruction_n: f64,
    push_n: f64,
    support_n: f64,
    skid_x_mm: f64,
    width_mm: f64,
    lost_support: bool,
    minimum_carriage_n: Option<f64>,
    maximum_drift_mm: f64,
}

/// Keep the observed start tick independently of the sample count for audit.
#[derive(Clone, Default)]
struct Window {
    first: Option<u64>,
    samples: u64,
}

impl Window {
    fn observe(&mut self, tick: u64, qualifies: bool) {
        if !qualifies {
            *self = Self::default();
        } else {
            if self.first.is_none_or(|first| first + self.samples != tick) {
                self.first = Some(tick);
                self.samples = 0;
            }
            self.samples += 1;
        }
    }
}

#[derive(Clone)]
pub(super) struct Process {
    owner: String,
    equipment: Equipment,
    steps: Vec<Step>,
    sensors: Sensors,
    ledger: Ledger,
    stage: usize,
    retry: bool,
    status: &'static str,
    trace: Vec<Value>,
    measurements: Measurements,
    previous_rotation: f64,
    previous_feed: f64,
    previous_film: f64,
    loaded_at: Option<[f64; 3]>,
    required_samples: u64,
    settled: Window,
    peak_push: f64,
    peak_stop: f64,
    jam: Window,
    axis_tolerance: f64,
}

fn point(f: &Feedback, name: &str) -> Result<[f64; 3], Error> {
    position(f, name).ok_or_else(|| fail("Missing process body"))
}

// Read the passive spindle directly. Positions are unwrapped radians, including
// complete turns that cannot be reconstructed from a single rendered pose.
fn rotation(f: &Feedback, name: &str) -> Result<f64, Error> {
    observed(f, &format!("body:{name}:angle_rad")).ok_or_else(|| fail("Missing winding encoder"))
}

impl Execution {
    pub(super) fn bind_process(&mut self, raw: &Value) -> Result<(), Error> {
        let Plan {
            owner,
            materials,
            equipment: e,
            steps,
        } = serde_json::from_value(raw.clone()).map_err(|_| fail("Invalid process program"))?;
        let s = self
            .interactive
            .as_mut()
            .ok_or_else(|| fail("Expected interactive process"))?;
        let binding = s
            .agents
            .choices
            .get(&owner)
            .filter(|_| s.target.as_ref().is_some_and(|t| t["instance_id"] == owner))
            .ok_or_else(|| fail("Expected selected process owner"))?;
        let axes = binding.target["axes"]
            .as_array()
            .ok_or_else(|| fail("Missing process axes"))?;
        if s.inventory.is_some()
            || s.production.is_some()
            || s.stock.is_some()
            || steps.len() > 32
            || steps.last().is_none_or(|s| s.phase != Ship)
            || steps
                .iter()
                .map(|s| s.phase)
                .filter(|p| *p != Setup)
                .ne([Weave, Cut, Transfer, Wrap, Push, Pack, Load, Ship])
            || [
                e.roll_radius_mm,
                e.feed_radius_mm,
                e.film_radius_mm,
                e.minimum_n,
                e.support_n,
                e.dwell_s,
                e.tolerance_mm,
            ]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.)
        {
            return Err(fail("Invalid process limits, stages or ownership"));
        }
        let f = &self.feedback;
        let source = point(f, &e.skid)?[0];
        if [source, e.film_x_mm, e.load_x_mm, e.dock_x_mm]
            .windows(2)
            .any(|w| w[1] - w[0] <= 2. * e.tolerance_mm)
        {
            return Err(fail("Process stations must be separated"));
        }
        let body = |id: &str, unit: &str| {
            axes.iter()
                .find(|a| a["axis"] == id && a["unit"] == unit)
                .and_then(|a| a["body"].as_str())
                .ok_or_else(|| fail("Missing process axis or wrong unit"))
        };
        let pair = |a: &str, b: &str| {
            let key = contact_key(a, b).replacen("contact:", "body_contact:", 1);
            observed(f, &key).ok_or_else(|| fail("Unavailable process contact"))?;
            Ok::<_, Error>(key)
        };
        let cutter = body(&e.cutter_axis, "mm")?;
        let pallet = body(&e.pallet_axis, "mm")?;
        let sensors = Sensors {
            feed: pair(&e.roll, body(&e.feed_axis, "degree")?)?,
            film: pair(&e.roll, body(&e.film_axis, "degree")?)?,
            cut: pair(&e.roll, cutter)?,
            press: pair(&e.roll, body(&e.press_axis, "mm")?)?,
            push: pair(&e.skid, body(&e.pusher_axis, "mm")?)?,
            gate: pair(&e.skid, body(&e.gate_axis, "mm")?)?,
            bed: pair(&e.skid, &e.bed)?,
            support: pair(&e.skid, pallet)?,
            cutter: cutter.into(),
            pallet: pallet.into(),
        };
        let mut budget = 0.;
        let mut axis_tolerance = 0.;
        let mut previous = &f.positions;
        for step in &steps {
            for goal in std::iter::once(&step.position).chain(&step.clearance) {
                let (action, _) = validate_invocation(
                    &s.definitions,
                    &self.axes,
                    f,
                    binding.invocation(Position::Axes(goal.clone()))?,
                )?;
                let c = &action.completion;
                if !c.positions
                    || c.dwell_s < e.dwell_s
                    || c.tolerance <= 0.
                    || !c.conditions.is_empty()
                {
                    return Err(fail(
                        "Process requires position feedback and sufficient dwell",
                    ));
                }
                axis_tolerance = c.tolerance;
                budget += (c.timeout_s / self.timestep).ceil() + 1.;
            }
            for (id, phase) in [
                (&e.feed_axis, Weave),
                (&e.film_axis, Wrap),
                (&e.pallet_axis, Ship),
            ] {
                let delta = step.position[id] - previous[id];
                if if step.phase == phase {
                    delta <= axis_tolerance
                } else {
                    delta != 0.
                } {
                    return Err(fail("Unexpected metering or carrier movement"));
                }
            }
            if let Some(retry) = &step.clearance {
                if step.phase != Push
                    || retry[&e.gate_axis] <= step.position[&e.gate_axis] + axis_tolerance
                    || step
                        .position
                        .iter()
                        .any(|(k, v)| k != &e.gate_axis && retry[k] != *v)
                {
                    return Err(fail("Recovery may only raise the obstruction once"));
                }
            }
            previous = &step.position;
        }
        if budget > MAX_TICKS as f64 {
            return Err(fail("Process exceeds portable tick budget"));
        }
        s.sequence = Some(super::sequence::Sequence::Process(Box::new(Process {
            ledger: Ledger::new(materials)?,
            sensors,
            owner,
            steps,
            previous_rotation: rotation(f, &e.roll)?,
            previous_feed: f.positions[&e.feed_axis],
            previous_film: f.positions[&e.film_axis],
            required_samples: super::dwell_samples(e.dwell_s, self.timestep),
            equipment: e,
            stage: 0,
            retry: false,
            status: "running",
            trace: vec![],
            axis_tolerance,
            measurements: Measurements {
                skid_x_mm: source,
                ..Default::default()
            },
            loaded_at: None,
            settled: Window::default(),
            peak_stop: 0.,
            peak_push: 0.,
            jam: Window::default(),
        })));
        Ok(())
    }
}

impl Process {
    pub(super) fn running(&self) -> bool {
        self.status == "running"
    }
    pub(super) fn next_goal(&self) -> (&str, &Map) {
        let step = &self.steps[self.stage];
        (
            &self.owner,
            if self.retry {
                step.clearance.as_ref().expect("validated clearance")
            } else {
                &step.position
            },
        )
    }
    pub(super) fn snapshot(&self) -> Value {
        json!({"stage":self.stage,"phase":self.steps[self.stage].phase,"stage_count":self.steps.len(),
            "retry":self.retry,"status":self.status,"trace":self.trace,
            "measurements":self.measurements,"ledger":self.ledger.snapshot()})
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
            return Err(fail("Invalid process state or incomplete contacts"));
        }
        let e = &self.equipment;
        let k = &self.sensors;
        let m = &mut self.measurements;
        let step = &self.steps[self.stage];
        let phase = step.phase;
        let force = |key: &str| f.observations.get(key).copied().unwrap_or_default();
        let skid = point(f, &e.skid)?;
        let carrier = point(f, &k.pallet)?;
        let offset = std::array::from_fn(|i| skid[i] - carrier[i]);
        let at = |x: f64| (skid[0] - x).abs() <= e.tolerance_mm;
        let stable =
            observed(f, &format!("body:{}:linear_speed_m_s", e.skid)).is_some_and(|v| v <= 0.01);
        let rot = rotation(f, &e.roll)?;
        // The upper metering drum turns the loaded roll in the opposite sense.
        let wound = (self.previous_rotation - rot) * e.roll_radius_mm;
        self.previous_rotation = rot;
        let feed = f.positions[&e.feed_axis];
        let film = f.positions[&e.film_axis];
        m.skid_x_mm = skid[0];
        m.feed_n = force(&k.feed);
        m.film_n = force(&k.film);
        m.cut_n = force(&k.cut);
        m.press_n = force(&k.press);
        m.push_n = force(&k.push);
        m.obstruction_n = force(&k.gate);
        m.support_n = force(&k.support);
        self.peak_push = self.peak_push.max(m.push_n);
        self.peak_stop = self.peak_stop.max(m.obstruction_n);
        let bed = force(&k.bed) >= e.support_n;
        let supported = m.support_n >= e.support_n;
        let released = m.push_n == 0. && m.press_n == 0. && m.obstruction_n == 0.;
        if let Some(loaded) = self.loaded_at {
            m.minimum_carriage_n =
                Some(m.minimum_carriage_n.unwrap_or(m.support_n).min(m.support_n));
            for (from, to) in loaded.iter().zip(offset) {
                m.maximum_drift_mm = m.maximum_drift_mm.max((from - to).abs());
            }
            m.lost_support |= !supported || !released || m.maximum_drift_mm > e.tolerance_mm;
        }
        let blocked = phase == Push
            && m.obstruction_n >= e.minimum_n
            && m.push_n >= e.minimum_n
            && stable
            && !at(e.load_x_mm)
            && (f.positions[&e.pusher_axis] - step.position[&e.pusher_axis]).abs()
                > self.axis_tolerance;
        self.jam.observe(tick, blocked);
        let good = match phase {
            Setup => true,
            Weave => {
                m.feed.record(
                    feed - self.previous_feed,
                    e.feed_radius_mm,
                    wound,
                    m.feed_n >= e.minimum_n,
                );
                m.feed_mm = m.feed.engaged();
                bed && m.feed_n >= e.minimum_n
                    && m.feed_mm > 0.
                    && m.feed.wound_mm >= 0.95 * m.feed_mm
            }
            Cut => {
                m.width_mm = self.ledger.raw_width_mm() / 2. + point(f, &k.cutter)?[1]
                    - point(f, &e.roll)?[1];
                bed && m.cut_n >= e.minimum_n
            }
            Transfer => self.peak_push >= e.minimum_n && at(e.film_x_mm) && bed,
            Wrap => {
                m.film.record(
                    film - self.previous_film,
                    e.film_radius_mm,
                    wound,
                    m.film_n >= e.minimum_n && at(e.film_x_mm),
                );
                m.film_drawn_mm = m.film.drawn_mm.max(0.);
                m.film_applied_mm = m.film.applied();
                bed && at(e.film_x_mm) && m.film_n >= e.minimum_n
            }
            Push => {
                self.peak_push >= e.minimum_n
                    && at(e.load_x_mm)
                    && supported
                    && m.obstruction_n == 0.
            }
            Pack => at(e.load_x_mm) && supported && m.press_n >= e.minimum_n,
            Load => {
                at(e.load_x_mm)
                    && (carrier[0] - e.load_x_mm).abs() <= e.tolerance_mm
                    && supported
                    && released
            }
            Ship => {
                at(e.dock_x_mm)
                    && (carrier[0] - e.dock_x_mm).abs() <= e.tolerance_mm
                    && !m.lost_support
                    && self.loaded_at.is_some()
            }
        };
        self.previous_feed = feed;
        self.previous_film = film;
        self.settled.observe(tick, good && stable);
        let Some(completed) = boundary else {
            return Ok(());
        };
        let mut ok = completed && self.settled.samples >= self.required_samples;
        match phase {
            Cut => ok = self.ledger.cut(tick, m.feed_mm, m.width_mm.max(0.), ok)?,
            Wrap => {
                ok = self
                    .ledger
                    .wrap(tick, m.film_drawn_mm, m.film_applied_mm, ok)?
            }
            Pack if ok => self.ledger.pack(tick)?,
            Load if ok => {
                self.ledger.load(tick)?;
                self.loaded_at = Some(offset);
            }
            Ship if ok => self.ledger.ship(tick)?,
            Weave | Setup
                if !ok
                    && m.feed_mm > 0.
                    && !self.steps[..self.stage].iter().any(|s| s.phase == Cut) =>
            {
                self.ledger.cut(tick, m.feed_mm, 0., false)?;
            }
            _ => {}
        }
        let cause = if ok {
            None
        } else if self.jam.samples >= self.required_samples {
            Some("GATE_JAM")
        } else if !completed {
            Some("MOTION_TIMEOUT")
        } else {
            Some(match phase {
                Weave => "FEED_UNCONFIRMED",
                Cut => "CUT_UNQUALIFIED",
                Wrap => "WRAP_UNQUALIFIED",
                Pack => "CLOSURE_UNCONFIRMED",
                Load => "RELEASE_UNCONFIRMED",
                Ship if m.lost_support => "CARRIAGE_LOST",
                Ship => "DOCK_UNCONFIRMED",
                Transfer | Push => "TRANSFER_UNCONFIRMED",
                Setup => "UNSETTLED",
            })
        };
        self.trace.push(
            json!({"stage":self.stage,"phase":phase,"retry":self.retry,"tick":tick,"cause":cause,
            "motion":if completed {"completed"} else {"timed_out"},"verified":ok,
            "skid_x_mm":skid[0],"push_n":self.peak_push,"obstruction_n":self.peak_stop,
            "jam_ticks":self.jam.samples,"jam_first_tick":self.jam.first,
            "settled_ticks":self.settled.samples,"settled_first_tick":self.settled.first,
            "support_n":m.support_n,
            "feed_n":m.feed_n,"film_n":m.film_n,"cut_n":m.cut_n,"press_n":m.press_n}),
        );
        if ok {
            self.retry = false;
            if phase == Ship {
                self.status = "completed";
            } else {
                self.stage += 1;
            }
        } else if !completed
            && !self.retry
            && self.jam.samples >= self.required_samples
            && step.clearance.is_some()
        {
            self.retry = true;
        } else {
            self.status = "blocked";
        }
        self.settled = Window::default();
        self.jam = Window::default();
        self.peak_push = 0.;
        self.peak_stop = 0.;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winding_credit_is_bounded_by_drive_pressure_and_passive_travel() {
        let mut meter = Meter::default();
        let radius = 180. / std::f64::consts::PI;
        meter.record(50., radius, 100., false);
        assert_eq!(meter.applied(), 0.);
        meter.record(100., radius, 92., true);
        assert_eq!(meter.applied(), 92.);
        meter.record(-40., radius, -40., true);
        assert_eq!(meter.applied(), 52.);
        meter.record(10., radius, 100., true);
        assert!((meter.applied() - 70.).abs() < 1e-8);
        meter.record(-100., radius, 0., false);
        assert!((meter.applied() - 20.).abs() < 1e-8);
    }
}

#[cfg(test)]
mod dwell_tests;
