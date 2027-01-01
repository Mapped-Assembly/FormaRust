//! Calibrate sensors at the verified neutral pose, then sample only solver
//! observations. Force pairs are checked at bind time and complete every tick.
use super::*;

fn stable(f: &Feedback, id: &str) -> bool {
    observed(f, &format!("body:{id}:linear_speed_m_s")).is_some_and(|v| v <= 0.005)
}

#[derive(Clone, Serialize)]
pub(super) struct Bottle {
    pub part: String,
    pub location: String,
    source_n: f64,
    fork_n: f64,
    receiver_n: f64,
    lift_mm: f64,
    peak_lift_mm: f64,
    error_mm: f64,
    lost_support: bool,
    #[serde(skip)]
    pairs: [BodyContact; 3],
}

impl Bottle {
    pub fn new(f: &Feedback, b: &Bench, fork: &str, alignment: f64) -> Result<Self, Error> {
        let part = &b.settings.sample;
        for (body, expected) in [
            (part, b.origin_mm),
            (&b.intake, b.origin_mm),
            (&b.receiver, b.destination_mm),
        ] {
            if distance(point(f, body)?, expected) > alignment {
                return Err(fail("Invalid assay rack or bottle origin"));
            }
        }
        Ok(Self {
            part: part.clone(),
            location: "Intake".into(),
            source_n: 0.,
            fork_n: 0.,
            receiver_n: 0.,
            lift_mm: 0.,
            peak_lift_mm: 0.,
            error_mm: 0.,
            lost_support: false,
            pairs: [
                BodyContact::bind(f, part, &b.intake)?,
                BodyContact::bind(f, part, fork)?,
                BodyContact::bind(f, part, &b.receiver)?,
            ],
        })
    }

    pub fn observe(
        &mut self,
        f: &Feedback,
        p: &Plan,
        i: usize,
        lane: usize,
        phase: Phase,
        fork: [f64; 3],
    ) -> Result<bool, Error> {
        let b = &p.benches[i];
        let pos = point(f, &self.part)?;
        let [source, fork_contact, receiver] = &self.pairs;
        self.source_n = source.force(f)?;
        self.fork_n = fork_contact.force(f)?;
        self.receiver_n = receiver.force(f)?;
        self.lift_mm = pos[2] - b.origin_mm[2];
        self.peak_lift_mm = self.peak_lift_mm.max(self.lift_mm);
        let source = self.source_n >= p.minimum_n && self.fork_n == 0. && self.receiver_n == 0.;
        let carried = self.fork_n >= p.minimum_n
            && self.source_n == 0.
            && self.receiver_n == 0.
            && distance(pos, fork) <= p.alignment_mm;
        let seated = self.receiver_n >= p.minimum_n && self.source_n == 0. && self.fork_n == 0.;
        let raised = i == lane && matches!(phase, Lift | Carry);
        let delivered =
            i < lane || (i == lane && matches!(phase, Seat | Withdraw)) || phase.analytical();
        let mut target = if delivered || (i == lane && phase == Carry) {
            b.destination_mm
        } else {
            b.origin_mm
        };
        if raised {
            target[2] += p.travel_mm - p.clearance_mm;
        }
        self.error_mm = distance(target, pos);
        let contact = if raised {
            carried
        } else if delivered {
            seated
        } else {
            source
        };
        // Require support throughout transport and after release. A later
        // return to the destination cannot repair an unsupported interval.
        if (phase == Carry && i == lane && !carried)
            || (delivered
                && !(i == lane && phase == Seat)
                && (!seated || self.error_mm > p.alignment_mm))
        {
            self.lost_support = true;
        }
        Ok(!self.lost_support
            && contact
            && self.error_mm <= p.alignment_mm
            && stable(f, &self.part))
    }
}

#[derive(Clone, Serialize)]
pub(super) struct Meter {
    pub axis: String,
    piston: String,
    pub limit_mm: f64,
    stroke_mm: f64,
    force_n: f64,
    peak_n: f64,
    #[serde(skip)]
    contact: BodyContact,
    #[serde(skip)]
    home: f64,
}
impl Meter {
    pub fn new(f: &Feedback, pump: &Pump, head: &str, limit_mm: f64) -> Result<Self, Error> {
        Ok(Self {
            axis: pump.axis.clone(),
            piston: pump.piston.clone(),
            limit_mm,
            stroke_mm: 0.,
            force_n: 0.,
            peak_n: 0.,
            contact: BodyContact::bind(f, head, &pump.piston)?,
            home: point(f, &pump.piston)?[2],
        })
    }
    pub fn observe(&mut self, f: &Feedback, pressed: bool, minimum: f64) -> Result<bool, Error> {
        self.stroke_mm = (self.home - point(f, &self.piston)?[2]).max(0.);
        self.force_n = self.contact.force(f)?;
        self.peak_n = self.peak_n.max(self.force_n);
        let contact = if pressed {
            self.force_n >= minimum && self.stroke_mm > 0.
        } else {
            self.force_n == 0. && self.stroke_mm <= 0.01
        };
        Ok(contact && stable(f, &self.piston))
    }
    pub fn mass(&self, mg_per_mm: f64) -> u64 {
        (self.stroke_mm * mg_per_mm).round() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, at: [f64; 3]) -> Feedback {
        let mut f = Feedback {
            time_s: 0.,
            positions: Map::new(),
            observations: Map::from([
                ("contact_pairs_complete".into(), 1.),
                ("body_contact_pairs_complete".into(), 1.),
            ]),
            fault: None,
            joints: vec![],
        };
        for id in ["source", "fork", "receiver", "press"] {
            f.observations.insert(format!("body:{id}:x_mm"), 0.);
        }
        for (key, value) in ["x_mm", "y_mm", "z_mm", "linear_speed_m_s"]
            .into_iter()
            .zip([at[0], at[1], at[2], 0.])
        {
            f.observations.insert(format!("body:{id}:{key}"), value);
        }
        f
    }

    fn plan() -> Plan {
        let config: Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/projects126/lab/configuration.json"
        ))
        .unwrap();
        serde_json::from_value(config["live_assay"].clone()).unwrap()
    }

    #[test]
    fn regaining_contact_cannot_hide_a_dropped_bottle() {
        let p = plan();
        let b = &p.benches[0];
        let mut target = b.destination_mm;
        target[2] += p.travel_mm - p.clearance_mm;
        let mut f = sample(&b.settings.sample, target);
        let mut bottle = Bottle {
            part: b.settings.sample.clone(),
            location: p.carrier.clone(),
            source_n: 0.,
            fork_n: 0.,
            receiver_n: 0.,
            lift_mm: 0.,
            peak_lift_mm: 0.,
            error_mm: 0.,
            lost_support: false,
            pairs: ["source", "fork", "receiver"]
                .map(|id| BodyContact::bind(&f, &b.settings.sample, id).unwrap()),
        };
        for (force, valid) in [(0.27, true), (0., false), (0.27, false)] {
            f.observations.insert(bottle.pairs[1].key().into(), force);
            assert_eq!(bottle.observe(&f, &p, 0, 0, Carry, target).unwrap(), valid);
        }
    }

    #[test]
    fn displacement_without_contact_or_at_speed_cannot_qualify_a_meter() {
        let mut f = sample("piston", [0., 0., 10.]);
        let mut meter = Meter {
            axis: "tool".into(),
            piston: "piston".into(),
            limit_mm: 28.,
            stroke_mm: 0.,
            force_n: 0.,
            peak_n: 0.,
            contact: BodyContact::bind(&f, "piston", "press").unwrap(),
            home: 30.,
        };
        assert!(!meter.observe(&f, true, 0.01).unwrap());
        assert_eq!(meter.mass(100.), 2000);
        f.observations.insert(meter.contact.key().into(), 0.05);
        assert!(meter.observe(&f, true, 0.01).unwrap());
        f.observations
            .insert("body:piston:linear_speed_m_s".into(), 0.02);
        assert!(!meter.observe(&f, true, 0.01).unwrap());
        f.observations.remove(meter.contact.key());
        assert!(!meter.observe(&f, false, 0.01).unwrap());
    }

    #[test]
    fn a_partial_lot_cannot_mask_an_oversized_control_stroke() {
        let mut p = plan();
        let b = &mut p.benches[0];
        b.settings.control_mg = 2000;
        let mut assay = Assay::new(&p.method, &b.settings).unwrap();
        assay.pickup(1, &p.carrier).unwrap();
        assay.deliver(2, &p.carrier).unwrap();
        for t in [3, 7, 11, 15] {
            assay.fill(t, assay.request().unwrap()).unwrap();
            assay.read(t + 1).unwrap();
            assay.drain(t + 2).unwrap();
            assay.reset(t + 3).unwrap();
        }
        let mut station = Station {
            request: assay.request(),
            assay,
            correction_mm: 0.,
            settled: 13,
        };
        let mut bank = b.pumps.each_ref().map(|pump| Meter {
            axis: pump.axis.clone(),
            piston: pump.piston.clone(),
            limit_mm: 28.,
            stroke_mm: 0.,
            force_n: 0.,
            peak_n: 0.,
            contact: BodyContact::bind(&sample(&pump.piston, [0.; 3]), &pump.piston, "press")
                .unwrap(),
            home: 93.,
        });
        bank[2].stroke_mm = 21.;
        let fault = station.meter_failure(&p, &bank, Dispense, 13);
        assert_eq!(fault, Some("overdraw"));
        station.finish(&p, &bank, 19, Dispense, fault).unwrap();
        let snapshot = station.assay.snapshot();
        assert_eq!(snapshot["reason"], "overdraw");
        assert_eq!(snapshot["cell_mg"], 2000);
        assert_eq!(snapshot["stock_mg"][2], 0);
        assert_eq!(snapshot["balance_mg"], 0);
        assert!(station.assay.read(20).is_err());
    }
}
