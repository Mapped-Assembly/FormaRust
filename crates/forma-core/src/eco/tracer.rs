//! Port of the saved EcoIR conservative tracer prototype.
use super::*;
use std::collections::BTreeMap;

/// A conservative mass inventory; water volumes do not drive this model.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    /// Stable environmental region or boundary-ledger ID.
    pub id: String,
    /// Initial tracer mass, kg.
    pub initial_mass_kg: f64,
}
/// A daily transfer fraction of the source's beginning-of-step inventory.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exchange {
    /// Stable exchange identity.
    pub id: String,
    /// Source inventory ID.
    pub from: String,
    /// Destination inventory ID, including explicit external/waste ledgers.
    pub to: String,
    /// Fraction per one-day step; not a continuous-time rate constant.
    pub fraction_per_day: f64,
    /// Scenario IDs; `null` means all scenarios, empty means none.
    pub enabled_in: Option<Vec<String>>,
}
/// Fixed daily conservative transfer study.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tracer {
    /// Substance identity, retained separately from model selection.
    pub substance_id: String,
    /// Only kg is supported in this contract version.
    pub mass_unit: String,
    /// Only one-day stepping is supported; no silent resampling.
    pub step_days: u32,
    /// Number of daily steps; zero returns initial conditions.
    pub duration_days: u32,
    /// Nonempty inventory graph.
    pub regions: Vec<Inventory>,
    /// Directed transfers, all validated even when inactive.
    pub exchanges: Vec<Exchange>,
    /// Nonempty independent scenario identities.
    pub scenarios: Vec<String>,
}
impl Tracer {
    pub(super) fn validate(&self) -> Result<(), Error> {
        identifier(&self.substance_id, "substance_id")?;
        require(
            self.mass_unit == "kg" && self.step_days == 1,
            "units",
            "Expected kg and one-day steps",
        )?;
        require(
            !self.regions.is_empty() && !self.scenarios.is_empty(),
            "regions/scenarios",
            "Empty study",
        )?;
        require(
            self.regions.len() <= 128 && self.exchanges.len() <= 512 && self.scenarios.len() <= 32,
            "model",
            "At most 128 regions, 512 exchanges and 32 scenarios",
        )?;
        let work = (u64::from(self.duration_days) + 1)
            .saturating_mul((self.regions.len() + self.exchanges.len()) as u64)
            .saturating_mul(self.scenarios.len() as u64);
        require(
            work <= MAX_CELLS as u64,
            "duration_days",
            "Study exceeds work limit",
        )?;
        unique(self.regions.iter().map(|r| r.id.as_str()), "regions")?;
        unique(self.exchanges.iter().map(|e| e.id.as_str()), "exchanges")?;
        unique(self.scenarios.iter().map(String::as_str), "scenarios")?;
        for r in &self.regions {
            nonnegative(r.initial_mass_kg, &r.id)?;
        }
        for e in &self.exchanges {
            fraction(e.fraction_per_day, &e.id)?;
            require(
                e.from != e.to
                    && self.regions.iter().any(|r| r.id == e.from)
                    && self.regions.iter().any(|r| r.id == e.to),
                &e.id,
                "Invalid exchange references",
            )?;
            if let Some(ids) = &e.enabled_in {
                unique(ids.iter().map(String::as_str), &e.id)?;
                require(
                    ids.iter().all(|s| self.scenarios.contains(s)),
                    &e.id,
                    "Unknown scenario",
                )?;
            }
        }
        for scenario in &self.scenarios {
            for region in &self.regions {
                let total: f64 = self
                    .edges(scenario)
                    .filter(|e| e.from == region.id)
                    .map(|e| e.fraction_per_day)
                    .sum();
                require(
                    total <= 1.0,
                    &region.id,
                    "Outgoing fractions exceed inventory",
                )?;
            }
        }
        Ok(())
    }
    fn edges<'a>(&'a self, scenario: &'a str) -> impl Iterator<Item = &'a Exchange> {
        self.exchanges.iter().filter(move |e| {
            e.enabled_in
                .as_ref()
                .is_none_or(|ids| ids.iter().any(|s| s == scenario))
        })
    }
    pub(super) fn run(&self) -> Result<Vec<Value>, Error> {
        let mut results = Vec::new();
        for scenario in &self.scenarios {
            let mut state: BTreeMap<String, f64> = self
                .regions
                .iter()
                .map(|r| (r.id.clone(), r.initial_mass_kg))
                .collect();
            let total: f64 = state.values().sum();
            balance(total, total)?;
            let mut rows = vec![json!({"day":0,"mass_kg":state})];
            for day in 1..=self.duration_days {
                let mut delta: BTreeMap<String, f64> =
                    state.keys().map(|id| (id.clone(), 0.0)).collect();
                for edge in self.edges(scenario) {
                    let mass = state[&edge.from] * edge.fraction_per_day;
                    *delta.get_mut(&edge.from).unwrap() -= mass;
                    *delta.get_mut(&edge.to).unwrap() += mass;
                }
                for (id, value) in &mut state {
                    *value += delta[id];
                    require(
                        value.is_finite() && *value >= -1e-10,
                        id,
                        "Invalid resulting inventory",
                    )?;
                    // Only normalize roundoff; no physical mass may be silently discarded.
                    if *value < 0.0 {
                        *value = 0.0;
                    }
                }
                balance(total, state.values().sum())?;
                rows.push(json!({"day":day,"mass_kg":state}));
            }
            results.push(json!({"id":scenario,"daily":rows}));
        }
        Ok(results)
    }
}
