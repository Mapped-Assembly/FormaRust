//! A jam requires simultaneous drive and obstruction throughout the dwell.
//! Each controller supplies its own stall predicate and force floor.
/// Keep the observed start tick independently of the sample count for audit.
#[derive(Clone, Default)]
pub(super) struct Window {
    pub(super) first: Option<u64>,
    pub(super) samples: u64,
}

impl Window {
    pub(super) fn observe(&mut self, tick: u64, qualifies: bool) {
        if !qualifies {
            *self = Self::default();
        } else {
            if self.first.is_none_or(|first| first + self.samples != tick) {
                self.first = Some(tick);
                self.samples = 0;
            }
            self.samples += 1;
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct RecoveryPolicy {
    /// Both forces must be positive even when the machine has no calibrated floor.
    pub(super) minimum_n: f64,
    /// The initial reading plus the number of elapsed solver intervals.
    pub(super) required_samples: u64,
}

impl RecoveryPolicy {
    /// Track one payload and one obstruction. Only the current window counts.
    pub(super) fn observe(
        self,
        window: &mut Window,
        tick: u64,
        stalled: bool,
        drive_n: f64,
        stop_n: f64,
    ) -> bool {
        let loaded = |n: f64| n > 0. && n >= self.minimum_n;
        window.observe(tick, stalled && loaded(drive_n) && loaded(stop_n));
        window.samples >= self.required_samples
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stall_force_and_tick_continuity_are_all_required() {
        let policy = RecoveryPolicy {
            minimum_n: 30.,
            required_samples: 2,
        };
        let mut window = Window::default();
        for (tick, stalled, drive, stop) in [
            (1, true, 30., 30.),
            (2, true, 29., 30.),
            (3, true, 30., 30.),
            (4, true, 30., 29.),
            (5, true, 30., 30.),
            (6, false, 30., 30.),
            (7, true, 30., 30.),
            (9, true, 30., 30.),
        ] {
            assert!(!policy.observe(&mut window, tick, stalled, drive, stop));
        }
        assert!(policy.observe(&mut window, 10, true, 30., 30.));
        assert_eq!(window.first, Some(9));
    }
}
