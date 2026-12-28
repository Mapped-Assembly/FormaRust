//! Test-only transfer between trusted hosts at an idle P11 cycle boundary.
//! No general archive import, pending action, lease, agent or tool registry.
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Boundary {
    pin: String,
    epoch: String,
    revision: u64,
    time: f64,
    controls: Map,
    requests: BTreeMap<String, (ActionRequest, Value)>,
}

impl Execution {
    /// Retain the deduplication ledger and servo targets between pulls.
    pub fn locator_boundary(&self, pin: &str) -> Result<String, Error> {
        let s = self
            .interactive
            .as_ref()
            .ok_or_else(|| fail("No session"))?;
        if self.status != "waiting_for_action"
            || s.target.is_some()
            || s.active.is_some()
            || self.held_grasp.is_some()
            || s.production.is_some()
        {
            return Err(fail("Expected idle unladen gantry"));
        }
        let mut requests = s.requests.clone();
        for (_, receipt) in requests.values_mut() {
            receipt.as_object_mut().unwrap().remove("feedback");
        }
        serde_json::to_string(&Boundary {
            pin: pin.into(),
            epoch: s.epoch.clone(),
            revision: s.revision,
            time: self.feedback.time_s,
            controls: self.controls.clone(),
            requests,
        })
        .map_err(|_| fail("Invalid gantry state"))
    }

    /// Initialize a fresh simulator from a trusted experiment capture only.
    pub fn restore_locator(
        &mut self,
        pin: &str,
        raw: &str,
        measured: Feedback,
    ) -> Result<(), Error> {
        let b: Boundary = serde_json::from_str(raw).map_err(|_| fail("Invalid boundary"))?;
        let s = self
            .interactive
            .as_mut()
            .ok_or_else(|| fail("No session"))?;
        if self.status != "waiting_for_action"
            || s.revision != 0
            || s.target.is_some()
            || b.pin != pin
            || b.epoch != s.epoch
            || b.time != measured.time_s
            || measured.fault.is_some()
            || b.requests.len() > 256
            || b.requests.iter().any(|(id, (req, r))| {
                id != &req.request_id
                    || req.epoch != s.epoch
                    || r["request_id"] != *id
                    || r["status"] != "completed"
                    || req.expected_revision >= b.revision
            })
            || b.controls.len() != self.axes.len()
            || self.axes.iter().any(|a| {
                b.controls
                    .get(&a.axis_id)
                    .is_none_or(|v| *v < a.minimum || *v > a.maximum)
            })
        {
            return Err(fail("Incompatible gantry boundary"));
        }
        self.feedback = measured;
        self.controls = b.controls;
        s.revision = b.revision;
        s.requests = b.requests;
        Ok(())
    }
}
