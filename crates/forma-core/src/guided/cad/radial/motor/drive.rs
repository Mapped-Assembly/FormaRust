//! Six-step bridge with three star-connected phases and ideal freewheel diodes.
//! Rotor angle and velocity are measured inputs from the physics engine.
use std::f64::consts::{PI, TAU};

/// Electrical cycles per mechanical revolution.
pub const POLE_PAIRS: usize = 8;
/// Fixed step shared with the free rotor hinge (seconds).
pub const DT: f64 = 0.00002;
const R: f64 = 2.83;
const L: f64 = 0.00115;
const K: f64 = 0.0475;
const VISCOUS: f64 = K * 0.106 / (4730. * TAU / 60.);
const SWITCH: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 2, 0],
    [1, 0, 2],
    [2, 0, 1],
    [2, 1, 0],
];
const WINDOW: usize = 500;

/// A 10 ms sliding window for speed, bus current, developed torque and brake power.
#[derive(Clone)]
pub struct Drive {
    current: [f64; 3],
    history: [[f64; 4]; WINDOW],
    sum: [f64; 4],
    count: usize,
    sector: usize,
    mask: u8,
    brake: f64,
    peak: f64,
}
impl Default for Drive {
    fn default() -> Self {
        Self {
            current: [0.; 3],
            history: [[0.; 4]; WINDOW],
            sum: [0.; 4],
            count: 0,
            sector: 0,
            mask: 0,
            brake: 0.,
            peak: 0.,
        }
    }
}

fn field(a: f64) -> (usize, [f64; 3]) {
    let step = (a * POLE_PAIRS as f64).rem_euclid(TAU) * 3. / PI;
    let s = (step as usize).min(5);
    let v = 1. - 2. * (step - s as f64);
    (
        s,
        match s {
            0 => [1., -1., v],
            1 => [1., -v, -1.],
            2 => [v, 1., -1.],
            3 => [-1., 1., -v],
            4 => [-1., v, 1.],
            _ => [-v, -1., 1.],
        },
    )
}

impl Drive {
    /// Integrate one electrical step, returning net shaft torque in N m.
    /// A zero bus shorts the phases. Load is an opposing brake, including at rest.
    pub fn step(
        &mut self,
        angle: f64,
        omega: f64,
        bus: f64,
        load_mnm: f64,
        inertia: f64,
    ) -> Result<f64, String> {
        if !angle.is_finite()
            || !omega.is_finite()
            || omega.abs() > 10000. * TAU / 60.
            || !(0.0..=24.).contains(&bus)
            || !(0.0..=420.).contains(&load_mnm)
            || !(1e-7..=0.001).contains(&inertia)
        {
            return Err("Invalid motor input or overspeed".into());
        }
        let (sector, shape) = field(angle);
        let [hi, lo, free] = SWITCH[sector];
        self.sector = sector;
        self.mask |= 1 << sector;
        let emf = shape.map(|v| 0.5 * K * v * omega);
        let decay = (-DT * R / L).exp();
        let gain = 2. * (1. - decay) / R;
        // With an isolated neutral, solve for the open terminal voltage that
        // makes its next current zero. Clipping activates the appropriate diode.
        let floating =
            (bus + 2. * emf[free] - emf[hi] - emf[lo] - 3. * self.current[free] * decay / gain)
                / 2.;
        let mut terminals = [0.; 3];
        terminals[hi] = bus;
        terminals[free] = floating.clamp(0., bus);
        let neutral = (terminals.iter().sum::<f64>() - emf.iter().sum::<f64>()) / 3.;
        let mut torque = 0.;
        let mut watts = 0.;
        for i in 0..3 {
            let old = self.current[i];
            let equilibrium = 2. * (terminals[i] - emf[i] - neutral) / R;
            self.current[i] = decay * old + (terminals[i] - emf[i] - neutral) * gain;
            let mean = equilibrium + (old - equilibrium) * (1. - decay) * L / (R * DT);
            torque += K * shape[i] * mean / 2.;
            watts += terminals[i] * mean;
            self.peak = self.peak.max(self.current[i].abs());
        }
        if self.current.iter().sum::<f64>().abs() > 1e-9 || !torque.is_finite() {
            return Err("Invalid star current balance".into());
        }
        let available = torque - VISCOUS * omega;
        let limit = load_mnm * 0.001;
        // Stop exactly at zero when static brake torque can hold the shaft.
        self.brake = (omega * inertia / DT + available).clamp(-limit, limit);
        let row = [
            omega * 30. / PI,
            if bus > 0. { watts / bus } else { 0. },
            torque * 1000.,
            self.brake * omega,
        ];
        let k = self.count % WINDOW;
        for (i, v) in row.iter().enumerate() {
            self.sum[i] += v - self.history[k][i];
        }
        self.history[k] = row;
        self.count += 1;
        Ok(available - self.brake)
    }

    /// Fixed numeric telemetry packet. No JSON crosses the per-step boundary.
    pub fn readings(&self) -> Vec<f64> {
        let n = self.count.clamp(1, WINDOW) as f64;
        let mut values = self.sum.map(|v| v / n).to_vec();
        values.extend(self.current);
        values.extend([
            self.sector as f64,
            self.mask as f64,
            self.count as f64,
            self.peak,
            self.brake * 1000.,
        ]);
        values
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stall_and_phases() {
        for (s, &[h, l, f]) in SWITCH.iter().enumerate() {
            let mut drive = Drive::default();
            let a = (s as f64 + 0.5) * PI / 24.;
            for _ in 0..500 {
                assert_eq!(drive.step(a, 0., 24., 420., 1.35e-5).unwrap(), 0.);
            }
            let d = drive.readings();
            assert!((d[11] - 1000. * 24. * K / R).abs() < 1e-5);
            assert!(d[4 + h] > 8.47 && d[4 + l] < -8.47 && d[4 + f].abs() < 1e-8);
        }
    }
    #[test]
    fn load_and_recovery() {
        let mut drive = Drive::default();
        let (mut w, mut a) = (0., 0.);
        for (load, expected) in [(0., 4730.), (69.6, 3480.), (420., 0.), (0., 4730.)] {
            for _ in 0..15000 {
                let tau = drive.step(a, w, 24., load, 1.35e-5).unwrap();
                w += DT * tau / 1.35e-5;
                a += DT * w;
            }
            assert!((drive.readings()[0] - expected).abs() < 120.);
        }
        assert_eq!(drive.mask, 63);
        assert!(drive.step(a, w, 25., 0., 1.35e-5).is_err());
        assert!(drive.step(a, f64::NAN, 24., 0., 1.35e-5).is_err());
    }
}
