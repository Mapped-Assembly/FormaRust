//! One bench owns one lifecycle history. A measured displacement charges
//! stock, release permits a reading, and only a verified drain frees the cell.
mod optics;
#[cfg(test)]
mod tests;

use crate::{
    execution::fail,
    identifier,
    lifecycle::{Action, Amount, Entity, Event, Ledger, Location, Opening, Unit},
    Error,
};
use optics::{Fit, Reading};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

// Water, reference, independent control, unknown.
type Masses = [u64; 4];

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    pub id: String,
    pub sample: String,
    pub concentration: f64,
    pub seed: u32,
    pub control_mg: u64,
    pub detector_bias: f64,
    pub retry: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Lot {
    id: String,
    name: String,
    mg: u64,
    mg_l: f64,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Cal,
    Qc,
    Sample,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Step {
    name: String,
    kind: Kind,
    target: Option<f64>,
    draws: Vec<(usize, u64)>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Method {
    id: String,
    wavelength_nm: u32,
    path_cm: f64,
    response: f64,
    offset: f64,
    mass_tolerance_mg: u64,
    qc_tolerance_pct: f64,
    min_r2: f64,
    max_rsd_pct: f64,
    lots: [Lot; 4],
    steps: [Step; 8],
}

impl Method {
    pub(super) fn charge_mg(&self) -> u64 {
        // The blank contains one source. Treat malformed input as no charge
        // until the full method validation below reports the offending draw.
        match self.steps[0].draws.as_slice() {
            [(0, mg)] => *mg,
            _ => 0,
        }
    }

    pub(super) fn tolerance_mg(&self) -> u64 {
        self.mass_tolerance_mg
    }

    // Four calibration points, a separate check lot and three independent
    // unknown draws. The sample concentration never supplies a fit target.
    fn recipe(&self) -> Result<[Masses; 8], Error> {
        use Kind::*;
        identifier(&self.id, "method.id")?;
        let mut ids = BTreeSet::new();
        if self.wavelength_nm == 0
            || self.response <= 0.
            || self.path_cm <= 0.
            || !(self.response * self.path_cm).is_finite()
            || !self.offset.is_finite()
            || !(0. < self.min_r2 && self.min_r2 <= 1.)
            || !(0. < self.qc_tolerance_pct && self.qc_tolerance_pct < 100.)
            || !(0. < self.max_rsd_pct && self.max_rsd_pct < 100.)
            || self.lots.iter().any(|l| {
                l.name.trim().is_empty()
                    || l.id.trim().is_empty()
                    || l.id.len() > 480
                    || !ids.insert(&l.id)
                    || l.mg > u32::MAX as u64
                    || !l.mg_l.is_finite()
                    || l.mg_l < 0.
            })
        {
            return Err(fail("Invalid assay calibration or stock identity"));
        }
        let mut recipe = [[0; 4]; 8];
        let mut last = 0.;
        for (i, (s, m)) in self.steps.iter().zip(&mut recipe).enumerate() {
            identifier(&s.name, "method.step")?;
            for &(k, q) in &s.draws {
                if k >= 4 || m[k] != 0 || q <= self.mass_tolerance_mg || q > u32::MAX as u64 {
                    return Err(fail("Invalid assay draw"));
                }
                m[k] = q;
            }
            if m.iter().sum::<u64>() != self.charge_mg() {
                return Err(fail("Expected equal assay charge masses"));
            }
            let valid = match (i, s.kind, s.target) {
                (0, Cal, Some(0.)) => m[0] > 0 && m[1..] == [0, 0, 0],
                (1..=3, Cal, Some(x)) if x > last && x.is_finite() => {
                    last = x;
                    m[1] > 0 && m[2..] == [0, 0]
                }
                (4, Qc, Some(x)) => {
                    x > 0. && x < last && m[2] > 0 && m[0] == 0 && m[1] == 0 && m[3] == 0
                }
                (5..=7, Sample, None) => m[3] > 0 && m[..3] == [0, 0, 0],
                _ => false,
            };
            if !valid {
                return Err(fail(
                    "Expected ordered standards, independent control and triplicates",
                ));
            }
        }
        Ok(recipe)
    }
}

#[derive(Clone, Serialize)]
struct Attempt {
    tick: u64,
    step: usize,
    expected_mg: Masses,
    actual_mg: Masses,
    ids: Vec<String>,
    reason: Option<&'static str>,
    retry: bool,
    drain_tick: Option<u64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Ready,
    Filled,
    Read,
    Drained,
}

#[derive(Clone)]
pub(super) struct Assay {
    settings: Settings,
    method: Method,
    recipe: [Masses; 8],
    life: Ledger,
    step: usize,
    phase: Phase,
    tick: u64,
    reason: Option<String>,
    attempts: Vec<Attempt>,
    readings: Vec<Reading>,
    fit: Option<Fit>,
}

fn liquid(material: &str, id: String, quantity: u64) -> Entity {
    Entity {
        id,
        components: vec![Amount {
            material: material.into(),
            quantity,
            unit: Unit::Mg,
        }],
    }
}

fn transfer(id: &str, to: &str, carrier: &str, tick: u64) -> Action {
    Action::Transfer {
        id: id.into(),
        to: to.into(),
        carrier: carrier.into(),
        evidence: format!("tick-{tick}"),
    }
}

impl Assay {
    pub(super) fn new(method: &Method, settings: &Settings) -> Result<Self, Error> {
        identifier(&settings.id, "bench.id")?;
        if matches!(settings.id.as_str(), "Intake" | "cell" | "waste")
            || method.lots[3].mg == 0
            || settings.control_mg > method.lots[2].mg
            || !settings.detector_bias.is_finite()
        {
            return Err(fail("Invalid assay bench"));
        }
        let mut method = method.clone();
        method.lots[2].mg = settings.control_mg;
        method.lots[3].id = settings.sample.clone();
        method.lots[3].mg_l = settings.concentration;
        let recipe = method.recipe()?;
        let mut opening = vec![];
        let mut reason = None;
        for (i, l) in method.lots.iter().enumerate() {
            if l.mg < recipe.iter().map(|m| m[i]).sum::<u64>() {
                reason = Some("stock".into());
            }
            if l.mg > 0 {
                opening.push(Opening {
                    at: if i == 3 {
                        "Intake".into()
                    } else {
                        settings.id.clone()
                    },
                    source: format!("manifest-{}", l.id),
                    entity: liquid(&l.id, format!("{}-0", l.id), l.mg),
                });
            }
        }
        Ok(Self {
            settings: settings.clone(),
            method,
            recipe,
            life: Ledger::new(opening)?,
            step: 0,
            phase: Phase::Ready,
            tick: 0,
            reason,
            attempts: vec![],
            readings: vec![],
            fit: None,
        })
    }

    // A stroke acting on several lots is atomic even if a later lot is short.
    fn commit(&mut self, tick: u64, at: &str, actions: Vec<Action>) -> Result<(), Error> {
        if tick <= self.tick {
            return Err(fail("Stale assay observation"));
        }
        let mut life = self.life.clone();
        for action in actions {
            let rev = life.history().events.len() as u64;
            life.apply(Event {
                operation: format!("event-{}", rev + 1),
                expected_revision: rev,
                tick,
                at: at.into(),
                action,
            })?;
        }
        self.life = life;
        self.tick = tick;
        Ok(())
    }

    pub(super) fn pickup(&mut self, tick: u64, carrier: &str) -> Result<(), Error> {
        if matches!(carrier, "cell" | "waste") || self.settings.id == carrier {
            return Err(fail("Invalid sample carrier"));
        }
        self.commit(
            tick,
            "Intake",
            vec![transfer(
                &format!("{}-0", self.settings.sample),
                carrier,
                carrier,
                tick,
            )],
        )
    }

    pub(super) fn deliver(&mut self, tick: u64, carrier: &str) -> Result<(), Error> {
        if carrier == "Intake" {
            return Err(fail("Missing sample pickup"));
        }
        self.commit(
            tick,
            carrier,
            vec![transfer(
                &format!("{}-0", self.settings.sample),
                &self.settings.id,
                carrier,
                tick,
            )],
        )
    }

    fn source(&self, index: usize) -> Option<(&str, u64)> {
        self.life.active().iter().find_map(|(id, loc)| {
            if matches!(loc, Location::At(s) if s == "cell" || s == "waste") {
                return None;
            }
            let amount = &self.life.record(id)?.components()[0];
            (amount.material == self.method.lots[index].id)
                .then_some((id.as_str(), amount.quantity))
        })
    }

    pub(super) fn available(&self) -> Masses {
        std::array::from_fn(|i| self.source(i).map_or(0, |(_, q)| q))
    }

    pub(super) fn accepted(&self) -> bool {
        self.reason.is_none() && self.step == self.recipe.len() && self.phase == Phase::Ready
    }

    pub(super) fn block(&mut self, cause: &str) {
        if self.reason.is_none() {
            self.reason = Some(cause.into());
        }
    }

    pub(super) fn request(&self) -> Option<Masses> {
        self.recipe
            .get(self.step)
            .copied()
            .filter(|_| self.reason.is_none() && self.phase == Phase::Ready)
    }

    fn retried(&self, reason: &str) -> bool {
        self.attempts
            .iter()
            .any(|a| a.retry && a.reason == Some(reason))
    }

    pub(super) fn stroke_correction(&self) -> bool {
        self.retried("short_fill")
    }

    // The measured stroke spends the displaced mass even when verification
    // fails. Neither a rejected reading nor a failed drain restores stock.
    pub(super) fn fill(&mut self, tick: u64, masses: Masses) -> Result<(), Error> {
        let expected = self
            .request()
            .ok_or_else(|| fail("Unexpected assay fill"))?;
        let Some((sample, _)) = self.source(3) else {
            return Err(fail("No sample stock"));
        };
        let bench = self.settings.id.clone();
        if !matches!(&self.life.active()[sample], Location::At(site) if site == &bench) {
            return Err(fail("Sample not delivered"));
        }
        let mut actions = vec![];
        let mut ids = vec![];
        let attempt = self.attempts.len() + 1;
        for (i, mg) in masses.into_iter().enumerate().filter(|(_, mg)| *mg != 0) {
            let (src, stock) = self.source(i).ok_or_else(|| fail("No assay stock"))?;
            let left = stock
                .checked_sub(mg)
                .ok_or_else(|| fail("Assay overdraw"))?;
            let lot = &self.method.lots[i].id;
            let id = format!("draw-{attempt}-{i}-cell");
            let mut outputs = vec![liquid(lot, id.clone(), mg)];
            if left > 0 {
                outputs.push(liquid(lot, format!("{lot}-{attempt}"), left));
            }
            actions.push(Action::Transform {
                process: "meter".into(),
                inputs: vec![src.into()],
                outputs,
            });
            actions.push(transfer(&id, "cell", "meter", tick));
            ids.push(id);
        }
        self.commit(tick, &bench, actions)?;
        let tol = self.method.tolerance_mg();
        let valid = masses
            .iter()
            .zip(expected)
            .all(|(m, q)| m.abs_diff(q) <= tol && (q > 0 || *m == 0))
            && masses.iter().sum::<u64>().abs_diff(expected.iter().sum()) <= tol;
        let reason = if valid {
            None
        } else if self.step >= 5 && masses[3] < expected[3] && masses[..3] == [0, 0, 0] {
            Some("short_fill")
        } else {
            Some("fill")
        };
        self.attempts.push(Attempt {
            tick,
            step: self.step,
            expected_mg: expected,
            actual_mg: masses,
            ids,
            reason,
            retry: false,
            drain_tick: None,
        });
        self.phase = Phase::Filled;
        Ok(())
    }

    pub(super) fn read(&mut self, tick: u64) -> Result<(), Error> {
        if self.reason.is_some() || self.phase != Phase::Filled || tick <= self.tick {
            return Err(fail("Unexpected assay reading"));
        }
        if self.attempts.last().unwrap().reason.is_none() {
            let reason = self.measure(tick)?;
            self.attempts.last_mut().unwrap().reason = reason;
        }
        self.phase = Phase::Read;
        self.tick = tick;
        Ok(())
    }

    pub(super) fn drain(&mut self, tick: u64) -> Result<(), Error> {
        if self.reason.is_some() || self.phase != Phase::Read {
            return Err(fail("Unexpected assay drain"));
        }
        let a = self.attempts.last().unwrap();
        let actions = a
            .ids
            .iter()
            .map(|id| transfer(id, "waste", "drain", tick))
            .collect();
        let fault = a.reason;
        self.commit(tick, "cell", actions)?;
        self.phase = Phase::Drained;
        self.attempts.last_mut().unwrap().drain_tick = Some(tick);
        if let Some(reason) = fault {
            if !self.settings.retry
                || !matches!(reason, "control" | "short_fill")
                || self.retried(reason)
            {
                self.block(reason);
                return Ok(());
            }
            self.attempts.last_mut().unwrap().retry = true;
        } else {
            self.step += 1;
        }
        Ok(())
    }

    // Retain the reservation until the drain piston has actually released.
    pub(super) fn reset(&mut self, tick: u64) -> Result<(), Error> {
        if self.phase != Phase::Drained || tick <= self.tick {
            return Err(fail("Unexpected assay reset"));
        }
        self.tick = tick;
        self.phase = Phase::Ready;
        if self.request().is_some_and(|goal| {
            goal.iter()
                .zip(self.available())
                .any(|(&q, stock)| q > stock)
        }) {
            self.block("stock");
        }
        Ok(())
    }

    pub(super) fn snapshot(&self) -> Value {
        let at = |station: &str| {
            self.life
                .active()
                .iter()
                .filter(|(_, loc)| matches!(loc, Location::At(s) if s == station))
                .map(|(id, _)| self.life.record(id).unwrap().components()[0].quantity)
                .sum::<u64>()
        };
        let stock = self.available();
        let admitted = self.method.lots.iter().map(|l| l.mg).sum::<u64>();
        let cell = at("cell");
        let waste = at("waste");
        let stats = self.stats();
        let status = if self.accepted() {
            "completed"
        } else if self.reason.is_some() {
            "blocked"
        } else {
            "running"
        };
        json!({"id":self.settings.id,"sample":self.settings.sample,"status":status,
            "reason":self.reason,"stock_mg":stock,"admitted_mg":admitted,"cell_mg":cell,"waste_mg":waste,
            "balance_mg":admitted as i64-(stock.iter().sum::<u64>()+cell+waste) as i64,
            "readings":self.readings,"fit":self.fit,"mean_mg_l":stats.map(|s|s.0),"rsd_pct":stats.map(|s|s.1),
            "attempts":self.attempts,"lifecycle":self.life.history()})
    }
}
