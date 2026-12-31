//! Validate the complete recipe before the first control can be issued.
use super::{fail, Amount, Entity, Error, Ledger, Map, Opening, Unit};
use crate::identifier;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Stage,
    Feed,
    Unlock,
    Insert,
    Lock,
    Release,
    Proof,
    Return,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    pub owner: String,
    pub product: String,
    pub frame: String,
    pub bed: String,
    pub lift_axis: String,
    pub unlock_axis: String,
    pub lift_mm: f64,
    pub minimum_lift_mm: f64,
    pub alignment_mm: f64,
    pub minimum_n: f64,
    pub load_n: f64,
    pub dwell_s: f64,
    pub steps: Vec<Step>,
    pub joints: Vec<Joint>,
    pub seats: Vec<Seat>,
    pub kit: Vec<Component>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Step {
    pub phase: Phase,
    pub position: Map,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Joint {
    pub part: String,
    pub driver_axis: String,
    pub latch: String,
    pub side: i8,
    pub seat_mm: [f64; 3],
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Seat {
    pub part: String,
    pub support: String,
    pub gate_axis: String,
    pub seat_mm: [f64; 3],
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Component {
    pub id: String,
    pub body: String,
    pub material: String,
    pub source: String,
}

impl Plan {
    pub fn inventory(&self) -> Result<Ledger, Error> {
        identifier(&self.product, "assembly.product")?;
        let mut parts = BTreeSet::from([&self.frame]);
        let mut sources = BTreeSet::new();
        if self.joints.is_empty()
            || self.seats.is_empty()
            || self.kit.len() > 64
            || self
                .joints
                .iter()
                .any(|j| !matches!(j.side, -1 | 1) || !parts.insert(&j.part))
            || self.seats.iter().any(|s| !parts.insert(&s.part))
            || self.kit.iter().any(|c| {
                c.id != c.body
                    || c.id == self.product
                    || !parts.remove(&c.body)
                    || !sources.insert(&c.source)
            })
            || !parts.is_empty()
        {
            return Err(fail(
                "Assembly requires one distinct stock item per physical part",
            ));
        }
        Ledger::new(
            self.kit
                .iter()
                .map(|c| Opening {
                    at: self.owner.clone(),
                    source: c.source.clone(),
                    entity: Entity {
                        id: c.id.clone(),
                        components: vec![Amount {
                            material: c.material.clone(),
                            unit: Unit::Piece,
                            quantity: 1,
                        }],
                    },
                })
                .collect(),
        )
    }

    // Gates may open in any topological order, before unlocking or after
    // release. The other phases move exactly one tool group at a time.
    pub fn validate(&self, neutral: &Map, tolerance: f64) -> Result<(), Error> {
        use Phase::*;
        let drivers: BTreeSet<_> = self.joints.iter().map(|j| &j.driver_axis).collect();
        let mut gates: BTreeSet<_> = self.seats.iter().map(|s| &s.gate_axis).collect();
        let axes: BTreeSet<_> = drivers
            .iter()
            .chain(&gates)
            .copied()
            .chain([&self.lift_axis, &self.unlock_axis])
            .collect();
        if [
            self.lift_mm,
            self.minimum_lift_mm,
            self.alignment_mm,
            self.minimum_n,
            self.load_n,
            self.dwell_s,
        ]
        .iter()
        .any(|v| !v.is_finite() || *v <= 0.)
            || self.minimum_lift_mm > self.lift_mm
            || self.minimum_lift_mm <= self.alignment_mm
            || self.load_n <= self.minimum_n
            || self.alignment_mm < tolerance
            || axes.len() != self.joints.len() + gates.len() + 2
            || axes.iter().any(|id| !neutral.contains_key(*id))
            || self.steps.first().is_none_or(|s| s.phase != Stage)
            || self
                .steps
                .iter()
                .map(|s| s.phase)
                .filter(|p| *p != Feed)
                .ne([Stage, Unlock, Insert, Lock, Release, Proof, Return])
        {
            return Err(fail("Invalid assembly limits, tools or phase order"));
        }
        let mut supports = BTreeSet::from([&self.frame]);
        let mut previous = neutral;
        let mut can_feed = false;
        for step in &self.steps {
            let goal = &step.position;
            if goal.keys().ne(axes.iter().copied()) {
                return Err(fail("Assembly requires complete millimetre goals"));
            }
            let changed: BTreeSet<_> = goal.keys().filter(|k| goal[*k] != previous[*k]).collect();
            let advanced = |k: &String| goal[k] - neutral[k] > tolerance;
            let home = |k: &String| goal[k] == neutral[k];
            let valid = match step.phase {
                Stage => changed.is_empty(),
                Feed => {
                    let gate = changed
                        .first()
                        .copied()
                        .filter(|g| {
                            can_feed && changed.len() == 1 && advanced(g) && gates.remove(*g)
                        })
                        .ok_or_else(|| fail("Expected a single unused assembly gate"))?;
                    let group = self.seats.iter().filter(|s| s.gate_axis == *gate);
                    if group.clone().any(|s| !supports.contains(&s.support)) {
                        return Err(fail("Assembly support must be installed first"));
                    }
                    supports.extend(group.map(|s| &s.part));
                    true
                }
                Unlock | Lock => {
                    changed == BTreeSet::from([&self.unlock_axis])
                        && if step.phase == Unlock {
                            advanced(&self.unlock_axis)
                        } else {
                            home(&self.unlock_axis)
                        }
                }
                Insert => changed == drivers && drivers.iter().copied().all(advanced),
                Release => {
                    supports.extend(self.joints.iter().map(|j| &j.part));
                    changed == drivers && drivers.iter().copied().all(home)
                }
                Proof | Return => {
                    gates.is_empty()
                        && changed == BTreeSet::from([&self.lift_axis])
                        && if step.phase == Proof {
                            goal[&self.lift_axis] - neutral[&self.lift_axis] == self.lift_mm
                        } else {
                            home(&self.lift_axis)
                        }
                }
            };
            if !valid {
                return Err(fail("Unexpected assembly tool motion"));
            }
            can_feed = matches!(step.phase, Stage | Feed | Release);
            previous = goal;
        }
        Ok(())
    }
}
