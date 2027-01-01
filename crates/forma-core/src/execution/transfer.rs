//! A pinned, one-shipment workcell. Derive the decision from accepted solver
//! samples, including during reconstruction. The caller never supplies a verdict.
pub(super) mod trial;
use super::{fail, observed, Feedback, Interactive};
use crate::{factory::inventory::Live, identifier, observation::contact_key, Error};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const SETTLE_SAMPLES: u32 = 10;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    id: String,
    owner: String,
    lot: String,
    payload: String,
    support: String,
    destination: String,
    destination_mm: [f64; 3],
    tolerance_mm: f64,
    minimum_support_n: f64,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Decision {
    transfer: String,
    owner: String,
    operation: String,
    expected_revision: u64,
    tick: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Request {
    Inspect,
    Reconcile(Decision),
}

#[derive(Clone)]
pub(super) struct Transfer {
    spec: Spec,
    source: [f64; 3],
    driver_x: String,
    payload_x: String,
    support_x: String,
    drive: String,
    support: String,
    driven: bool,
    settled: u32,
    location: Option<&'static str>,
    decision: Option<Decision>,
}

pub(super) fn position(f: &Feedback, body: &str) -> Option<[f64; 3]> {
    let mut point = [0.; 3];
    for (axis, value) in ["x", "y", "z"].iter().zip(&mut point) {
        *value = observed(f, &format!("body:{body}:{axis}_mm"))?;
    }
    Some(point)
}

pub(super) fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter()
        .zip(b)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn reject(code: &str) -> Error {
    Error::new(code, "live_transfer", "Transfer reconciliation rejected")
}

/// Body pairs depend on both the geometry report and its body mapping.
pub(super) fn complete_body_contacts(f: &Feedback) -> bool {
    observed(f, "contact_pairs_complete") == Some(1.)
        && observed(f, "body_contact_pairs_complete") == Some(1.)
}

impl Transfer {
    pub(super) fn bind(config: &Value, inv: &mut Live, f: &Feedback) -> Result<Self, Error> {
        let spec: Spec = serde_json::from_value(config["live_transfer"].clone())
            .map_err(|_| fail("Invalid transfer specification"))?;
        let driver = config["instance_controls"]["instances"][&spec.owner]["body"]
            .as_str()
            .ok_or_else(|| fail("Missing transfer driver"))?;
        for id in [&spec.id, &spec.destination, &spec.payload, &spec.support] {
            identifier(id, "live_transfer")?;
        }
        let source = position(f, &spec.payload).ok_or_else(|| fail("Missing payload body"))?;
        let contact =
            |name: &str| contact_key(&spec.payload, name).replacen("contact:", "body_contact:", 1);
        let drive = contact(driver);
        let support = contact(&spec.support);
        if driver == spec.support
            || driver == spec.payload
            || spec.payload == spec.support
            || observed(f, &drive).is_none()
            || observed(f, &support).is_none()
            || spec.tolerance_mm <= 0.
            || spec.minimum_support_n <= 0.
            || distance(source, spec.destination_mm) <= 2. * spec.tolerance_mm
            || inv.state["warehouse"].is_null()
            || inv.state["lots"][&spec.lot]["unit"] != "piece"
            || inv.state["lots"][&spec.lot]["quantity"] != 1
            || inv.state["lots"].as_object().map(|l| l.len()) != Some(1)
        {
            return Err(fail(
                "Expected distinct transfer stations, known bodies and one warehouse lot",
            ));
        }
        let reserve = json!({"apply":{"owner":spec.owner,"operation":spec.id,"expected_revision":0,"tick":0,
            "action":{"kind":"reserve","lot":spec.lot,"amount":inv.state["lots"][&spec.lot]}}});
        inv.request(&reserve.to_string(), 0)?;
        Ok(Self {
            payload_x: format!("body:{}:x_mm", spec.payload),
            support_x: format!("body:{}:x_mm", spec.support),
            spec,
            source,
            driver_x: format!("body:{driver}:x_mm"),
            drive,
            support,
            driven: false,
            settled: 0,
            location: None,
            decision: None,
        })
    }

    pub(super) fn authorize(&self, owner: Option<&str>) -> Result<(), Error> {
        if self.decision.is_some()
            || self.settled >= SETTLE_SAMPLES
            || owner != Some(&self.spec.owner)
        {
            return Err(fail("Expected unresolved transfer on the pinned machine"));
        }
        Ok(())
    }

    pub(super) fn sample(&mut self, f: &Feedback) {
        let s = &self.spec;
        let force = observed(f, &self.drive);
        // An explicit force survives sparse lookup even on a partial frame.
        // Require the same participant markers as an omitted body pair.
        let complete = complete_body_contacts(f)
            && observed(f, &self.driver_x).is_some()
            && observed(f, &self.payload_x).is_some();
        self.driven |= complete && force.is_some_and(|n| n > 0.);
        let speed = |name: &str| observed(f, &format!("body:{}:{name}", s.payload));
        let stable = complete
            && observed(f, &self.support_x).is_some()
            && force == Some(0.)
            && observed(f, &self.support).is_some_and(|n| n >= s.minimum_support_n)
            && speed("linear_speed_m_s").is_some_and(|v| v.abs() <= 0.001)
            && speed("angular_speed_rad_s").is_some_and(|v| v.abs() <= 0.01);
        let location = position(f, &s.payload).filter(|_| stable).and_then(|p| {
            if self.driven && distance(p, s.destination_mm) <= s.tolerance_mm {
                Some("delivered")
            } else if distance(p, self.source) <= s.tolerance_mm {
                Some("at_source")
            } else {
                None
            }
        });
        self.settled = if location.is_none() {
            0
        } else if self.location == location {
            self.settled.saturating_add(1)
        } else {
            1
        };
        self.location = location;
    }

    fn snapshot(&self, inv: &Live) -> Value {
        let mut state = inv.state.clone();
        for receipt in state["receipts"].as_array_mut().unwrap() {
            receipt["mode"] = json!("mujoco");
        }
        state["transfer"] = json!({"id":self.spec.id,"payload":self.spec.payload,"driver_contact":self.driven,
            "stable_samples":self.settled,"location":self.location,"decision":self.decision,
            "status":if self.decision.is_some(){self.location.unwrap_or("pending_reconciliation")}else{"pending_reconciliation"}});
        state
    }

    fn reconcile(
        &mut self,
        inv: &mut Live,
        d: Decision,
        tick: u64,
        completed: bool,
    ) -> Result<(), Error> {
        if let Some(original) = &self.decision {
            return if original == &d {
                Ok(())
            } else if original.operation == d.operation {
                Err(reject("CONFLICT"))
            } else {
                Err(reject("ALREADY_RECONCILED"))
            };
        }
        if d.transfer != self.spec.id || d.owner != self.spec.owner {
            return Err(reject("OWNER"));
        }
        if d.tick != tick {
            return Err(reject("TIME"));
        }
        if !completed || self.settled < SETTLE_SAMPLES {
            return Err(reject("UNCONFIRMED"));
        }
        let action = match self.location {
            Some("delivered") => {
                json!({"kind":"dispatch","reservation":self.spec.id,"shipment":self.spec.id,"destination":self.spec.destination})
            }
            Some("at_source") => json!({"kind":"release","reservation":self.spec.id}),
            _ => return Err(reject("UNCONFIRMED")),
        };
        let cmd = json!({"apply":{"operation":d.operation,"owner":d.owner,"expected_revision":d.expected_revision,"tick":tick,"action":action}});
        inv.request(&cmd.to_string(), tick)?;
        self.decision = Some(d);
        Ok(())
    }

    pub(super) fn request(
        &mut self,
        inv: &mut Live,
        input: &str,
        tick: u64,
        completed: bool,
    ) -> Result<Value, Error> {
        let req: Request = serde_json::from_str(input).map_err(|_| reject("EVIDENCE_REQUIRED"))?;
        let inspect = matches!(req, Request::Inspect);
        if let Request::Reconcile(d) = req {
            self.reconcile(inv, d, tick, completed)?;
        }
        let state = self.snapshot(inv);
        let receipt = if inspect {
            Value::Null
        } else {
            state["receipts"][1].clone()
        };
        Ok(json!({"ok":true,"receipt":receipt,"state":state}))
    }

    pub(super) fn restore(
        &mut self,
        inv: &mut Live,
        state: &Value,
        tick: u64,
        completed: bool,
    ) -> Result<(), Error> {
        if !state["transfer"]["decision"].is_null() {
            let decision = serde_json::from_value(state["transfer"]["decision"].clone())
                .map_err(|_| reject("REPLAY"))?;
            self.reconcile(inv, decision, tick, completed)?;
        }
        if self.snapshot(inv) != *state {
            return Err(reject("REPLAY"));
        }
        Ok(())
    }
}

impl Interactive {
    pub(super) fn inventory_snapshot(&self) -> Option<Value> {
        if let Some(sequence) = &self.sequence {
            return Some(sequence.snapshot());
        }
        self.inventory.as_ref().map(|inv| match &self.transfer {
            Some(transfer) => transfer.snapshot(inv),
            None => self
                .batch
                .as_ref()
                .map_or_else(|| inv.state.clone(), |batch| batch.snapshot(inv)),
        })
    }
}
