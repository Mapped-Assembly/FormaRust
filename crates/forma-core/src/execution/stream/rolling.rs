//! Concurrent single-load pipelines with independent admission boundaries.
use super::{fail, Delivery, Execution, Ledger, Map, Opening, SessionResult, SupplyWorld};
use crate::Error;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// A host capable of staging a replacement without touching live state.
pub trait RollingWorld: SupplyWorld {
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
struct Slot {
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
    /// Each task binds one free payload, a complete pipeline and exclusive drives.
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
            if !owners.is_disjoint(&axes) || !carriers.is_disjoint(&drives) {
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
        Ok(Self {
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
        json!({"time_s":feedback.time_s,"slots":slots,"blocked":self.blocked,"previous":self.previous,
            "fault_feedback":self.blocked.then_some(feedback)})
    }

    /// Refill exactly one released slot. No world time elapses at this boundary.
    pub fn supply(&mut self, id: &str, request: Delivery) -> Result<(), Error> {
        let slot = self.slots.get_mut(id).ok_or_else(|| fail("Unknown slot"))?;
        if self.blocked || slot.active.is_some() || request.sequence <= self.last {
            return Err(fail("Blocked, occupied or stale delivery"));
        }
        let loads = std::slice::from_ref(&slot.opening);
        let ledger = request.receive(loads)?;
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
        self.last = request.sequence;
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

    /// Advance in lockstep, stopping on the first fault. Only a completed
    /// retraction with current support evidence makes a slot reusable.
    pub fn advance(&mut self, steps: u32) -> Result<Vec<Value>, Error> {
        if self.blocked || !(1..=10000).contains(&steps) {
            return Err(fail("Blocked or invalid step count"));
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
            let sample = self.world.step(&self.controls)?;
            let mut fault = false;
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
