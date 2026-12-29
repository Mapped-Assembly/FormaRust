//! Versioned environmental studies evaluated by the shared Rust core.
//!
//! These are deterministic batch models, not hydraulic, weather or crop solvers.
//! Results are derived from explicit initial conditions, never a second scene store.
mod retention;
mod tracer;
mod water;
use crate::{identifier, Error, Scene};
pub use retention::{Cover, MoistureDay, MoistureRetention};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
pub use tracer::{Exchange, Inventory, Tracer};
pub use water::{Bed, Day, Water, WaterScenario};

/// Canonical environmental contract version, independent of scene versions.
pub const VERSION: &str = "forma.eco/1";
/// Models supported by both native and advisory hosts.
pub const MODELS: [&str; 3] = ["water_budget", "conservative_tracer", "moisture_retention"];
/// Bound computational work and output size for native and browser callers alike.
pub const MAX_CELLS: usize = 100_000;

/// Stateless input shared by the native CLI and the advisory WASM module.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvaluationRequest {
    /// Study to evaluate from its declared initial conditions.
    pub document: Document,
    /// Required for bound studies and forbidden for unbound studies.
    pub scene: Option<Scene>,
}

/// Environmental document with explicit provenance and optional scene binding.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    /// Must equal `forma.eco/1`.
    pub schema_id: String,
    /// Stable study identity.
    pub id: String,
    /// Assumptions and evidence provenance retained in results.
    pub provenance: Provenance,
    /// Exact authoritative scene revision used by a spatial study.
    pub scene: Option<SceneBinding>,
    /// Explicit, versioned solver selection; no task-name dispatch.
    pub model: Model,
}

/// Evidence metadata; does not imply empirical calibration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    /// For example `synthetic-sensitivity-scenarios`.
    pub evidence_status: String,
    /// Source URLs or artifact digests; no implicit fetching at runtime.
    pub sources: Vec<String>,
    /// Modeling assumptions and unresolved inputs.
    pub assumptions: Vec<String>,
}

/// References existing scene entities without copying geometry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneBinding {
    /// Existing scene identity.
    pub id: String,
    /// Reject evaluation after scene edits until inputs are explicitly reviewed.
    pub revision: u64,
    /// Referenced instances or spatial regions.
    pub entity_ids: Vec<String>,
}

/// Versioned batch models, each with its own numerical semantics.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "parameters",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Model {
    /// Daily finite-storage irrigation accounting, inflow before withdrawal.
    WaterBudget(Water),
    /// Simultaneous conservative tracer exchange, one-day steps.
    ConservativeTracer(Tracer),
    /// Paired open and covered water inventories with carryover.
    MoistureRetention(MoistureRetention),
}

impl Document {
    /// Decode a strict contract. Physical and scene validation occurs at evaluation.
    pub fn from_json(input: &str) -> Result<Self, Error> {
        serde_json::from_str(input).map_err(|e| Error::new("DECODE", "$", &e.to_string()))
    }

    /// Validate and evaluate from declared initial conditions using only this core.
    /// A scene-bound study must receive the authoritative snapshot, even via CLI.
    pub fn evaluate(&self, scene: Option<&Scene>) -> Result<Value, Error> {
        require(
            self.schema_id == VERSION,
            "schema_id",
            "Unsupported EcoIR version",
        )?;
        identifier(&self.id, "id")?;
        identifier(
            &self.provenance.evidence_status,
            "provenance.evidence_status",
        )?;
        require(
            !self.provenance.sources.is_empty() && !self.provenance.assumptions.is_empty(),
            "provenance",
            "Explicit sources and assumptions are required",
        )?;
        for text in self
            .provenance
            .sources
            .iter()
            .chain(&self.provenance.assumptions)
        {
            require(
                !text.trim().is_empty(),
                "provenance",
                "Empty provenance entry",
            )?;
        }
        if let Some(binding) = &self.scene {
            let scene = scene
                .ok_or_else(|| Error::new("REFERENCE", "scene", "Authoritative scene required"))?;
            scene.validate()?;
            require(binding.id == scene.id, "scene.id", "Scene identity differs")?;
            if binding.revision != scene.revision {
                return Err(Error::new(
                    "REVISION_CONFLICT",
                    "scene.revision",
                    "Review inputs against the current scene",
                ));
            }
            unique(
                binding.entity_ids.iter().map(String::as_str),
                "scene.entity_ids",
            )?;
            for id in &binding.entity_ids {
                require(
                    scene.instances.iter().any(|i| &i.id == id)
                        || scene.regions.iter().any(|r| &r.id == id),
                    "scene.entity_ids",
                    "Unresolved scene entity",
                )?;
            }
        } else {
            require(
                scene.is_none(),
                "scene",
                "Unbound study cannot silently use a scene",
            )?;
        }
        let scenarios = match &self.model {
            Model::WaterBudget(model) => {
                model.validate()?;
                // Water studies are spatial: the tank, catchment and beds must be pinned.
                let binding = self.scene.as_ref().ok_or_else(|| {
                    Error::new("REFERENCE", "scene", "Water model requires scene binding")
                })?;
                let scene = scene.expect("binding checked above");
                model.validate_scene(binding, scene)?;
                model.run()?
            }
            Model::MoistureRetention(model) => {
                let binding = self.scene.as_ref().ok_or_else(|| {
                    Error::new(
                        "REFERENCE",
                        "scene",
                        "Moisture retention requires scene binding",
                    )
                })?;
                require(
                    self.provenance.evidence_status == "synthetic-sensitivity-scenarios",
                    "provenance.evidence_status",
                    "This model is only validated for synthetic studies",
                )?;
                model.run(binding, scene.expect("binding checked above"))?
            }
            Model::ConservativeTracer(model) => {
                model.validate()?;
                model.run()?
            }
        };
        Ok(json!({"schema_id":"forma.eco-result/1", "study_id":self.id,
            "scene":self.scene, "provenance":self.provenance, "input":self,
            "numerics":{"step_days":1,"balance_absolute_tolerance":1e-9,"balance_relative_tolerance":1e-12},
            "scenarios":scenarios}))
    }
}

pub(super) fn require(ok: bool, path: &str, message: &str) -> Result<(), Error> {
    if ok {
        Ok(())
    } else {
        Err(Error::new("ECO_INVALID", path, message))
    }
}
pub(super) fn nonnegative(value: f64, path: &str) -> Result<(), Error> {
    require(
        value.is_finite() && value >= 0.0,
        path,
        "Expected finite nonnegative quantity",
    )
}
pub(super) fn fraction(value: f64, path: &str) -> Result<(), Error> {
    nonnegative(value, path)?;
    require(value <= 1.0, path, "Expected fraction in [0,1]")
}
pub(super) fn unique<'a>(ids: impl Iterator<Item = &'a str>, path: &str) -> Result<(), Error> {
    let mut seen = HashSet::new();
    for id in ids {
        identifier(id, path)?;
        require(seen.insert(id), path, "Duplicate identity")?;
    }
    Ok(())
}
pub(super) fn balance(initial: f64, final_value: f64) -> Result<(), Error> {
    require(
        initial.is_finite()
            && final_value.is_finite()
            && (initial - final_value).abs() <= 1e-9 + initial.abs() * 1e-12,
        "balance",
        "Conservation failed or numerical overflow",
    )
}
