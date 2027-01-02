//! Back along the measured delivery path and park at the original loading dock.
//! The same passive chassis is controlled through its wheel and steering drives.
use super::{body, fail, measured_tick, Dwell, Error, Feedback, Map, Spec, Vehicle, DWELL_MS};
use serde_json::{json, Value};

#[derive(Clone, Default)]
pub(super) struct Reverse {
    start_y: Option<f64>,
    docking_tick: Option<u32>,
    peak_yaw: f64,
    peak_steer: f64,
    peak_error: f64,
    minimum_wheel: f64,
    parked: Dwell,
}

// Use the same approach acceleration as the loaded truck. Taper the last
// few millimeters with position feedback to avoid overshoot at the dock.
fn speed(remaining: f64, limit: f64, acceleration: f64, elapsed: u32) -> f64 {
    let approach = limit
        .min(acceleration * elapsed as f64 / 1000.)
        .min((2. * 780. * remaining.max(0.)).sqrt())
        .min(6. * remaining);
    if approach <= 0.5 {
        0.
    } else {
        -approach
    }
}

impl Reverse {
    pub(super) fn parking(&self) -> bool {
        self.docking_tick.is_some()
    }

    pub(super) fn step(
        &mut self,
        s: &Spec,
        v: &Vehicle,
        f: &Feedback,
        controls: &mut Map,
        elapsed: u32,
        home: (f64, f64),
    ) -> Result<Option<Value>, Error> {
        let route = s
            .delivery
            .as_ref()
            .ok_or_else(|| fail("Missing return route"))?;
        let t = measured_tick(f.time_s, 0);
        let distance = v.y - home.1;
        let reversed = *self.start_y.get_or_insert(v.y) - v.y;
        let yaw_deg = v.yaw.to_degrees();
        let (angle, error) = route.track(home.0, v, distance, true);
        self.peak_error = self.peak_error.max(error.abs());
        self.peak_yaw = self.peak_yaw.max(yaw_deg.abs());
        // Keep the near edge of the empty deck clear while backing away from
        // the receiving beds. Any new deck contact invalidates the empty run.
        let edge_loss = route.target_x_mm - v.x + s.rear_mm * v.yaw.sin().abs();
        let deck = format!("geom:{}:normal_force_n", s.deck);
        if !v.grounded || f.observations.get(&deck) != Some(&0.) {
            return Err(fail(
                "Reverse requires road contact and an empty, clear deck",
            ));
        }
        if (route.target_y_mm - v.y <= 2. * s.rear_mm && edge_loss > 3.)
            || error.abs() > 45.
            || distance < -1.
        {
            return Err(fail("Truck missed the reverse route"));
        }
        if elapsed > 15000 || (elapsed > 1400 && reversed < 60.) {
            return Err(fail("Truck failed to reverse into the loading dock"));
        }
        let target = if distance < 1. { 0. } else { angle };
        let mut both = f64::INFINITY;
        let mut steer = 0.0_f64;
        for id in route.steering.values() {
            let command = controls.get_mut(id).unwrap();
            *command += (target - *command).clamp(-0.2, 0.2);
            both = both.min(f.positions[id].abs());
            steer = steer.max(f.positions[id].abs());
        }
        self.peak_steer = self.peak_steer.max(both);
        let velocity = speed(distance, s.speed_mm_s, s.acceleration_mm_s2, elapsed);
        let mut slowest = f64::NEG_INFINITY;
        let mut wheel_speed = 0.0_f64;
        for id in &s.wheels {
            controls.insert(id.clone(), velocity / s.wheel_radius_mm);
            slowest = slowest.max(f.positions[id]);
            wheel_speed = wheel_speed.max(f.positions[id].abs());
        }
        // The largest signed rate must be negative in a single common
        // sample. A spinning wheel alone cannot establish reverse motion.
        self.minimum_wheel = self.minimum_wheel.min(slowest);
        if distance <= route.straight_mm {
            if self.minimum_wheel >= -0.1 || self.peak_steer < 8. || self.peak_yaw < 5. {
                return Err(fail("Unconfirmed reverse motion or steering"));
            }
            self.docking_tick.get_or_insert(t);
        }
        let stopped = self.parking()
            && reversed >= s.travel_mm - 12.
            && distance.abs() < 1.
            && (v.x - home.0).abs() < 1.5
            && yaw_deg.abs() <= 0.1
            && steer <= 1.
            && velocity == 0.
            && wheel_speed < 0.05
            && v.speed < 1.
            && body(f, &s.truck, "angular_speed_rad_s")? < 0.001;
        if !self.parked.ready(t, stopped) {
            return Ok(None);
        }
        Ok(Some(json!({
            "tick": t, "docking_tick": self.docking_tick, "dwell_ms": DWELL_MS,
            "x_mm": v.x, "y_mm": v.y, "yaw_deg": yaw_deg, "speed_mm_s": v.speed,
            "steer_deg": steer, "peak_yaw_deg": self.peak_yaw, "peak_steer_deg": self.peak_steer,
            "reverse_mm": reversed, "minimum_wheel_rad_s": self.minimum_wheel,
            "wheel_speed_rad_s": wheel_speed, "max_track_error_mm": self.peak_error,
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::speed;

    #[test]
    fn backs_up_with_feedback_and_does_not_drive_through_the_dock() {
        let command = |remaining, elapsed| speed(remaining, 650., 850., elapsed);
        assert_eq!(command(5400., 100), -85.);
        assert_eq!(command(4000., 1000), -650.);
        assert_eq!(command(1., 9000), -6.);
        assert_eq!(command(0.05, 9000), 0.);
        assert_eq!(command(-1., 9000), 0.);
    }
}
