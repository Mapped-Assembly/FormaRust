//! Concurrent single-load pipelines with independent admission boundaries.
use super::{fail, Delivery, Execution, Ledger, Map, Opening, SessionResult, SupplyWorld};
use crate::Error;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// A host capable of staging a replacement without touching live state.
pub trait RollingWorld: SupplyWorld {
    /// Predict one step without touching the live solver. Required for coordinated routes.
    fn preview_motion(&self, _controls: &BTreeMap<String, f64>) -> Result<super::Feedback, Error> {
        Err(fail("Shared paths require a physics preview"))
    }

    /// Return contacts and poses for a hypothetical incoming load.
    fn preview_supply(&self, slots: &[Opening]) -> Result<super::Feedback, Error>;
}

struct Returning {
    report: Value,
    poses: Map,
    start: f64,
    dwell: f64,
}
struct Active {
    request: Delivery,
    ledger: Ledger,
    start: f64,
    run: Execution,
    returning: Option<Returning>,
}
#[derive(serde::Serialize)]
struct Waiting {
    choices: Vec<String>,
    reasons: BTreeMap<String, String>,
    request: Delivery,
}

struct Slot {
    locks: BTreeSet<String>,
    opening: Opening,
    task: Value,
    axes: BTreeSet<String>,
    active: Option<Active>,
    retired: Option<Map>,
}

/// Independent slots share a single world clock and one solver step per tick.
/// The host must persist commands and the returned receipts before acknowledging.
pub struct Rolling<W> {
    world: W,
    coordinated: bool,
    participants: BTreeSet<String>,
    interlock: Option<Value>,
    closed: BTreeSet<String>,
    waiting: BTreeMap<u64, Waiting>,
    slots: BTreeMap<String, Slot>,
    controls: Map,
    package: Value,
    config: Value,
    dt: f64,
    last: u64,
    previous: String,
    blocked: bool,
}

impl<W: RollingWorld> Rolling<W> {
    /// Each task binds one free payload and a complete pipeline. Shared drives require path zones.
    pub fn new(
        package: Value,
        tasks: Vec<Value>,
        config: Value,
        dt: f64,
        world: W,
    ) -> Result<Self, Error> {
        if tasks.is_empty() || tasks.len() > 16 || config.get("transfer_clearances").is_some() {
            return Err(fail(
                "Expected 1–16 independent pipelines without shared clearance drives",
            ));
        }
        let coordinated = tasks.iter().any(|t| t.get("path_zones").is_some());
        let mut slots = BTreeMap::new();
        let mut controls = Map::new();
        let mut owners = BTreeSet::new();
        let mut carriers = BTreeSet::new();
        for task in tasks {
            let run = Execution::new(&package, &task, &config, dt, world.current())?;
            let factory = &task["factory"];
            let [opening]: [Opening; 1] =
                serde_json::from_value(factory["project"]["initial"].clone())
                    .map_err(|_| fail("Expected one payload per slot"))?;
            let id = opening.entity.id.clone();
            if !factory["pipeline"].is_object() || slots.contains_key(&id) || id.len() > 400 {
                return Err(fail("Expected distinct pipeline slots"));
            }
            let mut drives = BTreeSet::new();
            for job in factory["project"]["jobs"].as_array().unwrap() {
                if job["action"]["id"] != id {
                    return Err(fail("Unexpected payload"));
                }
                drives.insert(job["resource"].as_str().unwrap().to_owned());
            }
            let axes: BTreeSet<_> = run
                .actions
                .iter()
                .flat_map(|(_, t)| t.keys().cloned())
                .collect();
            let mut locks = BTreeSet::new();
            if coordinated {
                let zones: Vec<String> = serde_json::from_value(task["path_zones"].clone())
                    .map_err(|_| fail("Every coordinated route must declare path_zones"))?;
                if zones.is_empty() || zones.len() > 32 {
                    return Err(fail("Expected 1–32 exclusive path zones"));
                }
                for zone in zones {
                    crate::identifier(&zone, "path_zones")?;
                    if !locks.insert(format!("zone/{zone}")) {
                        return Err(fail("Duplicate zone"));
                    }
                }
                locks.extend(axes.iter().map(|x| format!("axis/{x}")));
                locks.extend(drives.iter().map(|x| format!("carrier/{x}")));
            } else if !owners.is_disjoint(&axes) || !carriers.is_disjoint(&drives) {
                return Err(fail(
                    "Rolling slots require independent actuators and carriers",
                ));
            }
            owners.extend(axes.iter().cloned());
            carriers.extend(drives);
            controls = run.controls;
            slots.insert(
                id,
                Slot {
                    locks,
                    opening,
                    task,
                    axes,
                    active: None,
                    retired: None,
                },
            );
        }
        if slots.keys().any(|id| carriers.contains(id)) {
            return Err(fail("Carrier cannot be a stock slot"));
        }
        carriers.extend(slots.keys().cloned());
        Ok(Self {
            participants: carriers,
            interlock: None,
            coordinated,
            closed: BTreeSet::new(),
            waiting: BTreeMap::new(),
            world,
            slots,
            controls,
            package,
            config,
            dt,
            last: 0,
            previous: String::new(),
            blocked: false,
        })
    }

    /// Faults are terminal until the inventory is reconciled.
    pub fn blocked(&self) -> bool {
        self.blocked
    }

    /// Access the host for deterministic checkpoint verification.
    pub fn world(&self) -> &W {
        &self.world
    }

    /// Current slot ownership, including reservations held after a fault.
    pub fn snapshot(&self) -> Value {
        let mut slots = BTreeMap::new();
        for (id, slot) in &self.slots {
            let state = match &slot.active {
                None => json!({"status":"available"}),
                Some(a) => {
                    let status = if a.returning.is_some() && a.run.error.is_none() {
                        "returning"
                    } else {
                        &a.run.status
                    };
                    json!({"status":status,"error":a.run.error,"entity":format!("{}/{}",a.request.sequence,id),
                    "delivery":a.request,"start_s":a.start,"factory":a.run.snapshot()["factory"]})
                }
            };
            slots.insert(id, state);
        }
        let feedback = self.world.current();
        let mut snapshot = json!({"time_s":feedback.time_s,"slots":slots,"blocked":self.blocked,"previous":self.previous,
            "fault_feedback":self.blocked.then_some(feedback)});
        if self.coordinated {
            let owners: BTreeMap<_, _> = self
                .slots
                .iter()
                .filter(|(_, s)| s.active.is_some())
                .flat_map(|(id, s)| s.locks.iter().map(move |key| (key, id)))
                .collect();
            snapshot["paths"] = json!({"interlock":self.interlock,"owners":owners,"closed":self.closed,"waiting":self.waiting.values().collect::<Vec<_>>()});
        }
        snapshot
    }

    /// Refill exactly one released slot. No world time elapses at this boundary.
    pub fn supply(&mut self, id: &str, request: Delivery) -> Result<(), Error> {
        if self.coordinated {
            return self.route(vec![id.to_owned()], request);
        }
        if self.blocked
            || request.sequence <= self.last
            || self.slots.get(id).is_none_or(|s| s.active.is_some())
        {
            return Err(fail("Unknown, blocked, occupied or stale delivery"));
        }
        let seq = request.sequence;
        self.preflight(id)?;
        self.admit(id, request)?;
        self.last = seq;
        Ok(())
    }

    /// Close or reopen a declared zone at a command boundary. Never revoke
    /// motion authority while a carrier is inside its reserved route.
    pub fn set_zone(&mut self, zone: &str, closed: bool) -> Result<(), Error> {
        let key = format!("zone/{zone}");
        if self.blocked
            || !self.slots.values().any(|s| s.locks.contains(&key))
            || self
                .slots
                .values()
                .any(|s| s.active.is_some() && s.locks.contains(&key))
        {
            return Err(fail("Unknown or occupied zone"));
        }
        if closed {
            self.closed.insert(key);
        } else {
            self.closed.remove(&key);
        }
        Ok(())
    }

    /// Choose among caller-approved physical routes for equivalent stock.
    /// No inventory is admitted or partial lock held while waiting.
    pub fn route(&mut self, choices: Vec<String>, request: Delivery) -> Result<(), Error> {
        if !self.coordinated
            || self.blocked
            || request.sequence <= self.last
            || choices.is_empty()
            || choices.len() > self.slots.len()
            || choices.iter().collect::<BTreeSet<_>>().len() != choices.len()
            || self.waiting.len() >= self.slots.len()
        {
            return Err(fail("Invalid route request or queue full"));
        }
        let mut stock = None;
        for id in &choices {
            let slot = self.slots.get(id).ok_or_else(|| fail("Unknown route"))?;
            if stock
                .replace(&slot.opening.entity.components)
                .is_some_and(|v| v != &slot.opening.entity.components)
            {
                return Err(fail("Routes require matching stock"));
            }
            request.receive(std::slice::from_ref(&slot.opening))?;
        }
        if choices.len() == 1
            && (self.slots[&choices[0]].active.is_some()
                || self.waiting.values().any(|w| w.choices == choices))
        {
            return Err(fail("Slot already active or queued"));
        }
        let sequence = request.sequence;
        self.waiting.insert(
            sequence,
            Waiting {
                choices,
                request,
                reasons: BTreeMap::new(),
            },
        );
        if let Err(e) = self.schedule() {
            self.waiting.remove(&sequence);
            return Err(e);
        }
        self.last = sequence;
        Ok(())
    }

    /// Withdraw an unadmitted delivery. An active load cannot be withdrawn.
    pub fn withdraw(&mut self, sequence: u64) -> Result<(), Error> {
        if self.blocked || self.waiting.remove(&sequence).is_none() {
            return Err(fail("Expected a waiting delivery"));
        }
        Ok(())
    }

    fn schedule(&mut self) -> Result<(), Error> {
        let mut unavailable = self.closed.clone();
        for slot in self.slots.values().filter(|s| s.active.is_some()) {
            unavailable.extend(slot.locks.iter().cloned());
        }
        for sequence in self.waiting.keys().copied().collect::<Vec<_>>() {
            let entry = &self.waiting[&sequence];
            let mut reasons = BTreeMap::new();
            let choice = entry.choices.iter().find(|id| {
                let locks = &self.slots[*id].locks;
                let reason = if let Some(lock) = locks.intersection(&unavailable).next() {
                    lock.clone()
                } else if let Err(error) = self.preflight(id) {
                    error.to_string()
                } else {
                    return true;
                };
                reasons.insert((*id).clone(), reason);
                false
            });
            let Some(id) = choice.cloned() else {
                // Give an older waiter priority on its preferred open route.
                // These temporary exclusions never prevent an owner retracting.
                if let Some(id) = entry
                    .choices
                    .iter()
                    .find(|id| self.slots[*id].locks.is_disjoint(&self.closed))
                {
                    unavailable.extend(self.slots[id].locks.iter().cloned());
                }
                self.waiting.get_mut(&sequence).unwrap().reasons = reasons;
                continue;
            };
            unavailable.extend(self.slots[&id].locks.iter().cloned());
            let entry = self.waiting.remove(&sequence).unwrap();
            self.admit(&id, entry.request)?;
        }
        Ok(())
    }

    fn preflight(&self, id: &str) -> Result<(), Error> {
        let slot = &self.slots[id];
        let loads = std::slice::from_ref(&slot.opening);
        let before = self.world.current();
        if let Some(poses) = &slot.retired {
            if poses.iter().any(|(key, v)| {
                !before
                    .observations
                    .get(key)
                    .is_some_and(|now| (now - v).abs() <= 1.)
            }) {
                return Err(fail("Retired load displaced before exchange"));
            }
        }
        // An unrelated mechanism may now occupy a previously clear inlet.
        // Probe the pinned pose on a disposable copy before changing live data.
        let preview = self.world.preview_supply(loads)?;
        let support = slot.task["factory"]["pipeline"]["support"]
            .as_str()
            .unwrap();
        for f in [&before, &preview] {
            if f.fault.is_some() || f.observations.get("body_contact_pairs_complete") != Some(&1.) {
                return Err(fail("Incomplete exchange feedback"));
            }
            for (key, force) in &f.observations {
                if let Some(pair) = key.strip_prefix("body_contact:") {
                    let [a, b]: [String; 2] =
                        serde_json::from_str(pair).map_err(|_| fail("Invalid contact pair"))?;
                    if *force > 0. && ((a == id && b != support) || (b == id && a != support)) {
                        return Err(fail("Payload or inlet is obstructed"));
                    }
                }
            }
        }
        Ok(())
    }

    fn admit(&mut self, id: &str, request: Delivery) -> Result<(), Error> {
        let slot = self.slots.get_mut(id).unwrap();
        let loads = std::slice::from_ref(&slot.opening);
        let ledger = request.receive(loads)?;
        let before = self.world.current();
        // A failed host mutation must never authorize another exchange.
        self.blocked = true;
        let mut initial = self.world.supply(loads)?;
        let start = initial.time_s;
        if !start.is_finite() || start != before.time_s {
            return Err(fail("Supply changed world clock"));
        }
        initial.time_s = 0.;
        let mut run = Execution::new(&self.package, &slot.task, &self.config, self.dt, initial)?;
        run.start()?;
        slot.active = Some(Active {
            request,
            ledger,
            start,
            run,
            returning: None,
        });
        self.blocked = false;
        Ok(())
    }

    // A driver may touch its own payload. A positive force between
    // participants outside the same live reservation is a routing fault.
    fn predicted_conflict(&self) -> Result<Option<Value>, Error> {
        let f = self.world.preview_motion(&self.controls)?;
        if f.fault.is_some() || f.observations.get("body_contact_pairs_complete") != Some(&1.) {
            return Ok(Some(json!({"reason":"unverified_preview"})));
        }
        for (key, force) in &f.observations {
            let Some(pair) = key.strip_prefix("body_contact:") else {
                continue;
            };
            if *force <= 0. {
                continue;
            }
            let [a, b]: [String; 2] =
                serde_json::from_str(pair).map_err(|_| fail("Invalid contact pair"))?;
            if !self.participants.contains(&a) || !self.participants.contains(&b) {
                continue;
            }
            let allowed = self.slots.iter().any(|(id, s)| {
                let owns =
                    |body: &String| body == id || s.locks.contains(&format!("carrier/{body}"));
                s.active.is_some() && owns(&a) && owns(&b)
            });
            if !allowed {
                return Ok(Some(
                    json!({"reason":"predicted_contact","pair":[a,b],"force_n":force,"time_s":f.time_s}),
                ));
            }
        }
        Ok(None)
    }

    /// Advance in lockstep, stopping on the first fault. Only a completed
    /// retraction with current support evidence makes a slot reusable.
    pub fn advance(&mut self, steps: u32) -> Result<Vec<Value>, Error> {
        if self.blocked || !(1..=10000).contains(&steps) {
            return Err(fail("Blocked or invalid step count"));
        }
        if !self.waiting.is_empty() {
            self.schedule()?;
        }
        self.blocked = true;
        let mut results = Vec::new();
        for _ in 0..steps {
            let mut pending = BTreeMap::new();
            for (id, slot) in &mut self.slots {
                let Some(a) = &mut slot.active else { continue };
                let fractions = if a.returning.is_some() {
                    a.run.retract();
                    Map::new()
                } else {
                    a.run.prepare_lanes()
                };
                for axis in &slot.axes {
                    self.controls.insert(axis.clone(), a.run.controls[axis]);
                }
                pending.insert(id.clone(), fractions);
            }
            if pending.is_empty() {
                break;
            }
            if self.coordinated {
                if let Some(conflict) = self.predicted_conflict()? {
                    self.interlock = Some(conflict);
                    return Ok(results);
                }
            }
            let sample = self.world.step(&self.controls)?;
            let mut fault = false;
            let prior = results.len();
            for (id, fractions) in pending {
                let slot = self.slots.get_mut(&id).unwrap();
                let a = slot.active.as_mut().unwrap();
                let mut local = sample.clone();
                local.time_s -= a.start;
                a.run.accept_sample(local)?;
                let loads = std::slice::from_ref(&slot.opening);
                let result = a.update(fractions, loads, &slot.axes);
                match result {
                    Ok(false) => continue,
                    Err(e) => {
                        fault = true;
                        a.run.status = "faulted".into();
                        a.run.error = Some(e.to_string());
                    }
                    Ok(true) => {
                        let a = slot.active.take().unwrap();
                        let home = a.returning.unwrap();
                        let record = SessionResult {
                            request: a.request,
                            ledger: a.ledger,
                            report: home.report,
                            start: a.start,
                            error: None,
                        }
                        .finish(&a.run, loads, &self.previous)?;
                        if record["status"] != "dispatched" {
                            return Err(fail("Incomplete delivery"));
                        }
                        self.previous = record["digest"].as_str().unwrap().into();
                        slot.retired = Some(home.poses);
                        results.push(record);
                    }
                }
            }
            if fault {
                return Ok(results);
            }
            if prior != results.len() && !self.waiting.is_empty() {
                self.schedule()?;
                self.blocked = true;
            }
        }
        self.blocked = false;
        Ok(results)
    }
}

impl Active {
    fn update(
        &mut self,
        fractions: Map,
        loads: &[Opening],
        axes: &BTreeSet<String>,
    ) -> Result<bool, Error> {
        if let Some(home) = &mut self.returning {
            if self.run.feedback.time_s - home.start > 30. {
                return Err(fail("Retraction timeout"));
            }
            return self
                .run
                .settled_at_home(loads, &home.poses, Some(axes), &mut home.dwell);
        }
        self.run.finish_lanes(fractions)?;
        if self.run.status == "completed" {
            self.returning = Some(Returning {
                report: self.run.snapshot(),
                poses: self.run.outfeed(loads)?,
                start: self.run.feedback.time_s,
                dwell: 0.,
            });
        }
        Ok(false)
    }
}
