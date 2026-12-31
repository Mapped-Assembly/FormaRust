//! Contact keys are bound against the complete tick-zero observation set.
//! Sparse later samples are permitted only with complete pair coverage.
use super::*;

#[derive(Clone)]
pub(super) struct Sensor(String);

impl Sensor {
    pub fn new(f: &Feedback, item: &str, other: &str) -> Result<Self, Error> {
        let key = contact_key(item, other).replacen("contact:", "body_contact:", 1);
        observed(f, &key).ok_or_else(invalid)?;
        Ok(Self(key))
    }
    pub fn force(&self, f: &Feedback) -> f64 {
        f.observations.get(&self.0).copied().unwrap_or_default()
    }
}

#[derive(Clone)]
struct Dock {
    intake: Sensor,
    bed: Sensor,
    location: Point,
    rise: f64,
}

#[derive(Clone)]
struct Binding {
    source: Sensor,
    end: Sensor,
    drive: Sensor,
    other: Option<Sensor>,
    dock: Option<Dock>,
    driver: String,
    start: Point,
    target: Point,
}

#[derive(Clone, Serialize)]
pub(super) struct Load {
    pub lot: String,
    pub payload: String,
    pub operator: String,
    pub drive_axis: String,
    position_mm: Point,
    source_n: f64,
    dock_n: f64,
    feed_n: f64,
    driver_n: f64,
    other_n: f64,
    support_n: f64,
    pub peak_n: f64,
    speed_m_s: f64,
    pub lost_support: bool,
    minimum_support_n: Option<f64>,
    pub at_dock: bool,
    pub delivered: bool,
    #[serde(skip)]
    pub gate: Sensor,
    #[serde(skip)]
    binding: Binding,
}

pub(super) struct Route<'a> {
    pub payload: &'a str,
    pub lot: &'a str,
    pub operator: &'a str,
    pub source: (&'a str, Point),
    pub output: (&'a str, Point),
    pub drive_axis: &'a str,
    pub driver: &'a str,
    pub inlet: Option<(&'a str, Point, &'a str, f64)>,
    pub opposing: Option<&'a str>,
}

impl Load {
    pub fn bind(
        f: &Feedback,
        tolerance_mm: f64,
        gate: &str,
        route: Route<'_>,
    ) -> Result<Self, Error> {
        let Route {
            payload,
            lot,
            operator,
            source: (source, start),
            output: (support, target),
            drive_axis,
            driver,
            inlet,
            opposing,
        } = route;
        let rack = |id: &str, expected: Point| {
            if distance(point(f, id)?, expected) > tolerance_mm {
                return Err(invalid());
            }
            Sensor::new(f, payload, id)
        };
        let pos = point(f, payload)?;
        if distance(pos, start) > tolerance_mm || distance(start, target) <= 2. * tolerance_mm {
            return Err(invalid());
        }
        let dock = if let Some((id, location, feed, rise)) = inlet {
            Some(Dock {
                bed: rack(id, location)?,
                intake: Sensor::new(f, payload, feed)?,
                location,
                rise,
            })
        } else {
            None
        };
        let binding = Binding {
            source: rack(source, start)?,
            end: rack(support, target)?,
            drive: Sensor::new(f, payload, driver)?,
            other: opposing.map(|id| Sensor::new(f, payload, id)).transpose()?,
            driver: driver.into(),
            dock,
            start,
            target,
        };
        Ok(Self {
            lot: lot.into(),
            payload: payload.into(),
            operator: operator.into(),
            drive_axis: drive_axis.into(),
            position_mm: pos,
            source_n: 0.,
            dock_n: 0.,
            feed_n: 0.,
            driver_n: 0.,
            other_n: 0.,
            support_n: 0.,
            peak_n: 0.,
            speed_m_s: 0.,
            lost_support: false,
            minimum_support_n: None,
            at_dock: false,
            delivered: false,
            gate: Sensor::new(f, payload, gate)?,
            binding,
        })
    }

    pub fn observe(
        &mut self,
        f: &Feedback,
        p: &Plan,
        step: &Step,
        i: usize,
    ) -> Result<bool, Error> {
        let b = &self.binding;
        self.position_mm = point(f, &self.payload)?;
        self.speed_m_s =
            observed(f, &format!("body:{}:linear_speed_m_s", self.payload)).ok_or_else(invalid)?;
        self.source_n = b.source.force(f);
        self.driver_n = b.drive.force(f);
        self.other_n = b.other.as_ref().map_or(0., |s| s.force(f));
        self.support_n = b.end.force(f);
        let active = i == step.lane;
        let phase = step.phase;
        let mut target = b.start;
        let min = p.minimum_n;
        let mut valid = self.source_n >= min && self.driver_n == 0. && self.support_n == 0.;
        if let Some(d) = &b.dock {
            self.dock_n = d.bed.force(f);
            self.feed_n = d.intake.force(f);
            if step.feed.contains(&i) {
                self.peak_n = self.peak_n.max(self.feed_n);
                target = d.location;
                valid = self.peak_n >= min
                    && self.source_n == 0.
                    && self.dock_n >= min
                    && self.driver_n == 0.
                    && self.support_n == 0.
                    && (phase == Feed || self.feed_n == 0.);
            } else if active && matches!(phase, Lift | Carry) {
                self.peak_n = self.peak_n.max(self.driver_n);
                target = if phase == Lift { d.location } else { b.target };
                target[2] += d.rise;
                valid = self.driver_n >= min
                    && self.dock_n == 0.
                    && self.source_n == 0.
                    && self.feed_n == 0.
                    && self.support_n == 0.
                    && distance(point(f, &b.driver)?, self.position_mm) <= p.tolerance_mm;
                if phase == Carry && !valid {
                    self.lost_support = true;
                }
            } else if self.at_dock {
                target = d.location;
                valid = self.dock_n >= min
                    && self.source_n == 0.
                    && self.feed_n == 0.
                    && self.driver_n == 0.
                    && self.support_n == 0.;
            } else {
                valid &= self.dock_n == 0. && self.feed_n == 0.;
            }
        }
        let placing = active && matches!(phase, Push | Withdraw | Reset | Seat);
        if self.delivered || placing {
            if phase == Push && active {
                self.peak_n = self.peak_n.max(self.driver_n);
            }
            target = b.target;
            valid = self.peak_n >= min
                && self.support_n >= min
                && self.source_n == 0.
                && self.dock_n == 0.
                && self.feed_n == 0.
                && (active && phase == Push || self.driver_n == 0.);
        }
        // The steel pushers act horizontally. Only a lifting fork counts
        // toward vertical support while crossing the gap between beds.
        if phase != Stage {
            let mut bearing = self.source_n + self.dock_n + self.support_n;
            if b.dock.is_some() && active && matches!(phase, Lift | Carry | Seat) {
                bearing += self.driver_n;
            }
            self.minimum_support_n =
                Some(self.minimum_support_n.map_or(bearing, |v| v.min(bearing)));
            self.lost_support |= bearing < min;
        }
        let aligned = distance(target, self.position_mm) <= p.tolerance_mm;
        // No later dwell can erase a lost delivery or an unowned contact.
        if self.other_n > 0. || (self.delivered && !(valid && aligned)) {
            self.lost_support = true;
        }
        Ok(valid && aligned && !self.lost_support && self.speed_m_s <= p.max_speed_m_s)
    }
}
