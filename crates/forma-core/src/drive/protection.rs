//! Sampled speed control and local current/temperature protection.
use super::{fail, State};
use crate::Error;
use serde::Deserialize;
use serde_json::{json, Value};

/// Optional drive settings. A missing speed command selects fixed duty.
#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Maximum winding current in A.
    pub limit: f64,
    /// Source I²t threshold. None means a noninterrupting dose monitor.
    #[serde(default = "default_fuse")]
    pub fuse: Option<f64>,
    /// Feedback speed in metres per second.
    pub speed: Option<f64>,
}
fn default_fuse() -> Option<f64> {
    Some(500.)
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            limit: 40.,
            fuse: default_fuse(),
            speed: None,
        }
    }
}

/// Thermal hysteresis shared by bench and drive.
#[derive(Default, Clone, Copy)]
struct Thermal {
    hot: bool,
}
impl Thermal {
    fn update(&mut self, rise: f64) {
        if rise >= 25. {
            self.hot = true
        }
        if rise <= 20. {
            self.hot = false
        }
    }
}

/// Encoder queue, controller memory and local latches.
pub struct Controller {
    cfg: Settings,
    thermal: Thermal,
    dose: f64,
    blown: bool,
    armed: bool,
    duty: f64,
    pending: Option<(u32, f64)>,
    previous: Option<(u32, f64)>,
    last: u32,
    measured: Option<f64>,
    integral: f64,
    stale: bool,
    valid: bool,
}
impl Controller {
    /// Start with a fresh fuse and a command.
    pub fn new(cfg: Settings) -> Result<Self, Error> {
        if !(1.0..=40.).contains(&cfg.limit)
            || cfg.fuse.is_some_and(|f| !(0.001..=10000.).contains(&f))
            || cfg.speed.is_some_and(|s| !(-0.5..=0.5).contains(&s))
        {
            return Err(fail("invalid protection or speed setting"));
        }
        Ok(Self {
            cfg,
            thermal: Thermal::default(),
            dose: 0.,
            blown: false,
            armed: true,
            duty: if cfg.speed.is_some() { 0. } else { 1. },
            pending: None,
            previous: None,
            last: 0,
            measured: None,
            integral: 0.,
            stale: false,
            valid: false,
        })
    }
    /// A replacement restores continuity but never commands motion.
    pub fn replace(&mut self) -> Result<(), Error> {
        if !self.blown {
            return Err(fail("fuse still intact"));
        }
        self.blown = false;
        self.dose = 0.;
        self.armed = false;
        Ok(())
    }
    /// Require an explicit new command with healthy inputs after a latch.
    pub fn rearm(&mut self) -> Result<(), Error> {
        if self.blown || (self.cfg.speed.is_some() && !self.valid) {
            return Err(fail("cannot rearm"));
        }
        self.armed = true;
        self.stale = false;
        self.integral = 0.;
        if self.cfg.speed.is_some() {
            self.duty = 0.;
        }
        Ok(())
    }
    /// Change the speed request without clearing any safety latch.
    pub fn set_speed(&mut self, s: f64) -> Result<(), Error> {
        if self.cfg.speed.is_none() || !(-0.5..=0.5).contains(&s) {
            return Err(fail("invalid speed request"));
        }
        self.cfg.speed = Some(s);
        Ok(())
    }
    /// Receive only a wired quantized position sample, delayed one period.
    pub fn sample(&mut self, ms: u32, position: Option<f64>) {
        let delivered = self.pending.take();
        self.pending = position.map(|p| (ms, p));
        if let Some((t, x)) = delivered {
            if let Some((pt, px)) = self.previous {
                if t == pt + 5 {
                    self.measured = Some((x - px) / 0.005);
                    self.last = t;
                }
            }
            self.previous = Some((t, x));
        }
        self.valid = self.measured.is_some() && ms - self.last < 15;
        if let Some(target) = self.cfg.speed {
            if ms >= 15 && !self.valid {
                self.stale = true;
                self.armed = false
            }
            if self.valid && self.armed {
                let error = target - self.measured.unwrap();
                let u = error + self.integral;
                self.duty = u.clamp(0., 1.);
                if (u < 1. || error < 0.) && (u > 0. || error > 0.) {
                    self.integral += 5. * error * 0.005
                }
            }
        }
    }
    /// Duty and winding limit for the next solve.
    pub fn output(&self, connected: bool) -> (f64, f64) {
        let enabled = connected && self.armed && !self.blown;
        (
            if enabled { self.duty } else { 0. },
            self.cfg.limit * if self.thermal.hot { 0.5 } else { 1. },
        )
    }
    /// Only accepted electrical observations advance the series fuse.
    pub fn accept(&mut self, s: State, dt: f64) -> Option<&'static str> {
        self.dose += dt * s.bus * s.bus;
        let prior = self.thermal.hot;
        self.thermal.update(s.rise);
        if !self.blown && self.cfg.fuse.is_some_and(|v| self.dose >= v) {
            self.blown = true;
            self.armed = false;
            return Some("source_i2t");
        }
        if prior != self.thermal.hot {
            return Some(if prior { "cooled" } else { "derated" });
        }
        None
    }
    /// Snapshot of observations and protection state.
    pub fn report(&self) -> Value {
        json!({"dose":self.dose,"blown":self.blown,"armed":self.armed,"stale":self.stale,"valid":self.valid,"speed":self.measured,"derated":self.thermal.hot})
    }
}

/// Independent regulated-current test input. Each pair is (amperes, milliseconds).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bench {
    cooling: f64,
    active: bool,
    segments: Vec<(f64, u32)>,
}
impl Bench {
    /// Integrate the lumped winding at 1 ms with implicit midpoint heat exchange.
    pub fn run(self) -> Result<Value, Error> {
        if !(0.1..=10.).contains(&self.cooling)
            || self.segments.is_empty()
            || self.segments.len() > 256
        {
            return Err(fail("invalid thermal bench"));
        }
        let mut thermal = Thermal::default();
        let (mut rise, mut heat, mut loss, mut tick) = (0., 0., 0., 0u32);
        let mut events = vec![];
        let mut samples = vec![];
        for (command, ms) in self.segments {
            if !(0.0..=10.).contains(&command) || ms == 0 || ms > 600000 - tick {
                return Err(fail("invalid bench segment"));
            }
            for _ in 0..ms {
                let i = command.min(if self.active && thermal.hot { 5. } else { 10. });
                let watts = 0.4 * i * i;
                let k = self.cooling - 0.00393 * watts;
                let delta = (watts - k * rise) / (100000. + k / 2.);
                let mid = rise + delta / 2.;
                heat += 0.001 * watts * (1. + 0.00393 * mid);
                loss += 0.001 * self.cooling * mid;
                rise += delta;
                tick += 1;
                let prev = thermal.hot;
                thermal.update(rise);
                if prev != thermal.hot {
                    events.push(json!({"ms":tick,"hot":thermal.hot,"rise":rise}))
                }
                if tick % 100 == 0 {
                    samples.push(json!({"ms":tick,"amps":i,"rise":rise,"heat":heat,"loss":loss}))
                }
            }
        }
        Ok(json!({"rise":rise,"heat":heat,"loss":loss,"events":events,"samples":samples}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_samples_cannot_rearm() {
        let mut c = Controller::new(Settings {
            speed: Some(0.35),
            ..Settings::default()
        })
        .unwrap();
        for t in [0, 5, 10] {
            c.sample(t, Some(0.));
        }
        assert!(c.output(true).0 > 0.);
        for t in [15, 20, 25] {
            c.sample(t, None);
        }
        assert_eq!(c.output(true).0, 0.);
        assert!(c.rearm().is_err());
        for t in [30, 35, 40] {
            c.sample(t, Some(0.));
        }
        assert_eq!(c.output(true).0, 0.);
        c.rearm().unwrap();
        c.sample(45, Some(0.));
        assert!(c.output(true).0 > 0.);
    }

    #[test]
    fn protection_latches_have_distinct_resets() {
        let mut c = Controller::new(Settings::default()).unwrap();
        assert!(c.replace().is_err());
        let mut s = State {
            rise: 25.,
            ..State::default()
        };
        assert_eq!(c.accept(s, 0.0001), Some("derated"));
        s.rise = 22.;
        c.accept(s, 0.0001);
        assert_eq!(c.output(true).1, 20.);
        s.rise = 20.;
        assert_eq!(c.accept(s, 0.0001), Some("cooled"));
        assert_eq!(c.output(true).1, 40.);
        s.bus = 40.;
        for _ in 0..3200 {
            c.accept(s, 0.0001);
        }
        assert!(c.rearm().is_err());
        c.replace().unwrap();
        assert_eq!(c.output(true).0, 0.);
        c.rearm().unwrap();
        assert_eq!(c.output(true).0, 1.);
    }
}
