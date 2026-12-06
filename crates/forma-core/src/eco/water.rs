//! Port of Faux Cap's daily accounting, with no location-specific solver logic.
use super::*;

/// A demand region bound to existing scene instances and an assumed delivery rate.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bed {
    /// Bed instance ID.
    pub instance_id: String,
    /// Growing-medium instance whose XZ area is checked against this demand area.
    pub medium_instance_id: String,
    /// Nominal native fluidic outlet identity, retained for provenance.
    pub outlet_id: String,
    /// Nominal native fluidic channel identity.
    pub delivery_channel_id: String,
    /// Net growing area, square meters.
    pub area_m2: f64,
    /// Dimensionless crop coefficient; explicitly supplied, not calibrated here.
    pub crop_coefficient: f64,
    /// Prescribed nominal branch flow, litres per minute; not a hydraulic solution.
    pub delivery_l_min: f64,
}
/// One complete day of forcing; no interpolation or hidden missing days.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Day {
    /// Consecutive index beginning at one.
    pub day: u32,
    /// Rain depth over roof catchment, mm/day.
    pub rainfall_mm: f64,
    /// Effective direct rain over growing beds, mm/day.
    pub effective_rainfall_mm: f64,
    /// Reference evapotranspiration, mm/day.
    pub eto_mm: f64,
    /// Explicit external input to tank, litres.
    pub external_supply_l: f64,
    /// Available irrigation duration, minutes/day.
    pub irrigation_minutes: f64,
}
/// Independent scenario with explicit initial tank inventory.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterScenario {
    /// Stable scenario identity.
    pub id: String,
    /// Human-readable forcing explanation.
    pub description: String,
    /// Initial tank water, litres.
    pub initial_storage_l: f64,
    /// Nonempty daily forcing sequence.
    pub days: Vec<Day>,
}
/// Finite storage and same-day crop water-demand accounting.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Water {
    /// Existing scene tank instance.
    pub tank_instance_id: String,
    /// Existing scene catchment instance.
    pub catchment_instance_id: String,
    /// Usable tank capacity in litres; an explicit design assumption.
    pub tank_capacity_l: f64,
    /// Catchment plan area in square meters.
    pub catchment_area_m2: f64,
    /// Fraction of roof rainfall collected.
    pub runoff_coefficient: f64,
    /// Fraction of gross irrigation delivered to plant demand, strictly positive.
    pub irrigation_efficiency: f64,
    /// Daily fraction lost after inflow and overflow, before irrigation.
    pub storage_loss_fraction_per_day: f64,
    /// Nonempty demand and delivery regions.
    pub beds: Vec<Bed>,
    /// Independent forcing scenarios.
    pub scenarios: Vec<WaterScenario>,
}
impl Water {
    pub(super) fn validate(&self) -> Result<(), Error> {
        crate::positive(
            &[self.tank_capacity_l, self.catchment_area_m2],
            "water.dimensions",
        )?;
        fraction(self.runoff_coefficient, "runoff_coefficient")?;
        fraction(
            self.storage_loss_fraction_per_day,
            "storage_loss_fraction_per_day",
        )?;
        fraction(self.irrigation_efficiency, "irrigation_efficiency")?;
        require(
            self.irrigation_efficiency > 0.0,
            "irrigation_efficiency",
            "Efficiency must be positive",
        )?;
        require(
            !self.beds.is_empty() && !self.scenarios.is_empty(),
            "beds/scenarios",
            "Empty study",
        )?;
        require(
            self.beds.len() <= 128 && self.scenarios.len() <= 32,
            "model",
            "At most 128 beds and 32 scenarios",
        )?;
        let days: u64 = self.scenarios.iter().map(|s| s.days.len() as u64).sum();
        require(
            days.saturating_mul(self.beds.len() as u64 + 1) <= MAX_CELLS as u64,
            "scenarios",
            "Study exceeds work limit",
        )?;
        unique(
            self.beds.iter().map(|b| b.instance_id.as_str()),
            "beds.instance_id",
        )?;
        unique(
            self.beds.iter().map(|b| b.medium_instance_id.as_str()),
            "beds.medium_instance_id",
        )?;
        unique(
            self.beds.iter().map(|b| b.outlet_id.as_str()),
            "beds.outlet_id",
        )?;
        unique(
            self.beds.iter().map(|b| b.delivery_channel_id.as_str()),
            "beds.delivery_channel_id",
        )?;
        unique(self.scenarios.iter().map(|s| s.id.as_str()), "scenarios.id")?;
        for bed in &self.beds {
            crate::positive(&[bed.area_m2], "bed.area_m2")?;
            nonnegative(bed.crop_coefficient, "bed.crop_coefficient")?;
            nonnegative(bed.delivery_l_min, "bed.delivery_l_min")?;
        }
        for s in &self.scenarios {
            nonnegative(s.initial_storage_l, "initial_storage_l")?;
            require(
                s.initial_storage_l <= self.tank_capacity_l && !s.days.is_empty(),
                "scenario",
                "Overfilled tank or missing forcing",
            )?;
            for (i, d) in s.days.iter().enumerate() {
                require(
                    d.day as usize == i + 1,
                    "day",
                    "Days must be consecutive starting at one",
                )?;
                for v in [
                    d.rainfall_mm,
                    d.effective_rainfall_mm,
                    d.eto_mm,
                    d.external_supply_l,
                    d.irrigation_minutes,
                ] {
                    nonnegative(v, "forcing")?;
                }
                require(
                    d.effective_rainfall_mm <= d.rainfall_mm,
                    "effective_rainfall_mm",
                    "Effective rain exceeds gross rain",
                )?;
            }
        }
        Ok(())
    }
    pub(super) fn validate_scene(
        &self,
        binding: &SceneBinding,
        scene: &Scene,
    ) -> Result<(), Error> {
        for id in [&self.tank_instance_id, &self.catchment_instance_id]
            .into_iter()
            .chain(
                self.beds
                    .iter()
                    .flat_map(|b| [&b.instance_id, &b.medium_instance_id]),
            )
        {
            require(
                binding.entity_ids.contains(id) && scene.instances.iter().any(|i| &i.id == id),
                id,
                "Water entity missing from scene binding or instances",
            )?;
        }
        for bed in &self.beds {
            let instance = scene
                .instances
                .iter()
                .find(|i| i.id == bed.medium_instance_id)
                .unwrap();
            let asset = scene
                .assets
                .iter()
                .find(|a| {
                    a.id == instance.asset_id && a.filesystem_version == instance.asset_version
                })
                .unwrap();
            let area = asset.dimensions_xyz_m[0] * asset.dimensions_xyz_m[2];
            require(
                (area - bed.area_m2).abs() <= 1e-8,
                &bed.instance_id,
                "Demand area differs from pinned geometry",
            )?;
        }
        Ok(())
    }
    pub(super) fn run(&self) -> Result<Vec<Value>, Error> {
        let mut results = Vec::new();
        for scenario in &self.scenarios {
            let mut storage = scenario.initial_storage_l;
            let mut rows = Vec::new();
            let mut totals = [0.0; 5];
            let mut first_shortage: Option<u32> = None;
            for day in &scenario.days {
                let start = storage;
                let captured = day.rainfall_mm * self.catchment_area_m2 * self.runoff_coefficient;
                let incoming = captured + day.external_supply_l;
                nonnegative(start + incoming, "inflow")?;
                let overflow = (start + incoming - self.tank_capacity_l).max(0.0);
                storage = (start + incoming).min(self.tank_capacity_l);
                let loss = storage * self.storage_loss_fraction_per_day;
                storage -= loss;
                let mut demands = Vec::new();
                for bed in &self.beds {
                    let net = (day.eto_mm * bed.crop_coefficient - day.effective_rainfall_mm)
                        .max(0.0)
                        * bed.area_m2;
                    let gross = net / self.irrigation_efficiency;
                    let cap = bed.delivery_l_min * day.irrigation_minutes;
                    for v in [net, gross, cap] {
                        nonnegative(v, "demand")?;
                    }
                    demands.push((net, gross, gross.min(cap)));
                }
                let eligible: f64 = demands.iter().map(|d| d.2).sum();
                nonnegative(eligible, "eligible")?;
                let ratio = if eligible > 0.0 {
                    (storage / eligible).min(1.0)
                } else {
                    0.0
                };
                let mut withdrawal = 0.0;
                let mut unmet = 0.0;
                let mut beds = Vec::new();
                for (bed, (net, request, available)) in self.beds.iter().zip(demands) {
                    let delivered = available * ratio;
                    let net_delivered = delivered * self.irrigation_efficiency;
                    let shortfall = (net - net_delivered).max(0.0);
                    withdrawal += delivered;
                    unmet += shortfall;
                    beds.push(json!({"instance_id":bed.instance_id,"net_demand_l":net,
                        "gross_requested_l":request,"gross_delivered_l":delivered,"net_delivered_l":net_delivered,
                        "unmet_net_demand_l":shortfall,"delivery_limit_shortfall_l":(request-available)*self.irrigation_efficiency,
                        "storage_shortfall_l":(available-delivered)*self.irrigation_efficiency}));
                }
                storage = (storage - withdrawal).max(0.0);
                balance(start + incoming, storage + overflow + loss + withdrawal)?;
                require(
                    storage <= self.tank_capacity_l,
                    "storage",
                    "Capacity exceeded",
                )?;
                if unmet > 1e-8 && first_shortage.is_none() {
                    first_shortage = Some(day.day);
                }
                for (sum, value) in totals.iter_mut().zip([
                    captured,
                    day.external_supply_l,
                    overflow,
                    withdrawal,
                    unmet,
                ]) {
                    *sum += value;
                    nonnegative(*sum, "summary")?;
                }
                rows.push(json!({"day":day.day,"rainfall_mm":day.rainfall_mm,"start_storage_l":start,
                    "captured_l":captured,"external_supply_l":day.external_supply_l,"overflow_l":overflow,
                    "storage_loss_l":loss,"gross_irrigation_l":withdrawal,
                    "irrigation_loss_l":withdrawal*(1.0-self.irrigation_efficiency),"end_storage_l":storage,
                    "balance_residual_l":start+incoming-overflow-loss-withdrawal-storage,"beds":beds,"unmet_net_demand_l":unmet}));
            }
            results.push(json!({"id":scenario.id,"description":scenario.description,"daily":rows,
                "summary":{"days":scenario.days.len(),"first_shortage_day":first_shortage,"end_storage_l":storage,
                    "total_captured_l":totals[0],"total_external_supply_l":totals[1],"total_overflow_l":totals[2],
                    "total_gross_irrigation_l":totals[3],"total_unmet_net_demand_l":totals[4],"meets_declared_demand":first_shortage.is_none()}}));
        }
        Ok(results)
    }
}
