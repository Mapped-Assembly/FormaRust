//! Full-duty permanent-magnet drive with a passive freewheel diode.
//! SI throughout. Mechanical trial steps must all start at the same accepted state.
pub mod protection;
use crate::Error;
use serde::Deserialize;
use serde_json::{json, Value};

/// Reduced drive parameters. The gear ratio is motor turns per drum turn.
#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct Drive {
    /// Payload in kg.
    pub mass: f64,
    /// Reduction ratio.
    pub ratio: f64,
    /// Source resistance in ohms.
    pub resistance: f64,
    /// Hold the winding cold and omit transmission drag for characterization.
    pub isothermal: bool,
}
/// Last accepted state, including cumulative energy accounts.
#[derive(Default, Clone, Copy)]
pub struct State {
    i: f64,
    bus: f64,
    duty: f64,
    reaction: f64,
    stop_work: f64,
    v: f64,
    h: f64,
    rise: f64,
    work: f64,
    losses: f64,
    shaft: f64,
    tension: f64,
    residual: f64,
    electrical: f64,
    mechanical: f64,
}
fn fail(reason: &str) -> Error {
    Error::new("DRIVE", "coupling", reason)
}

impl Drive {
    /// Motor radians per metre of lift and reflected mass in kg.
    pub fn transmission(self) -> Result<(f64, f64), Error> {
        if !(0.1..=1000.).contains(&self.mass)
            || !(1.0..=100.).contains(&self.ratio)
            || !(0.01..=10.).contains(&self.resistance)
        {
            return Err(fail("unsupported SI parameters"));
        }
        let n = self.ratio / 0.05;
        Ok((n, 0.002 * n * n))
    }
    /// Solve a single implicit midpoint step. Retry on scratch data only.
    /// The callback takes motor torque and returns payload position and velocity.
    pub fn step(
        self,
        old: State,
        dt: f64,
        live: bool,
        trial: impl FnMut(f64) -> Result<(f64, f64), Error>,
    ) -> Result<State, Error> {
        self.controlled(
            old,
            dt,
            (if live { 1. } else { 0. }, f64::INFINITY),
            false,
            trial,
        )
    }
    /// Encoder output in metres after quantizing the shaft angle.
    pub fn encoder(s: State, gear: f64) -> f64 {
        let scale = gear * 4096. / std::f64::consts::TAU;
        (s.h * scale).round() / scale
    }
    /// Solve a buck-fed motor with a local current clamp and optional shaft lock.
    pub fn controlled(
        self,
        old: State,
        dt: f64,
        command: (f64, f64),
        locked: bool,
        mut trial: impl FnMut(f64) -> Result<(f64, f64), Error>,
    ) -> Result<State, Error> {
        let (mut duty, limit) = command;
        if !(0.0..=1.).contains(&duty) || limit.is_nan() || limit <= 0. {
            return Err(fail("invalid drive command"));
        }
        let (n, armature) = self.transmission()?;
        if !(1e-6..=1e-4).contains(&dt) {
            return Err(fail("unsupported step"));
        }

        let drag = if self.isothermal { 0. } else { 0.0004 };
        let mut guess = old;
        for _ in 0..12 {
            let w = n * (old.v + guess.v) / 2.;
            let temp = (old.rise + guess.rise) / 2.;
            let r = 0.4 * (1. + 0.00393 * temp);
            duty = command.0;
            let source = 24. * duty;
            let rs = self.resistance * duty * duty;
            let di = dt * (source - 0.1 * w - (rs + r) * old.i) / (0.012 + dt * (rs + r) / 2.);
            let mut i = if duty == 0. && old.i == 0. {
                0.
            } else {
                (old.i + di).max(0.)
            };
            if i > limit && duty > 0. {
                // Invert the averaged buck voltage at the requested endpoint.
                let m = (old.i + limit) / 2.;
                let need = 0.012 * (limit - old.i) / dt + r * m + 0.1 * w;
                if need <= 0. {
                    duty = 0.;
                    i = (old.i + dt * (-0.1 * w - r * old.i) / (0.012 + dt * r / 2.)).max(0.);
                } else {
                    duty =
                        2. * need / (24. + (576. - 4. * self.resistance * m * need).max(0.).sqrt());
                    i = limit;
                }
            }
            let mid = (old.i + i) / 2.;
            let bus = duty * mid;
            let torque = 0.1 * mid - drag * w;
            let (h, v) = trial(torque)?;
            let heat = r * mid * mid;
            let cooling = if self.isothermal { heat } else { 0.8 * temp };
            let rise = old.rise + dt * (heat - cooling) / 100.;
            if ![h, v, i, rise].iter().all(|x| x.is_finite()) {
                return Err(fail("nonfinite trial"));
            }
            let residual = (guess.v - v).abs().max((guess.rise - rise).abs());
            guess.v = v;
            guess.rise = rise;
            if residual > 1e-12 {
                continue;
            }
            let acceleration = (v - old.v) / dt;
            let reaction = if locked {
                (armature + self.mass) * acceleration + self.mass * 9.81 - torque * n
            } else {
                0.
            };
            let tension = torque * n + reaction - armature * acceleration;
            if (tension - self.mass * (9.81 + acceleration)).abs() > 0.1 {
                return Err(fail("force balance mismatch"));
            }
            if tension <= 0. {
                return Err(fail("taut reduction lost tension"));
            }
            let shaft = old.shaft + torque * n * (h - old.h);
            let work = old.work + dt * 24. * bus;
            let losses = old.losses + dt * (self.resistance * bus * bus + cooling + drag * w * w);
            let mechanical_store = self.mass * 9.81 * h + (armature + self.mass) * v * v / 2.;
            let stop_work = old.stop_work + reaction * (h - old.h);
            let mechanical = shaft + stop_work - mechanical_store;
            let electrical = work - losses - 100. * rise - 0.006 * i * i - shaft;
            let budget = 0.001_f64.max(0.01 * work.abs());
            if ![tension, mechanical, electrical, work, losses]
                .iter()
                .all(|x| x.is_finite())
                || mechanical.abs() > 0.001_f64.max(0.01 * shaft.abs())
                || electrical.abs() > budget
                || (mechanical + electrical).abs() > budget
            {
                return Err(fail("port energy imbalance"));
            }
            return Ok(State {
                i,
                bus,
                duty,
                reaction,
                stop_work,
                v,
                h,
                rise,
                work,
                losses,
                shaft,
                tension,
                residual,
                electrical,
                mechanical,
            });
        }
        Err(fail("coupling failed to converge"))
    }
    /// Reject motion outside the verified upper stroke before committing a tick.
    pub fn check_stroke(s: State, upper: f64) -> Result<(), Error> {
        if s.h > upper || s.h < -0.1 {
            return Err(fail("travel limit exceeded"));
        }
        Ok(())
    }
    /// Signed measurements from the accepted endpoints, with an independent energy ledger.
    pub fn observe(self, s: State, live: bool) -> Result<Value, Error> {
        let (n, j) = self.transmission()?;
        let supply = if live { s.duty * s.i } else { 0. };
        Ok(
            json!({"amps":s.i,"source_amps":supply,"volts":24.-self.resistance*supply,
            "velocity":s.v,"speed_rad_s":n*s.v,"height":s.h,"rise":s.rise,
            "work":s.work,"losses":s.losses-s.stop_work,"reaction_n":s.reaction,"stop_work_j":s.stop_work,"duty":s.duty,"mean_bus":s.bus,"shaft_j":s.shaft,"tension_n":s.tension,
            "stored":0.006*s.i*s.i+(j+self.mass)*s.v*s.v/2.+self.mass*9.81*s.h+100.*s.rise,
            "residual":s.residual,"electrical_error_j":s.electrical,"mechanical_error_j":s.mechanical}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_bad_feedback_before_acceptance() {
        let d = Drive {
            mass: 20.,
            ratio: 20.,
            resistance: 0.2,
            isothermal: false,
        };
        let mut flip = false;
        let result = d.step(State::default(), 0.0001, true, |_| {
            flip = !flip;
            Ok((0., if flip { 1. } else { 0. }))
        });
        assert!(matches!(result,Err(e) if e.message.contains("converge")));
        assert!(d
            .step(State::default(), 0.0001, true, |_| Ok((0., f64::NAN)))
            .is_err());
        assert!(d
            .step(State::default(), 0.0001, true, |_| Ok((1., 1.)))
            .is_err());
    }
}
