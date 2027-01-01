//! Evidence at the boundary between a measured dock lane and factory inventory.
use super::{contact_key, fail, Action, Contacts, Error, Feedback, Map};
use crate::{
    execution::{observed, Completion, Execution},
    factory::Transfer,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contract {
    pusher: String,
    slide: String,
    barrier_geom: String,
    target_mm: f64,
    rate_mm_s: f64,
    completion: Completion,
}

/// The binding checks the free box, fixed bed and slide in the compiled model.
/// Keep only observation keys and the current attempt's measured drive force.
#[derive(Clone)]
pub(in crate::execution) struct Dock {
    entity: String,
    payload_x: String,
    pusher_x: String,
    participants: [String; 3],
    push: String,
    support: String,
    minimum_support_n: f64,
    minimum_dwell_s: f64,
    peak_push_n: f64,
}

impl Dock {
    pub(super) fn bind(
        pin: &Contract,
        spec: &Contacts,
        job: &str,
        action: &Action,
        targets: &Map,
        initial: &Feedback,
    ) -> Result<Self, Error> {
        let payload_x = format!("body:{}:x_mm", spec.payload);
        let pusher_x = format!("body:{}:x_mm", pin.pusher);
        if job != action.action_id
            || action.completion != pin.completion
            || targets.len() != 1
            || targets.get(&pin.slide) != Some(&pin.target_mm)
            || action.rates.len() != 1
            || action.rates.get(&pin.slide) != Some(&pin.rate_mm_s)
            || pin.barrier_geom.is_empty()
            || observed(initial, &pusher_x).is_none()
            || observed(initial, &payload_x).is_none()
        {
            return Err(fail(&format!(
                "Invalid transfer contact motion contract for {job}"
            )));
        }
        Ok(Self {
            entity: spec.payload.clone(),
            payload_x,
            pusher_x,
            participants: [&spec.payload_geom, &spec.driver_geom, &spec.support_geom]
                .map(|name| format!("geom:{name}:normal_force_n")),
            push: contact_key(&spec.payload_geom, &spec.driver_geom),
            support: contact_key(&spec.payload_geom, &spec.support_geom),
            minimum_support_n: spec.minimum_support_n,
            minimum_dwell_s: pin.completion.dwell_s,
            peak_push_n: 0.,
        })
    }

    pub(in crate::execution) fn reset_attempt(&mut self) {
        self.peak_push_n = 0.;
    }

    fn complete(&self, f: &Feedback) -> bool {
        f.observations.get("contact_pairs_complete") == Some(&1.)
            && self
                .participants
                .iter()
                .all(|key| f.observations.get(key).is_some_and(|v| *v >= 0.))
    }

    fn released(&self, f: &Feedback) -> bool {
        // Missing sparse pairs mean zero only after completeness and ownership checks.
        self.complete(f)
            && self.peak_push_n > 0.
            && f.observations.get(&self.push).copied().unwrap_or_default() == 0.
            && f.observations.get(&self.support).is_some_and(|n| *n >= self.minimum_support_n)
            // Compiled half extents are 15 mm for the carton and 8 mm for the face.
            && matches!((observed(f, &self.payload_x), observed(f, &self.pusher_x)),
                (Some(x), Some(pusher)) if x > pusher + 23.)
    }

    pub(in crate::execution) fn observe(&mut self, f: &Feedback) -> bool {
        if let Some(&n) = f.observations.get(&self.push) {
            if n > 0. && self.complete(f) {
                self.peak_push_n = self.peak_push_n.max(n);
            }
        }
        self.released(f)
    }

    pub(in crate::execution) fn stamp(
        &self,
        binding: &Transfer,
        job: &str,
        receipt: &mut Value,
        sample: &Feedback,
        since: Option<f64>,
    ) -> Result<(), Error> {
        let dwell = sample.time_s - since.ok_or_else(|| fail("Missing dock dwell"))?;
        if !self.released(sample)
            || dwell + 1e-9 < self.minimum_dwell_s
            || receipt["status"] != "completed"
            || receipt["action_id"] != job
            || receipt["job"] != job
            || receipt["time_s"] != sample.time_s
            || receipt["dwell_s"] != dwell
            || receipt["observations"] != json!(sample.observations)
            || receipt["positions"] != json!(sample.positions)
        {
            return Err(fail(
                "Dock receipt does not match the accepted physics sample",
            ));
        }
        receipt["entity"] = json!(self.entity);
        receipt["evidence"] = json!(binding.transfer_evidence(job, &self.entity)?);
        receipt["peak_push_n"] = json!(self.peak_push_n);
        Ok(())
    }
}

impl Execution {
    pub(in crate::execution) fn check_waiting_docks(&self) -> Result<(), Error> {
        for lane in self.lanes.values().filter(|l| l.status == "completed") {
            if let Some(dock) = &lane.dock {
                if !dock.released(&self.feedback) {
                    return Err(fail(
                        "Previously released carton lost dock support or clearance",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Each lane stops at its own accepted sample. The parent can advance for
    /// seconds afterwards, so comparing every receipt to the global clock is wrong.
    pub(in crate::execution) fn check_dock_receipts(&self) -> Result<(), Error> {
        if !self.lanes.values().any(|l| l.dock.is_some()) {
            return Ok(());
        }
        let mut seen = BTreeSet::new();
        for receipt in &self.receipts {
            let id = receipt["job"]
                .as_str()
                .ok_or_else(|| fail("Missing dock job"))?;
            let lane = self.lanes.get(id).ok_or_else(|| fail("Unknown dock job"))?;
            if !seen.insert(id)
                || lane.status != "completed"
                || lane.receipts.as_slice() != std::slice::from_ref(receipt)
                || receipt["time_s"] != lane.feedback.time_s
            {
                return Err(fail("Duplicate, stale or mismatched dock evidence"));
            }
        }
        if seen.len()
            != self
                .lanes
                .values()
                .filter(|l| l.status == "completed")
                .count()
        {
            return Err(fail("Missing dock evidence"));
        }
        Ok(())
    }

    pub(in crate::execution) fn dock_evidence(&self, factory: &Value) -> Option<Value> {
        let binding = self.factory.as_ref()?;
        self.lanes.values().next()?.dock.as_ref()?;
        let mut verified = 0;
        let mut failed = 0;
        let mut jobs = BTreeMap::new();
        for (id, lane) in &self.lanes {
            let dock = lane.dock.as_ref()?;
            let verdict = match lane.status.as_str() {
                "completed" => {
                    verified += 1;
                    "verified"
                }
                "faulted" => {
                    failed += 1;
                    "failed"
                }
                _ => "unresolved",
            };
            jobs.insert(
                id,
                json!({"entity":dock.entity, "verdict":verdict,
                "receipt_index":self.receipts.iter().position(|r| r["job"] == *id),
                "tick":factory["gates"][id]}),
            );
        }
        Some(json!({"scope":"dock", "verified":verified, "failed":failed,
            "unresolved":jobs.len()-verified-failed, "virtual":binding.virtual_count(factory),
            "jobs":jobs}))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{open, sample, RELEASE, SUPPORT};
    use super::*;

    fn dock() -> Dock {
        Dock {
            entity: "carton".into(),
            payload_x: "body:carton:x_mm".into(),
            pusher_x: "body:pusher:x_mm".into(),
            participants: ["box", "bed", "face"].map(|g| format!("geom:{g}:normal_force_n")),
            push: RELEASE.into(),
            support: SUPPORT.into(),
            minimum_support_n: 0.7,
            minimum_dwell_s: 0.18,
            peak_push_n: 0.,
        }
    }

    #[test]
    fn require_push_this_attempt_then_complete_support_and_clearance() {
        let mut dock = dock();
        let mut resting = sample(1., 100.);
        resting.observations.insert(dock.pusher_x.clone(), 99.);
        let mut pushing = resting.clone();
        pushing.observations.insert(RELEASE.into(), 1.);
        assert!(!dock.observe(&resting));
        for key in ["contact_pairs_complete", "geom:face:normal_force_n"] {
            let mut partial = pushing.clone();
            partial.observations.remove(key);
            assert!(!dock.observe(&partial));
            assert!(!dock.observe(&resting));
        }
        // Geometry-only contact evidence needs no body mapping.
        pushing.observations.remove("body_contact_pairs_complete");
        assert!(!dock.observe(&pushing));
        assert!(dock.observe(&resting));
        for (key, value) in [
            ("contact_pairs_complete", 0.),
            (SUPPORT, 0.69),
            ("body:pusher:x_mm", 100.),
            (RELEASE, 0.01),
        ] {
            let mut bad = resting.clone();
            bad.observations.insert(key.into(), value);
            assert!(!dock.observe(&bad));
        }
        let mut incomplete = resting.clone();
        incomplete.observations.remove("geom:face:normal_force_n");
        assert!(!dock.observe(&incomplete));
        dock.reset_attempt();
        assert!(!dock.observe(&resting));
    }

    #[test]
    fn reject_corruption_before_projecting_the_ledger() {
        let mut parent = open(|_| {}).unwrap();
        let mut lane = parent.clone();
        lane.factory = None;
        lane.status = "completed".into();
        lane.feedback = sample(1., 100.);
        let mut dock = dock();
        lane.feedback
            .observations
            .insert(dock.pusher_x.clone(), 99.);
        dock.peak_push_n = 1.;
        let mut receipt = json!({"job":"transfer","action_id":"transfer","status":"completed",
            "time_s":1., "dwell_s":0.25, "positions":lane.feedback.positions,
            "observations":lane.feedback.observations});
        let factory = parent.factory.as_ref().unwrap();
        let stamp = |r: &mut Value| dock.stamp(factory, "transfer", r, &lane.feedback, Some(0.75));
        let mut stale = receipt.clone();
        stale["time_s"] = json!(0.99);
        assert!(stamp(&mut stale).is_err());
        stamp(&mut receipt).unwrap();
        lane.dock = Some(Box::new(dock));
        lane.receipts.push(receipt.clone());
        parent.lanes.insert("transfer".into(), lane);
        parent.receipts.push(receipt.clone());
        parent.feedback.time_s = 2.; // Other lanes may finish later.
        assert!(parent.check_dock_receipts().is_ok());
        assert!(parent.check_waiting_docks().is_err());
        let reject = |receipts| {
            let mut bad = parent.clone();
            bad.receipts = receipts;
            let state = bad.snapshot();
            assert_eq!(state["status"], "faulted");
            assert_eq!(state["factory"]["status"], "reconciliation_required");
            assert!(state["factory"].get("ledger").is_none());
        };
        reject(vec![]);
        reject(vec![receipt.clone(), receipt.clone()]);
        for (key, value) in [
            ("time_s", json!(0.99)),
            ("job", json!("unknown")),
            ("entity", json!("another")),
            ("evidence", json!("mujoco/other/transfer")),
            ("dwell_s", json!(0.05)),
            ("observations", json!({})),
        ] {
            let mut bad = receipt.clone();
            bad[key] = value;
            reject(vec![bad]);
        }
    }

    #[test]
    fn tiny_steps_cannot_admit_repeated_or_skipped_samples() {
        let mut run = open(|_| {}).unwrap();
        run.timestep = 1e-8;
        for time in [0., -1e-8, 2e-8] {
            assert!(run.accept_sample(sample(time, 0.)).is_err());
            assert_eq!(run.time_s(), 0.);
        }
        assert!(run.accept_sample(sample(1e-8, 0.)).is_ok());
    }
}
