//! Paired, finite-storage daily water balance for a bare growing medium.
use super::{balance, fraction, nonnegative, require, unique, SceneBinding, MAX_CELLS};
use crate::{Error, Scene};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The same forcing is applied to the open and covered medium.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoistureDay {
    /// Consecutive day number starting at one.
    pub day: u32,
    /// Gross precipitation over the bed before interception.
    pub rainfall_mm: f64,
    /// Net irrigation below the cover, independent of surface transmission.
    pub irrigation_l: f64,
    /// Potential loss from an open, wet surface.
    pub potential_evaporation_mm: f64,
}

/// Effective transmission over the entire bed. Both fractions are one in the control.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cover {
    /// Case identity, never used to select behavior.
    pub id: String,
    /// Fraction of incident rain entering the medium.
    pub rain_transmission_fraction: f64,
    /// Multiplier on potential surface evaporation.
    pub evaporation_transmission_fraction: f64,
}

/// One scene-bound medium and a set of paired sensitivity cases.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoistureRetention {
    /// Existing medium with local XYZ dimensions in metres, Y vertical.
    pub medium_instance_id: String,
    /// Pin the material geometry used to derive the bed volume.
    pub medium_source_digest: String,
    /// Same initial liquid inventory in both arms.
    pub initial_storage_l: f64,
    /// Pore volume per unit bulk volume.
    pub porosity: f64,
    /// Water volume per unit bulk volume at field capacity.
    pub field_capacity_fraction: f64,
    /// Daily fraction of the excess above field capacity that drains.
    pub daily_drainage_fraction: f64,
    /// Minimum increase in end-of-study water storage for acceptance.
    pub required_gain_l: f64,
    /// Each case has the same uncovered reference and forcing.
    pub covers: Vec<Cover>,
    /// Prescribed boundary conditions at daily resolution.
    pub days: Vec<MoistureDay>,
}

#[derive(Clone, Copy)]
struct Bed {
    area_m2: f64,
    saturation_l: f64,
    field_capacity_l: f64,
}

#[derive(Serialize)]
struct Ledger {
    start_storage_l: f64,
    rainfall_l: f64,
    irrigation_l: f64,
    excluded_rain_l: f64,
    overflow_l: f64,
    drainage_l: f64,
    evaporation_l: f64,
    end_storage_l: f64,
    balance_residual_l: f64,
}

impl Ledger {
    fn new(storage: f64) -> Self {
        Self {
            start_storage_l: storage,
            end_storage_l: storage,
            rainfall_l: 0.,
            irrigation_l: 0.,
            excluded_rain_l: 0.,
            overflow_l: 0.,
            drainage_l: 0.,
            evaporation_l: 0.,
            balance_residual_l: 0.,
        }
    }

    fn losses(&self) -> f64 {
        self.excluded_rain_l + self.overflow_l + self.drainage_l + self.evaporation_l
    }

    fn check(&mut self, bed: Bed) -> Result<(), Error> {
        let available = self.start_storage_l + self.rainfall_l + self.irrigation_l;
        let accounted = self.end_storage_l + self.losses();
        require(
            (0.0..=bed.saturation_l).contains(&self.end_storage_l),
            "storage",
            "Storage outside pore volume",
        )?;
        balance(available, accounted)?;
        self.balance_residual_l = available - accounted;
        Ok(())
    }

    /// Apply one physical step, then independently close the cumulative ledger.
    fn step(
        &mut self,
        bed: Bed,
        day: &MoistureDay,
        cover: &Cover,
        drainage: f64,
    ) -> Result<Self, Error> {
        let mut row = Self::new(self.end_storage_l);
        row.rainfall_l = day.rainfall_mm * bed.area_m2;
        row.irrigation_l = day.irrigation_l;
        let infiltrated = row.rainfall_l * cover.rain_transmission_fraction;
        row.excluded_rain_l = row.rainfall_l - infiltrated;
        let incoming = row.start_storage_l + infiltrated + row.irrigation_l;
        let demand = day.potential_evaporation_mm * bed.area_m2;
        nonnegative(incoming, "inflow")?;
        nonnegative(demand, "potential_evaporation_l")?;
        row.overflow_l = (incoming - bed.saturation_l).max(0.);
        let stored = incoming.min(bed.saturation_l);
        row.drainage_l = (stored - bed.field_capacity_l).max(0.) * drainage;
        let remaining = stored - row.drainage_l;
        let wetness = remaining.min(bed.field_capacity_l) / bed.field_capacity_l;
        row.evaporation_l =
            (demand * cover.evaporation_transmission_fraction * wetness).min(remaining);
        row.end_storage_l = remaining - row.evaporation_l;
        row.check(bed)?;

        self.rainfall_l += row.rainfall_l;
        self.irrigation_l += row.irrigation_l;
        self.excluded_rain_l += row.excluded_rain_l;
        self.overflow_l += row.overflow_l;
        self.drainage_l += row.drainage_l;
        self.evaporation_l += row.evaporation_l;
        self.end_storage_l = row.end_storage_l;
        self.check(bed)?;
        Ok(row)
    }
}

impl MoistureRetention {
    fn bed(&self, binding: &SceneBinding, scene: &Scene) -> Result<Bed, Error> {
        let id = &self.medium_instance_id;
        require(
            binding.entity_ids.contains(id),
            "medium_instance_id",
            "Medium is outside the binding",
        )?;
        let instance = scene
            .instances
            .iter()
            .find(|i| i.id == *id)
            .ok_or_else(|| Error::new("REFERENCE", id, "Missing medium instance"))?;
        let asset = scene
            .assets
            .iter()
            .find(|a| a.id == instance.asset_id && a.filesystem_version == instance.asset_version)
            .ok_or_else(|| Error::new("REFERENCE", id, "Missing medium asset"))?;
        require(
            asset.source_digest == self.medium_source_digest
                && !self.medium_source_digest.trim().is_empty(),
            "medium_source_digest",
            "Medium asset changed",
        )?;
        require(
            instance.parent_id.is_none()
                && instance.transform.rotation_xyz_deg[0] == 0.0
                && instance.transform.rotation_xyz_deg[2] == 0.0,
            "medium_instance_id",
            "Expected a horizontal, top-level medium",
        )?;
        let [width, depth, length] = asset.dimensions_xyz_m;
        let area_m2 = width * length;
        let volume_l = area_m2 * depth * 1000.;
        fraction(self.porosity, "porosity")?;
        fraction(self.field_capacity_fraction, "field_capacity_fraction")?;
        fraction(self.daily_drainage_fraction, "daily_drainage_fraction")?;
        let saturation_l = volume_l * self.porosity;
        let field_capacity_l = volume_l * self.field_capacity_fraction;
        require(
            saturation_l.is_finite()
                && field_capacity_l > 0.
                && self.field_capacity_fraction <= self.porosity,
            "field_capacity_fraction",
            "Require positive field capacity within finite pore volume",
        )?;
        require(
            (0.0..=saturation_l).contains(&self.initial_storage_l),
            "initial_storage_l",
            "Initial water outside pore volume",
        )?;
        require(
            self.required_gain_l.is_finite() && self.required_gain_l > 0.,
            "required_gain_l",
            "A positive finite target is required",
        )?;
        Ok(Bed {
            area_m2,
            saturation_l,
            field_capacity_l,
        })
    }

    pub(super) fn run(&self, binding: &SceneBinding, scene: &Scene) -> Result<Vec<Value>, Error> {
        require(
            !self.days.is_empty()
                && (1..=32).contains(&self.covers.len())
                && self.days.len() <= MAX_CELLS / (2 * self.covers.len()),
            "days",
            "Missing forcing or covers, or study exceeds limits",
        )?;
        let bed = self.bed(binding, scene)?;
        unique(self.covers.iter().map(|c| c.id.as_str()), "covers.id")?;
        for (i, day) in self.days.iter().enumerate() {
            require(
                day.day as usize == i + 1,
                "day",
                "Expected consecutive days starting at one",
            )?;
            nonnegative(day.rainfall_mm, "rainfall_mm")?;
            nonnegative(day.irrigation_l, "irrigation_l")?;
            nonnegative(day.potential_evaporation_mm, "potential_evaporation_mm")?;
        }
        let open = Cover {
            id: "open".into(),
            rain_transmission_fraction: 1.,
            evaporation_transmission_fraction: 1.,
        };
        let mut results = Vec::new();
        for cover in &self.covers {
            fraction(
                cover.rain_transmission_fraction,
                "rain_transmission_fraction",
            )?;
            fraction(
                cover.evaporation_transmission_fraction,
                "evaporation_transmission_fraction",
            )?;
            let mut uncovered = Ledger::new(self.initial_storage_l);
            let mut covered = Ledger::new(self.initial_storage_l);
            let mut daily = Vec::new();
            for day in &self.days {
                let a = uncovered.step(bed, day, &open, self.daily_drainage_fraction)?;
                let b = covered.step(bed, day, cover, self.daily_drainage_fraction)?;
                daily.push(json!({"day":day.day,"uncovered":a,"covered":b,
                    "retention_delta_l":b.end_storage_l-a.end_storage_l}));
            }
            let delta = covered.end_storage_l - uncovered.end_storage_l;
            let avoided = uncovered.losses() - covered.losses();
            // Check the gain against independent flow totals at the inventory scale.
            balance(
                covered.end_storage_l + covered.losses(),
                uncovered.end_storage_l + uncovered.losses(),
            )?;
            let status = if delta >= self.required_gain_l {
                "passed"
            } else {
                "failed"
            };
            results.push(json!({"id":cover.id,"daily":daily,
                "summary":{"days":self.days.len(),"uncovered":uncovered,"covered":covered,
                    "retention_delta_l":delta,"avoided_losses_l":avoided,"delta_residual_l":delta-avoided,
                    "required_gain_l":self.required_gain_l,"status":status},
                "medium":{"instance_id":self.medium_instance_id,"area_m2":bed.area_m2,
                    "field_capacity_l":bed.field_capacity_l,"saturation_l":bed.saturation_l}}));
        }
        Ok(results)
    }
}
