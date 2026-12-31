//! Illustrative equal-density dye mixture and seeded absorbance measurements.
//! Calibration uses only the standards, never the configured unknown value.
use super::{fail, Assay, Error, Kind, Serialize};

#[derive(Clone, Serialize)]
pub(super) struct Reading {
    tick: u64,
    revision: usize,
    step: usize,
    kind: Kind,
    target: Option<f64>,
    abs: f64,
    estimate: Option<f64>,
    passed: bool,
    ids: Vec<String>,
}

#[derive(Clone, Copy, Serialize)]
pub(super) struct Fit {
    slope: f64,
    intercept: f64,
    r2: f64,
}

fn calibration(points: &[Reading], min_r2: f64) -> Option<Fit> {
    let n = points.len() as f64;
    let mx = points.iter().map(|p| p.target.unwrap()).sum::<f64>() / n;
    let my = points.iter().map(|p| p.abs).sum::<f64>() / n;
    let (mut xx, mut xy, mut yy) = (0., 0., 0.);
    for p in points {
        let dx = p.target.unwrap() - mx;
        let dy = p.abs - my;
        xx += dx * dx;
        xy += dx * dy;
        yy += dy * dy;
    }
    let slope = xy / xx;
    let intercept = my - slope * mx;
    let r2 = xy * xy / (xx * yy);
    (slope.is_finite() && slope > 0. && intercept.is_finite() && r2.is_finite() && r2 >= min_r2)
        .then_some(Fit {
            slope,
            intercept,
            r2,
        })
}

// Preserve the historical stream. A blocked fill never uses a reading index.
fn noise(seed: u32, ordinal: usize) -> f64 {
    let mut x = seed.wrapping_add(0x9e3779b9u32.wrapping_mul(ordinal as u32 + 1));
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    (x as f64 / u32::MAX as f64 - 0.5) * 0.005
}

impl Assay {
    pub(super) fn measure(&mut self, tick: u64) -> Result<Option<&'static str>, Error> {
        let a = self.attempts.last().unwrap();
        let m = &self.method;
        let s = &m.steps[self.step];
        let mass = a.actual_mg.iter().sum::<u64>();
        let concentration = m
            .lots
            .iter()
            .zip(a.actual_mg)
            .map(|(l, q)| l.mg_l * q as f64)
            .sum::<f64>()
            / mass as f64;
        let bias = if s.kind == Kind::Qc && !self.retried("control") {
            self.settings.detector_bias
        } else {
            0.
        };
        let abs = m.response * m.path_cm * concentration
            + m.offset
            + noise(self.settings.seed, self.readings.len())
            + bias;
        let estimate = self.fit.map(|fit| (abs - fit.intercept) / fit.slope);
        if !abs.is_finite() || estimate.is_some_and(|x| !x.is_finite()) {
            return Err(fail("Invalid optical response"));
        }
        let failure = match s.kind {
            Kind::Cal => None,
            Kind::Qc => {
                let recovery = 100. * estimate.unwrap() / s.target.unwrap();
                ((recovery - 100.).abs() > m.qc_tolerance_pct).then_some("control")
            }
            Kind::Sample => {
                let range = 0.0..=m.steps[3].target.unwrap();
                (!range.contains(&estimate.unwrap())).then_some("range")
            }
        };
        self.readings.push(Reading {
            tick,
            revision: self.life.history().events.len(),
            step: self.step,
            kind: s.kind,
            target: s.target,
            abs,
            estimate,
            passed: failure.is_none(),
            ids: a.ids.clone(),
        });
        if self.step == 3 {
            self.fit = calibration(&self.readings, m.min_r2);
            if self.fit.is_none() {
                self.readings.last_mut().unwrap().passed = false;
                return Ok(Some("calibration"));
            }
        }
        if self.step == 7
            && failure.is_none()
            && !self.stats().is_some_and(|(_, rsd)| rsd <= m.max_rsd_pct)
        {
            return Ok(Some("precision"));
        }
        Ok(failure)
    }

    pub(super) fn stats(&self) -> Option<(f64, f64)> {
        let mut values = self
            .readings
            .iter()
            .filter(|r| r.kind == Kind::Sample && r.passed)
            .filter_map(|r| r.estimate);
        let readings = [values.next()?, values.next()?, values.next()?];
        let mean = readings.iter().sum::<f64>() / 3.;
        let sd = (readings.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / 2.).sqrt();
        let rsd = sd / mean * 100.;
        (mean.is_finite() && mean > 0. && rsd.is_finite()).then_some((mean, rsd))
    }
}
