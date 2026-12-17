//! Bounded, externally supplied pipeline cycles in a persistent physics world.
pub mod rolling;
use super::{fail, Execution, Feedback, Map, Physics};
use crate::lifecycle::{Action, Event, Exit, Ledger, Opening};
use crate::{identifier, Error};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// One complete delivery of the configured stock manifest.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    /// Contiguous sequence within this session, beginning at one.
    pub sequence: u64,
    /// External source manifest.
    pub lot: String,
    /// Receiving station outside this world.
    pub destination: String,
}

/// Host boundary for exchanging retired payload slots for new stock.
pub trait SupplyWorld: Physics {
    /// Observe the same solver without advancing time.
    fn current(&self) -> Feedback;
    /// Validate every slot and admit the full manifest without advancing time.
    fn supply(&mut self, slots: &[Opening]) -> Result<Feedback, Error>;
}

/// Use a local receipt clock without resetting the solver's clock or machine state.
struct Cycle<'a, W>(&'a mut W, f64);
impl<W: Physics> Physics for Cycle<'_, W> {
    fn step(&mut self, controls: &Map) -> Result<Feedback, Error> {
        let mut f = self.0.step(controls)?;
        f.time_s -= self.1;
        Ok(f)
    }
}

/// One active batch at a time. Callers retain emitted ledger segments in order.
pub struct Stream<W> {
    world: W,
    clock: f64,
    package: Value,
    task: Value,
    config: Value,
    timestep: f64,
    slots: Vec<Opening>,
    next: Option<u64>,
    previous: String,
}

impl<W: SupplyWorld> Stream<W> {
    /// Validate the pipeline before allowing the first boundary exchange.
    pub fn new(
        package: Value,
        task: Value,
        config: Value,
        timestep: f64,
        world: W,
    ) -> Result<Self, Error> {
        let initial = world.current();
        let clock = initial.time_s;
        Execution::new(&package, &task, &config, timestep, initial)?;
        let factory = &task["factory"];
        let slots: Vec<Opening> = serde_json::from_value(factory["project"]["initial"].clone())
            .map_err(|_| fail("Missing stock manifest"))?;
        let loads: BTreeSet<_> = factory["project"]["jobs"]
            .as_array()
            .ok_or_else(|| fail("Missing pipeline"))?
            .iter()
            .filter_map(|j| j["action"]["id"].as_str())
            .collect();
        if !factory["pipeline"].is_object()
            || loads.is_empty()
            || loads.len() != slots.len()
            || slots
                .iter()
                .any(|s| !loads.contains(s.entity.id.as_str()) || s.entity.id.len() > 400)
        {
            return Err(fail("Expected one reusable stock slot per pipeline load"));
        }
        Ok(Self {
            world,
            clock,
            package,
            task,
            config,
            timestep,
            slots,
            next: Some(1),
            previous: String::new(),
        })
    }

    /// No input is consumed while the line waits at this boundary.
    pub fn ready(&self) -> Value {
        json!({"status":"awaiting_delivery","next":self.next,"slots":self.slots,"previous":self.previous})
    }

    /// Admit exactly one delivery. Any error after admission permanently locks the stream.
    pub fn deliver(&mut self, request: Delivery) -> Result<Value, Error> {
        if self.next != Some(request.sequence) || request.sequence == u64::MAX {
            return Err(fail("Unexpected delivery sequence"));
        }
        let ledger = request.receive(&self.slots)?;
        self.next = None;
        let mut initial = self.world.supply(&self.slots)?;
        let start = initial.time_s;
        if !start.is_finite() || (start - self.clock).abs() > 1e-7 {
            return Err(fail("World clock changed across supply boundary"));
        }
        initial.time_s = 0.;
        let mut engine = Cycle(&mut self.world, start);
        let mut run = Execution::new(
            &self.package,
            &self.task,
            &self.config,
            self.timestep,
            initial,
        )?;
        run.start()?;
        while run.status == "running" {
            if run.advance(0.1, &mut engine).is_err() {
                break;
            }
        }
        let report = run.snapshot();
        let mut error = run.error.clone();
        if run.status == "completed" && report["factory"]["status"] == "complete" {
            if let Err(e) = run.home(&mut engine, &self.slots) {
                error = Some(e.to_string())
            }
        }
        let sequence = request.sequence;
        let result = SessionResult {
            request,
            ledger,
            report,
            start,
            error,
        }
        .finish(&run, &self.slots, &self.previous)?;
        if result["status"] == "dispatched" {
            self.clock = start + run.feedback.time_s;
            self.previous = result["digest"].as_str().unwrap().to_owned();
            self.next = Some(sequence + 1);
        }
        Ok(result)
    }

    /// A faulted line must be reconciled before any further exchange.
    pub fn blocked(&self) -> bool {
        self.next.is_none()
    }
}

impl Delivery {
    fn receive(&self, slots: &[Opening]) -> Result<Ledger, Error> {
        identifier(&self.lot, "lot")?;
        identifier(&self.destination, "destination")?;
        let qualify = |id: &str| format!("{}/{}", self.sequence, id);
        let mut ledger = Ledger::new(vec![])?;
        for (i, slot) in slots.iter().enumerate() {
            let mut entity = slot.entity.clone();
            entity.id = qualify(&entity.id);
            ledger.apply(Event {
                operation: format!("receive/{i}"),
                expected_revision: i as u64,
                tick: 0,
                at: slot.at.clone(),
                action: Action::Receive {
                    delivery: format!("{}/{i}/{}", self.sequence, self.lot),
                    entity,
                },
            })?;
        }
        Ok(ledger)
    }
}

struct SessionResult {
    request: Delivery,
    ledger: Ledger,
    report: Value,
    start: f64,
    error: Option<String>,
}
impl SessionResult {
    fn finish(self, run: &Execution, slots: &[Opening], previous: &str) -> Result<Value, Error> {
        let Self {
            request,
            mut ledger,
            report,
            start,
            error,
        } = self;
        let qualify = |id: &str| format!("{}/{}", request.sequence, id);
        let events: Vec<Event> =
            serde_json::from_value(report["factory"]["ledger"]["history"]["events"].clone())
                .map_err(|_| fail("Missing transfer history"))?;
        for mut event in events {
            let Action::Transfer { id, .. } = &mut event.action else {
                return Err(fail("Unexpected inventory event"));
            };
            *id = qualify(id);
            event.operation = format!("transfer/{}", event.expected_revision);
            event.expected_revision = ledger.history().events.len() as u64;
            ledger.apply(event)?;
        }
        if error.is_none() && run.status == "completed" && report["factory"]["status"] == "complete"
        {
            for (i, slot) in slots.iter().enumerate() {
                let id = qualify(&slot.entity.id);
                let at = report["factory"]["ledger"]["active"][&slot.entity.id]["at"]
                    .as_str()
                    .ok_or_else(|| fail("Missing dispatch location"))?;
                ledger.apply(Event {
                    operation: format!("dispatch/{i}"),
                    expected_revision: ledger.history().events.len() as u64,
                    tick: (run.feedback.time_s * 1000.).ceil() as u64,
                    at: at.into(),
                    action: Action::Dispatch {
                        id,
                        reason: Exit::Shipment,
                        destination: request.destination.clone(),
                    },
                })?;
            }
        }
        let cleared = ledger.active().is_empty();
        let status = if cleared {
            "dispatched"
        } else {
            "reconciliation_required"
        };
        let mut result = json!({
            "status":status, "delivery":request, "previous":previous,
            "start_s":start, "end_s":start+run.feedback.time_s,
            "ledger":ledger, "execution":report, "boundary":run.feedback, "error":error
        });
        let digest = format!("{:x}", Sha256::digest(result.to_string()));
        result["digest"] = json!(digest);
        Ok(result)
    }
}

impl Execution {
    // Retract under rate limits. A transfer receipt alone never authorizes
    // overwriting an occupied machine or a load displaced during retraction.
    fn home<P: Physics>(&mut self, world: &mut P, slots: &[Opening]) -> Result<(), Error> {
        let end = self.feedback.time_s;
        let poses = self.outfeed(slots)?;
        let mut dwell = 0.;
        while self.feedback.time_s - end < 30. {
            self.retract();
            self.sample(world)?;
            if self.settled_at_home(slots, &poses, None, &mut dwell)? {
                return Ok(());
            }
        }
        Err(fail("Failed to return home with supported outfeed"))
    }
    fn outfeed(&self, slots: &[Opening]) -> Result<Map, Error> {
        // Compare with the final credited pose for each body. Earlier
        // deliveries may have waited while another receiver was running.
        let mut poses = Map::new();
        for slot in slots {
            let body = &slot.entity.id;
            let receipt = self
                .receipts
                .iter()
                .rev()
                .find(|r| {
                    let job = r["job"].as_str().unwrap_or_default();
                    self.lanes
                        .get(job)
                        .and_then(|l| l.leg.as_ref())
                        .is_some_and(|leg| leg.travel_key == format!("body:{body}:travel_mm"))
                })
                .ok_or_else(|| fail("Missing outfeed receipt"))?;
            for axis in ["x", "y", "z"] {
                let key = format!("body:{body}:{axis}_mm");
                let value = receipt["observations"][&key]
                    .as_f64()
                    .ok_or_else(|| fail("Missing outfeed measurement"))?;
                poses.insert(key, value);
            }
        }
        Ok(poses)
    }
    fn retract(&mut self) {
        for axis in &self.axes {
            let v = self.controls.get_mut(&axis.axis_id).unwrap();
            let limit = axis.max_rate * self.timestep;
            *v += (axis.neutral - *v).clamp(-limit, limit);
        }
    }
    fn settled_at_home(
        &self,
        slots: &[Opening],
        poses: &Map,
        owned: Option<&BTreeSet<String>>,
        dwell: &mut f64,
    ) -> Result<bool, Error> {
        let line = self
            .factory
            .as_ref()
            .and_then(|b| b.pipeline.as_ref())
            .ok_or_else(|| fail("Missing pipeline"))?;
        let f = &self.feedback;
        if f.observations.get("body_contact_pairs_complete") != Some(&1.) {
            return Err(fail("Incomplete boundary contacts"));
        }
        let mut settled = self
            .axes
            .iter()
            .filter(|a| owned.is_none_or(|ids| ids.contains(&a.axis_id)))
            .all(|a| {
                (f.positions[&a.axis_id] - a.neutral).abs() <= 0.25
                    && (self.controls[&a.axis_id] - a.neutral).abs() < 1e-8
            });
        for slot in slots {
            let id = &slot.entity.id;
            for axis in ["x", "y", "z"] {
                let key = format!("body:{id}:{axis}_mm");
                if !f
                    .observations
                    .get(&key)
                    .zip(poses.get(&key))
                    .is_some_and(|(a, b)| (a - b).abs() <= 1.)
                {
                    return Err(fail("Payload moved during retraction"));
                }
            }
            let support = crate::observation::contact_key(id, &line.support).replacen(
                "contact:",
                "body_contact:",
                1,
            );
            settled &= f
                .observations
                .get(&support)
                .is_some_and(|v| *v >= line.minimum_support_n)
                && f.observations
                    .get(&format!("body:{id}:linear_speed_m_s"))
                    .is_some_and(|v| *v <= 0.005)
                && f.observations
                    .get(&format!("body:{id}:angular_speed_rad_s"))
                    .is_some_and(|v| *v <= 0.1);
        }
        *dwell = if settled { *dwell + self.timestep } else { 0. };
        Ok(*dwell >= 0.18)
    }
}
