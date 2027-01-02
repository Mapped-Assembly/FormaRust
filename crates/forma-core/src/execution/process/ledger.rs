//! Single-lot web conversion. The controller supplies contact-qualified
//! travel and cut width. Only these transitions may spend the opening lots.
use crate::{
    execution::fail,
    identifier,
    lifecycle::{
        Action, Amount, Entity, Event, Exit, Ledger as Lifecycle, Location, Opening, Unit,
    },
    Error,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Stock and output identities are data. Output amounts are never authored.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Recipe {
    yarn: Opening,
    core: Opening,
    film: Opening,
    label: Opening,
    pallet: Opening,
    blank: Opening,
    output: Output,
    raw_width_mm: u32,
    linear_density_mg_per_mm: u32,
    min_cloth_mg: u64,
    min_film_applied_mm: u32,
    min_film_efficiency_ppm: u32,
    carrier: String,
    dock: String,
    destination: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    cloth: String,
    trim: String,
    scrap: String,
    yarn_left: String,
    wip: String,
    roll: String,
    remainder: String,
    offcut: String,
    #[serde(rename = "box")]
    carton: String,
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Stage {
    Open,
    Cut,
    Wrapped,
    Packed,
    Loaded,
    Shipped,
}

#[derive(Clone)]
pub(super) struct Ledger {
    recipe: Recipe,
    life: Lifecycle,
    stage: Stage,
    failure: Option<&'static str>,
    feed: u64,
    width: u64,
    consumed: u64,
    cloth: u64,
    drawn: u64,
    applied: u64,
}

fn mm(measured: f64) -> Result<u64, Error> {
    if !(0.0..=f64::from(u32::MAX)).contains(&measured) {
        return Err(fail("Invalid mill measurement"));
    }
    Ok(measured.round() as u64)
}

fn amount(lot: &Opening, quantity: u64) -> Amount {
    Amount {
        quantity,
        ..lot.entity.components[0].clone()
    }
}

fn emit(outputs: &mut Vec<Entity>, id: &str, lot: &Opening, quantity: u64) {
    if quantity != 0 {
        outputs.push(Entity {
            id: id.into(),
            components: vec![amount(lot, quantity)],
        });
    }
}

fn transform(process: &str, inputs: &[&str], outputs: Vec<Entity>) -> Action {
    Action::Transform {
        process: process.into(),
        inputs: inputs.iter().map(|s| (*s).to_owned()).collect(),
        outputs,
    }
}

impl Ledger {
    pub(super) fn new(recipe: Recipe) -> Result<Self, Error> {
        let r = &recipe;
        let mut sources = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut initial = Vec::new();
        for (lot, unit) in [
            (&r.yarn, Unit::Mg),
            (&r.core, Unit::Piece),
            (&r.film, Unit::Mm),
            (&r.label, Unit::Piece),
            (&r.pallet, Unit::Piece),
            (&r.blank, Unit::Piece),
        ] {
            if lot.at != r.yarn.at
                || !sources.insert(&lot.source)
                || !ids.insert(&lot.entity.id)
                || lot.entity.components.len() != 1
                || lot.entity.components[0].unit != unit
                || (unit == Unit::Piece && lot.entity.components[0].quantity != 1)
                || lot.entity.components[0].quantity > (1 << 53) - 1
            {
                return Err(fail(
                    "Expected distinct, co-located material lots in exact units",
                ));
            }
            initial.push(lot.clone());
        }
        let o = &r.output;
        for id in [
            &o.cloth,
            &o.trim,
            &o.scrap,
            &o.yarn_left,
            &o.wip,
            &o.roll,
            &o.remainder,
            &o.offcut,
            &o.carton,
        ] {
            identifier(id, "materials.output")?;
            if !ids.insert(id) {
                return Err(fail("Material identities must be fresh"));
            }
        }
        for id in [&r.dock, &r.carrier, &r.destination] {
            identifier(id, "materials.route")?;
        }
        if r.dock == r.yarn.at
            || r.raw_width_mm < 2
            || r.linear_density_mg_per_mm == 0
            || r.min_cloth_mg == 0
            || r.min_film_applied_mm == 0
            || !(1..=1_000_000).contains(&r.min_film_efficiency_ppm)
        {
            return Err(fail("Invalid mill calibration, quality limit or dock"));
        }
        Ok(Self {
            recipe,
            life: Lifecycle::new(initial)?,
            stage: Stage::Open,
            failure: None,
            feed: 0,
            width: 0,
            consumed: 0,
            cloth: 0,
            drawn: 0,
            applied: 0,
        })
    }

    pub(super) fn raw_width_mm(&self) -> f64 {
        self.recipe.raw_width_mm.into()
    }

    fn require(&self, stage: Stage, tick: u64) -> Result<(), Error> {
        if self.failure.is_some()
            || self.stage != stage
            || tick == 0
            || self
                .life
                .history()
                .events
                .last()
                .is_some_and(|e| e.tick >= tick)
        {
            return Err(fail("Stale or out-of-order material event"));
        }
        Ok(())
    }

    // Multiple effects may depend on a single contact. Publish all or none.
    fn commit(
        &mut self,
        tick: u64,
        actions: impl IntoIterator<Item = (&'static str, Action)>,
    ) -> Result<(), Error> {
        let mut next = self.life.clone();
        for (operation, action) in actions {
            let at = if matches!(action, Action::Dispatch { .. }) {
                &self.recipe.dock
            } else {
                &self.recipe.yarn.at
            };
            next.apply(Event {
                operation: operation.into(),
                expected_revision: next.history().events.len() as u64,
                tick,
                at: at.clone(),
                action,
            })?;
        }
        self.life = next;
        Ok(())
    }

    /// Raw web mass follows measured travel and aggregate linear density.
    /// Round retained mass to the nearest mg and charge the exact residual
    /// to trim. An interrupted pass leaves the drawn mass as unusable scrap.
    pub(super) fn cut(
        &mut self,
        tick: u64,
        feed_mm: f64,
        width_mm: f64,
        stage: super::StageDecision,
    ) -> Result<super::StageDecision, Error> {
        self.require(Stage::Open, tick)?;
        let (feed, width) = (mm(feed_mm)?, mm(width_mm)?);
        let r = &self.recipe;
        let raw = u64::from(r.raw_width_mm);
        let demand = feed * u64::from(r.linear_density_mg_per_mm);
        let stock = r.yarn.entity.components[0].quantity;
        let consumed = demand.min(stock);
        let retained = if width > 0 && width < raw {
            ((u128::from(consumed) * u128::from(width) + u128::from(raw / 2)) / u128::from(raw))
                as u64
        } else {
            0
        };
        let stage =
            stage.require(demand <= stock && retained >= r.min_cloth_mg && retained < consumed);
        let ok = stage.verified();
        if consumed > 0 {
            let mut outputs = vec![];
            if ok {
                emit(&mut outputs, &r.output.cloth, &r.yarn, retained);
                emit(&mut outputs, &r.output.trim, &r.yarn, consumed - retained);
            } else {
                emit(&mut outputs, &r.output.scrap, &r.yarn, consumed);
            }
            emit(&mut outputs, &r.output.yarn_left, &r.yarn, stock - consumed);
            let cut = transform("weave-and-trim", &[&r.yarn.entity.id], outputs);
            self.commit(tick, [("cut", cut)])?;
        }
        self.feed = feed;
        self.width = width;
        self.consumed = consumed;
        if ok {
            self.cloth = retained;
            self.stage = Stage::Cut;
        } else {
            self.failure = Some(if demand > stock {
                "YARN_EXHAUSTED"
            } else {
                "UNQUALIFIED_CUT"
            });
        }
        Ok(stage)
    }

    /// Film drawn without nip contact becomes offcut. Partially adhered film
    /// stays on the unfinished web and tube. No label is spent at this stage.
    pub(super) fn wrap(
        &mut self,
        tick: u64,
        drawn_mm: f64,
        applied_mm: f64,
        stage: super::StageDecision,
    ) -> Result<super::StageDecision, Error> {
        self.require(Stage::Cut, tick)?;
        let (demand, adhered) = (mm(drawn_mm)?, mm(applied_mm)?);
        if adhered > demand {
            return Err(fail("Applied film exceeds draw"));
        }
        let r = &self.recipe;
        let stock = r.film.entity.components[0].quantity;
        let drawn = demand.min(stock);
        let applied = adhered.min(drawn);
        let stage = stage.require(
            demand <= stock
                && applied >= u64::from(r.min_film_applied_mm)
                && applied * 1_000_000 >= drawn * u64::from(r.min_film_efficiency_ppm),
        );
        let ok = stage.verified();
        if drawn > 0 {
            let mut inputs = vec![r.film.entity.id.as_str()];
            let mut outputs = vec![];
            if applied > 0 {
                inputs.extend([r.output.cloth.as_str(), r.core.entity.id.as_str()]);
                outputs.push(Entity {
                    id: r.output.wip.clone(),
                    components: vec![
                        amount(&r.yarn, self.cloth),
                        amount(&r.core, 1),
                        amount(&r.film, applied),
                    ],
                });
            }
            emit(&mut outputs, &r.output.remainder, &r.film, stock - drawn);
            emit(&mut outputs, &r.output.offcut, &r.film, drawn - applied);
            let wrap = transform("wind-and-wrap", &inputs, outputs);
            self.commit(tick, [("wrap", wrap)])?;
        }
        self.drawn = drawn;
        self.applied = applied;
        if ok {
            self.stage = Stage::Wrapped;
        } else {
            self.failure = Some(if demand > stock {
                "FILM_EXHAUSTED"
            } else {
                "UNQUALIFIED_WRAP"
            });
        }
        Ok(stage)
    }

    pub(super) fn pack(&mut self, tick: u64) -> Result<(), Error> {
        self.require(Stage::Wrapped, tick)?;
        let r = &self.recipe;
        let o = &r.output;
        let mut components = self
            .life
            .record(&o.wip)
            .ok_or_else(|| fail("Missing wound roll"))?
            .components()
            .to_vec();
        components.push(amount(&r.label, 1));
        let label = transform(
            "label",
            &[&o.wip, &r.label.entity.id],
            vec![Entity {
                id: o.roll.clone(),
                components,
            }],
        );
        let carton = transform(
            "form-carton",
            &[&r.blank.entity.id],
            vec![Entity {
                id: o.carton.clone(),
                components: vec![amount(&r.blank, 1)],
            }],
        );
        let pack = Action::Pack {
            id: o.roll.clone(),
            container: o.carton.clone(),
        };
        self.commit(tick, [("label", label), ("fold", carton), ("pack", pack)])?;
        self.stage = Stage::Packed;
        Ok(())
    }

    pub(super) fn load(&mut self, tick: u64) -> Result<(), Error> {
        self.require(Stage::Packed, tick)?;
        let load = Action::Pack {
            id: self.recipe.output.carton.clone(),
            container: self.recipe.pallet.entity.id.clone(),
        };
        self.commit(tick, [("load", load)])?;
        self.stage = Stage::Loaded;
        Ok(())
    }

    pub(super) fn ship(&mut self, tick: u64) -> Result<(), Error> {
        self.require(Stage::Loaded, tick)?;
        let r = &self.recipe;
        let id = &r.pallet.entity.id;
        let transfer = Action::Transfer {
            id: id.clone(),
            to: r.dock.clone(),
            carrier: r.carrier.clone(),
            evidence: format!("measured-arrival-{tick}"),
        };
        let ship = Action::Dispatch {
            id: id.clone(),
            reason: Exit::Shipment,
            destination: r.destination.clone(),
        };
        self.commit(tick, [("transport", transfer), ("ship", ship)])?;
        self.stage = Stage::Shipped;
        Ok(())
    }

    pub(super) fn snapshot(&self, owner: &str) -> Value {
        let r = &self.recipe;
        let roots = self.life.active();
        // Reserve the surviving work and unopened inputs. Offcuts and fresh
        // stock remainders are separate entities available for future use.
        let reservations: Vec<_> = [
            &r.yarn.entity.id,
            &r.core.entity.id,
            &r.film.entity.id,
            &r.label.entity.id,
            &r.blank.entity.id,
            &r.pallet.entity.id,
            &r.output.cloth,
            &r.output.wip,
            &r.output.roll,
            &r.output.carton,
        ]
        .into_iter()
        .filter(|id| matches!(roots.get(*id), Some(Location::At(_))))
        .collect();
        let yield_ppm = u128::from(self.cloth) * 1_000_000 / u128::from(self.consumed.max(1));
        let trim = if self.cloth == 0 {
            0
        } else {
            self.consumed - self.cloth
        };
        json!({
            "lifecycle":self.life.history(), "active":roots, "reservations":reservations,
            "claims":crate::factory::inventory::exclusive_claims(owner, reservations.iter().copied(), &[]),
            "input_ids":self.life.direct_inputs(&r.pallet.entity.id).expect("validated pallet").collect::<Vec<_>>(),
            "lineage":self.life.lineage(&r.pallet.entity.id).expect("validated pallet"),
            "feed_mm":self.feed,"width_mm":self.width,
            "yarn_mg":self.consumed,"cloth_mg":self.cloth,"trim_mg":trim,
            "scrap_mg":self.consumed-self.cloth-trim,
            "yarn_left_mg":r.yarn.entity.components[0].quantity-self.consumed,
            "yield_ppm":yield_ppm as u64,
            "film_drawn_mm":self.drawn,"film_applied_mm":self.applied,
            "film_waste_mm":self.drawn-self.applied,
            "film_left_mm":r.film.entity.components[0].quantity-self.drawn,
            "wrapped":self.stage>=Stage::Wrapped, "packed":self.stage>=Stage::Packed,
            "loaded":self.stage>=Stage::Loaded, "shipped":self.stage==Stage::Shipped,
            "failure":self.failure
        })
    }
}

#[cfg(test)]
mod tests;
