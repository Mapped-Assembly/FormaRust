//! Lateral proof load on the preloaded blank in the twin-stop fixture.
use super::{angle_deg, contact, distance, point};
use crate::observation::Observation;
use serde::Deserialize;
use serde_json::{json, Value};

/// Fixed cable geometry and limits from the locator load protocol.
#[derive(Clone, Deserialize)]
pub(super) struct Load {
    pub(super) pull_tcp_scene_m: [f64; 3],
    pub(super) dwell_s: f64,
    pub(super) max_interval_s: f64,
    guide_mjcf_m: [f64; 3],
    slack_length_m: f64,
    stiffness_n_m: f64,
    load_x_n: [f64; 2],
    pub(super) max_x_error_m: f64,
    max_height_error_m: f64,
    max_angle_deg: f64,
    min_jaw_contact_n: f64,
    min_land_support_n: f64,
    min_deck_support_n: f64,
}

/// Pinned assembly and material parameters that the engine must establish.
pub(crate) struct Calibration {
    pub(crate) stops: Vec<String>,
    pub(crate) guide: [f64; 3],
    pub(crate) slack: f64,
    pub(crate) stiffness: f64,
}

pub(crate) fn calibration() -> Result<Calibration, &'static str> {
    let spec: Load = serde_json::from_str(super::LOAD).map_err(|_| "Invalid locator protocol")?;
    let order: super::Order =
        serde_json::from_str(super::ORDER).map_err(|_| "Invalid locator order")?;
    Ok(Calibration {
        stops: order.stops.into_keys().collect(),
        guide: spec.guide_mjcf_m,
        slack: spec.slack_length_m,
        stiffness: spec.stiffness_n_m,
    })
}

struct Reading {
    x_displacement_m: f64,
    x_error_m: f64,
    height_error_m: f64,
    angle_deg: f64,
    load_x_n: f64,
    land_support_n: f64,
    jaw_contact_n: f64,
    deck_support_n: f64,
}

impl Load {
    /// Project the ideal spring tension along X using measured cable endpoints.
    fn reading(
        &self,
        obs: &Observation,
        origin: [f64; 3],
        stop: Option<&str>,
    ) -> Result<Reading, &'static str> {
        let blank = point(obs, "blank")?;
        let tcp = obs.tcp_scene_m.ok_or("Missing cable endpoint")?;
        let [x, y, z] = self.guide_mjcf_m;
        let guide = [x, z, -y];
        let segment = distance(blank, guide);
        let length = segment + distance(tcp, guide);
        if !length.is_finite() || segment == 0.0 {
            return Err("Invalid cable geometry");
        }
        let tension = (length - self.slack_length_m).max(0.0) * self.stiffness_n_m;
        let load_x_n = tension * (x - blank[0]) / segment;
        if !load_x_n.is_finite() {
            return Err("Invalid projected load");
        }
        let (jaw_contact_n, deck_support_n) = match stop {
            Some(id) => (
                contact(obs, "spacer", &format!("{id}_jaw"))?,
                contact(obs, "bed_deck", &format!("{id}_key"))?,
            ),
            None => (0.0, 0.0),
        };
        Ok(Reading {
            x_displacement_m: blank[0] - origin[0],
            x_error_m: (blank[0] - point(obs, "bed")?[0]).abs(),
            height_error_m: (blank[1] - origin[1]).abs(),
            angle_deg: angle_deg(obs, "blank")?,
            load_x_n,
            land_support_n: contact(obs, "land", "spacer")?,
            jaw_contact_n,
            deck_support_n,
        })
    }
}

/// Include the pull endpoint and every sample of the subsequent stationary hold.
pub(super) fn assess(
    spec: &Load,
    baseline: &Observation,
    samples: &[&Observation],
    stop: Option<&str>,
) -> Result<Value, &'static str> {
    let first = samples.first().ok_or("Missing pull endpoint")?;
    let last = samples.last().ok_or("Missing hold endpoint")?;
    if first.time_s <= baseline.time_s || (last.time_s - first.time_s - spec.dwell_s).abs() > 1e-8 {
        return Err("Incomplete load interval");
    }
    if samples.windows(2).any(|pair| {
        let dt = pair[1].time_s - pair[0].time_s;
        !(dt > 0.0 && dt <= spec.max_interval_s)
    }) {
        return Err("Missing or repeated load sample");
    }
    let origin = point(baseline, "blank")?;
    let initial = spec.reading(baseline, origin, stop)?;
    if initial.load_x_n != 0.0
        || initial.x_error_m > 0.0001
        || initial.land_support_n < spec.min_land_support_n
    {
        return Err("Invalid unloaded reference");
    }
    let rows = samples
        .iter()
        .map(|s| spec.reading(s, origin, stop))
        .collect::<Result<Vec<_>, _>>()?;
    let range = |metric: fn(&Reading) -> f64| {
        rows.iter()
            .map(metric)
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], v| {
                [lo.min(v), hi.max(v)]
            })
    };
    let x = range(|r| r.x_error_m);
    let height = range(|r| r.height_error_m);
    let angle = range(|r| r.angle_deg);
    let load = range(|r| r.load_x_n);
    let jaw = range(|r| r.jaw_contact_n);
    let land = range(|r| r.land_support_n);
    let deck = range(|r| r.deck_support_n);
    let overtravel = x[1] > spec.max_x_error_m;
    let violations: Vec<_> = [
        ("x_error_m", overtravel),
        ("height_error_m", height[1] > spec.max_height_error_m),
        ("angle_deg", angle[1] > spec.max_angle_deg),
        ("jaw_contact_n", jaw[0] < spec.min_jaw_contact_n),
        ("land_support_n", land[0] < spec.min_land_support_n),
        ("deck_support_n", deck[0] < spec.min_deck_support_n),
    ]
    .into_iter()
    .filter_map(|(name, violated)| violated.then_some(name))
    .collect();
    let in_band = spec.load_x_n[0] <= load[0] && load[1] <= spec.load_x_n[1];
    // A blank can travel far enough to unload the spring. Its excess travel still fails.
    let status = if overtravel || (in_band && !violations.is_empty()) {
        "failed"
    } else if in_band {
        "passed"
    } else {
        "inconclusive"
    };
    Ok(json!({
        "status": status, "start": baseline.identity, "end": last.identity,
        "loaded_stop": stop, "samples": samples.len(), "load_in_band": in_band,
        "violations": violations,
        "ranges": {
            "time_s": [first.time_s, last.time_s],
            "x_displacement_m": range(|r| r.x_displacement_m),
            "x_error_m": x, "height_error_m": height, "angle_deg": angle,
            "load_x_n": load, "land_support_n": land, "jaw_contact_n": jaw, "deck_support_n": deck,
        }
    }))
}
