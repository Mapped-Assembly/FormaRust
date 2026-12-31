//! Inventory-fed spacer experiment (#81). All distances and servo targets are mm.
//! A projection reserves no material. Only measured transitions change the ledger.
use crate::{
    execution::{Feedback, Physics},
    observation::contact_key,
    production::{Decision, Order},
    Error,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Immutable capability catalog for the two-piece batch.
pub const ORDER: &str = include_str!("../../../../fixtures/production/locator/forming-order.json");
const IDS: [&str; 2] = ["A", "B"];
const DWELL: usize = 50;
type Result<T> = std::result::Result<T, Error>;

fn fault(reason: &str) -> Error {
    Error::new("SPACER_CELL", "forming", reason)
}

struct Cell<'a, P> {
    world: &'a mut P,
    frame: Feedback,
    controls: BTreeMap<String, f64>,
    tick: usize,
    penetration: f64,
    events: Vec<Value>,
    output: Vec<&'static str>,
    active: Option<&'static str>,
}

struct Sample<'a> {
    frame: &'a Feedback,
    id: &'a str,
}

impl Sample<'_> {
    fn obs(&self, key: &str) -> f64 {
        self.frame
            .observations
            .get(key)
            .copied()
            .unwrap_or(f64::NAN)
    }
    fn position(&self, axis: &str) -> f64 {
        self.obs(&format!("body:{}:{axis}_mm", self.id))
    }
    fn height(&self) -> f64 {
        self.obs(&format!("site:top{}:z_mm", self.id))
            - self.obs(&format!("site:bottom{}:z_mm", self.id))
    }
    fn force(&self, surface: &str, tool: &str) -> f64 {
        let key = contact_key(&format!("{surface}{}", self.id), tool);
        self.frame.observations.get(&key).copied().unwrap_or(0.)
    }
    fn base(&self, tool: &str) -> f64 {
        self.force("base", tool)
    }
    fn face(&self, tool: &str) -> f64 {
        self.force("face", tool)
    }
    fn still(&self) -> bool {
        self.obs(&format!("body:{}:linear_speed_m_s", self.id)) < 0.002
            && self.obs(&format!("body:{}:angular_speed_rad_s", self.id)) < 0.05
            && self.obs(&format!("body:{}:rotation_8", self.id)) > 0.9998
    }
    fn raw(&self) -> bool {
        (15.9..=16.1).contains(&self.height())
    }
    fn in_magazine(&self) -> bool {
        self.raw()
            && self.still()
            && self.base("magazine") > 0.15
            && self.position("x") < -35.
            && (self.position("y") + 100.).abs() < 1.
    }
    fn on_die(&self) -> bool {
        let trace = [0, 4, 8]
            .iter()
            .map(|k| self.obs(&format!("body:{}:rotation_{k}", self.id)))
            .sum::<f64>();
        trace >= 1. + 2. * 1_f64.to_radians().cos()
            && self.base("die") > 0.15
            && self.position("y").abs() < 2.
            && self.position("x").abs() < 2.2
            && self.still()
    }
    fn located(&self) -> bool {
        self.on_die() && self.base("seat") > 0.1 && self.base("stop") + self.face("stop") > 0.1
    }
    fn released(&self) -> bool {
        (11.85..=12.15).contains(&self.height())
            && self.face("punch") == 0.
            && self.face("probe") == 0.
    }
    fn delivered(&self) -> bool {
        self.released()
            && self.still()
            && self.base("outfeed") > 0.15
            && (80.0..=175.).contains(&self.position("y"))
            && self.base("ram") == 0.
            && self.base("die") == 0.
    }
    fn readings(&self) -> Value {
        json!({
            "x_mm":self.position("x"), "y_mm":self.position("y"), "height_mm":self.height(),
            "magazine_n":self.base("magazine"), "die_n":self.base("die"),
            "ram_n":self.base("ram"), "gate_n":self.base("gate")+self.face("gate"),
            "stop_n":self.base("stop")+self.face("stop"), "punch_n":self.face("punch"),
            "probe_n":self.face("probe"), "probe_height_mm":25.-self.frame.positions["probe"],
            "outfeed_n":self.base("outfeed")
        })
    }
}

impl<P: Physics> Cell<'_, P> {
    fn sample<'a>(&'a self, id: &'a str) -> Sample<'a> {
        Sample {
            frame: &self.frame,
            id,
        }
    }
    fn record(&mut self, id: &str, event: &str) {
        self.events
            .push(json!({"tick":self.tick,"stock":id,"event":event,
            "observed":self.sample(id).readings(), "axes_mm":self.frame.positions}));
    }
    fn step(&mut self) -> Result<()> {
        self.frame = self.world.step(&self.controls)?;
        self.tick += 1;
        let f = &self.frame;
        if f.fault.is_some()
            || !f.time_s.is_finite()
            || (f.time_s - self.tick as f64 * 0.001).abs() > 1e-8
            || f.observations
                .values()
                .chain(f.positions.values())
                .any(|x| !x.is_finite())
            || f.observations.get("contact_pairs_complete") != Some(&1.)
            || f.positions.keys().ne(self.controls.keys())
        {
            return Err(fault("invalid or discontinuous solver feedback"));
        }
        self.penetration = self.penetration.max(
            *f.observations
                .get("max_penetration_mm")
                .ok_or_else(|| fault("missing penetration"))?,
        );
        if self.penetration > 0.25
            || f.joints
                .iter()
                .any(|[q, min, max, unit]| *q < min - 0.1 * unit || *q > max + 0.1 * unit)
        {
            return Err(fault("physical limit exceeded"));
        }
        Ok(())
    }
    // Bounded target ramps followed by a settling interval. The motor may stall.
    fn drive(&mut self, axis: &str, target: f64, rate: f64) -> Result<()> {
        let from = self.controls[axis];
        let ticks = ((target - from).abs() * 1000. / rate).ceil() as usize;
        for i in 1..=ticks {
            *self.controls.get_mut(axis).unwrap() =
                from + (target - from) * i as f64 / ticks as f64;
            self.step()?;
        }
        for _ in 0..50 {
            self.step()?;
        }
        Ok(())
    }
    fn holds(&mut self, id: &str, check: impl Fn(Sample<'_>) -> bool) -> Result<bool> {
        let mut valid = true;
        for _ in 0..DWELL {
            self.step()?;
            valid &= check(self.sample(id));
        }
        Ok(valid)
    }

    // Same load and progress detector for every attempt. A time limit alone
    // is never positive evidence of an obstruction.
    fn advance(&mut self, id: &str) -> Result<bool> {
        let mut stalled = 0;
        let mut driven = 0;
        for _ in 0..1400 {
            let previous = self.sample(id).position("y");
            let target = (self.controls["ram"] + 0.08).min(104.);
            *self.controls.get_mut("ram").unwrap() = target;
            self.step()?;
            let s = self.sample(id);
            if s.base("ram") > 0.01 {
                driven += 1;
            }
            if s.base("ram") > 1.
                && s.base("gate") + s.face("gate") > 1.
                && target - self.frame.positions["ram"] > 0.5
                && (s.position("y") - previous).abs() < 0.003
            {
                stalled += 1;
                if stalled == 40 {
                    self.record(id, "stall");
                    return Ok(false);
                }
            } else {
                stalled = 0;
            }
            if target == 104. {
                if driven < 100 {
                    return Err(fault("no sustained feed contact"));
                }
                return Ok(true);
            }
        }
        Err(fault("feed timeout"))
    }

    fn feed(&mut self, id: &str, count: usize, recover: bool) -> Result<Option<&'static str>> {
        // The rear pusher advances the row one stock width per cycle.
        let target = 89.25 - 38. * (count - 1) as f64;
        self.drive("index", target, 125.)?;
        self.drive("index", target - 4., 125.)?;
        if !self.holds(id, |s| {
            s.still()
                && s.raw()
                && s.base("magazine") > 0.15
                && s.position("x").abs() < 1.5
                && (s.position("y") + 100.).abs() < 1.
        })? {
            return Err(fault("cross-feed did not present stock"));
        }
        self.record(id, "indexed");
        if !self.advance(id)? {
            if !recover {
                return Ok(Some("feed_stalled"));
            }
            // Unload the ram before raising the obstruction. One retry only.
            let backoff = (self.frame.positions["ram"] - 10.).max(0.);
            self.drive("ram", backoff, 80.)?;
            if !self.holds(id, |s| {
                s.base("ram") == 0.
                    && s.still()
                    && s.raw()
                    && s.position("y") - (s.frame.positions["ram"] - 104.) > 8.
            })? {
                return Err(fault("ram still loaded"));
            }
            self.record(id, "unloaded");
            self.drive("gate", 0., 125.)?;
            if !self.holds(id, |s| {
                s.frame.positions["gate"].abs() < 0.1
                    && s.raw()
                    && s.base("gate") + s.face("gate") == 0.
            })? {
                return Ok(Some("gate_stuck"));
            }
            self.record(id, "cleared");
            if !self.advance(id)? {
                return Ok(Some("feed_stalled"));
            }
        }
        self.drive("ram", 104., 80.)?;
        self.drive("ram", 100., 125.)?;
        if !self.holds(id, |s| s.on_die() && s.raw() && s.base("ram") == 0.)? {
            return Err(fault("stock did not reach the empty die"));
        }
        self.record(id, "fed");
        self.drive("seat", 6., 20.)?;
        if !self.holds(id, |s| s.located() && s.raw())? {
            return Ok(Some("location_failed"));
        }
        self.record(id, "located");
        Ok(None)
    }

    fn form_inspect(&mut self, id: &str) -> Result<bool> {
        self.drive("punch", 14.26, 20.)?;
        let loaded = self.holds(id, |s| {
            s.located() && s.face("punch") > 3. && s.base("die") > 3. && s.height() < 11.3
        })?;
        if loaded {
            self.record(id, "pressed");
        }
        self.drive("punch", 0., 35.)?;
        let retained = self.holds(id, |s| s.located() && s.released())?;
        // Always try the independent force-limited gauge, even for a missed stroke.
        self.drive("probe", 15., 25.)?;
        let gauged = self.holds(id, |s| {
            s.located()
                && s.face("punch") == 0.
                && (0.18..=0.27).contains(&s.face("probe"))
                && (11.8..=12.1).contains(&(25. - s.frame.positions["probe"]))
        })?;
        if !(loaded && retained && gauged) {
            return Ok(false);
        }
        self.record(id, "inspected");
        self.drive("probe", 0., 35.)?;
        self.drive("seat", 0., 25.)?;
        self.holds(id, |s| s.released() && s.on_die())
    }

    fn eject(&mut self, id: &str) -> Result<()> {
        let mut contact_ticks = 0;
        for _ in 0..1300 {
            let target = (self.controls["ram"] + 0.085).min(204.);
            *self.controls.get_mut("ram").unwrap() = target;
            self.step()?;
            if self.sample(id).base("ram") > 0.01 {
                contact_ticks += 1;
            }
            if target == 204. {
                break;
            }
        }
        self.drive("ram", 0., 140.)?;
        // The second ejection may slide the first part farther down the tray.
        // Check the entire delivered batch together for the full dwell.
        for _ in 0..DWELL {
            self.step()?;
            if contact_ticks < 100
                || !self.sample(id).delivered()
                || !self
                    .output
                    .iter()
                    .all(|other| self.sample(other).delivered())
            {
                return Err(fault("unverified outfeed"));
            }
        }
        self.record(id, "ejected");
        Ok(())
    }
}

impl<P: Physics> Cell<'_, P> {
    fn batch(&mut self, case: &str) -> Result<&'static str> {
        if matches!(case, "no-stop" | "restored") {
            self.drive("stop", 10., 80.)?;
            if self.frame.positions["stop"] < 9.9 {
                return Err(fault("stop did not retract"));
            }
            if case == "restored" {
                self.drive("stop", 0., 80.)?;
            }
        }
        // Let both free bodies fall the initial 0.1 mm and settle before grading.
        for _ in 0..DWELL {
            self.step()?;
        }
        for id in IDS {
            if !self.holds(id, |s| s.in_magazine())? {
                return Err(fault("expected raw stock in magazine"));
            }
        }
        let mut order: Order = serde_json::from_str(ORDER).map_err(|_| fault("invalid catalog"))?;
        let mut stage = "empty";
        let mut raw = IDS.to_vec();
        // Each step proposes only the next eligible capability. Reconstruct
        // material counts from measured transitions and reconcile independently.
        let inventory = |count: usize, stage: &str, finished: usize| {
            BTreeMap::from([
                ("raw".into(), count as u32),
                ("locator".into(), 1),
                (stage.to_owned(), 1),
                ("finished".into(), finished as u32),
            ])
            .into_iter()
            .filter(|(_, v)| *v != 0)
            .collect()
        };
        order.stock = inventory(raw.len(), stage, self.output.len());
        for _ in 0..=6 {
            let (route, expected) = match order.plan()? {
                Decision::Proposed { route, expected } => (route, expected),
                Decision::Complete
                    if self.output.len() == IDS.len()
                        && raw.is_empty()
                        && self.active.is_none() =>
                {
                    return Ok("complete")
                }
                _ => return Err(fault("infeasible production order")),
            };
            match route[0].as_str() {
                "feed" if stage == "empty" && !raw.is_empty() => {
                    if !raw.iter().all(|id| self.sample(id).in_magazine()) {
                        return Err(fault("inventory mismatch"));
                    }
                    raw.sort_by(|a, b| {
                        self.sample(a)
                            .position("x")
                            .total_cmp(&self.sample(b).position("x"))
                    });
                    let count = raw.len();
                    let id = raw.pop().unwrap();
                    self.active = Some(id);
                    self.record(id, "reserved");
                    // Inject a physical obstruction. Detection never reads the case.
                    if (matches!(case, "jam" | "blocked" | "stuck") && self.output.is_empty())
                        || (case == "late-jam" && self.output.len() == 1)
                    {
                        self.drive("gate", 20., 125.)?;
                    }
                    if let Some(reason) = self.feed(id, count, case != "blocked")? {
                        return Ok(reason);
                    }
                    stage = "located";
                }
                "form-inspect" if stage == "located" => {
                    let id = self.active.ok_or_else(|| fault("empty press"))?;
                    if !self.form_inspect(id)? {
                        return Ok("inspection_failed");
                    }
                    stage = "accepted";
                }
                "eject" if stage == "accepted" => {
                    let id = self.active.ok_or_else(|| fault("empty ejector"))?;
                    self.eject(id)?;
                    self.output.push(id);
                    self.active = None;
                    stage = "empty";
                }
                _ => return Err(fault("capability precondition failed")),
            }
            order.stock = inventory(raw.len(), stage, self.output.len());
            if order.stock != expected {
                return Err(fault("material reconciliation failed"));
            }
        }
        Err(fault("operation budget exceeded"))
    }
}

/// Drive one uninterrupted batch from the neutral, unstepped model. The host
/// applies disabled-drive controls before stepping and records actual commands.
pub fn run(world: &mut impl Physics, initial: Feedback, case: &str) -> Result<Value> {
    let mut cell = Cell {
        world,
        controls: initial.positions.clone(),
        frame: initial,
        tick: 0,
        penetration: 0.,
        events: vec![],
        output: vec![],
        active: None,
    };
    if ["ram", "gate", "index", "punch", "probe", "seat", "stop"]
        .iter()
        .any(|axis| cell.controls.get(*axis) != Some(&0.))
        || cell.frame.time_s != 0.
    {
        return Err(fault("expected neutral cell"));
    }
    let status = cell.batch(case)?;
    let final_state: BTreeMap<_, _> = IDS
        .iter()
        .map(|id| (*id, cell.sample(id).readings()))
        .collect();
    Ok(
        json!({"case":case,"status":status,"ticks":cell.tick,"events":cell.events,
        "finished":cell.output,"reserved":cell.active,"final":final_state,
        "max_penetration_mm":cell.penetration}),
    )
}
