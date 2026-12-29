//! A single reserved truck continues the measured dock jobs on the same ledger.
//! Only the executor supplies load and departure times. No calendar job can
//! predict a shipment or drain the manifest after a failed physical run.
use super::{failure, simulate_with_ledger, Run, Transfer};
use crate::{
    identifier,
    lifecycle::{Action, Event, Exit},
    Error,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

impl Transfer {
    /// Bind a closed manifest before motion. Transfer::bind has already checked
    /// the dock reservations, distinct payloads, carriers and opening inventory.
    pub(crate) fn validate_dispatch(&self, truck: &str, destination: &str) -> Result<(), Error> {
        identifier(truck, "truck_dispatch.truck")?;
        identifier(destination, "truck_dispatch.destination")?;
        let p = &self.project;
        let dock = self.dock_station(truck)?;
        let ids: BTreeSet<_> = self.ids().into_iter().collect();
        if self.pipeline.is_some()
            || !(2..=16).contains(&ids.len())
            || p.jobs.len() != ids.len()
            || p.initial.len() != ids.len() + 1
            || p.resources.len() != ids.len()
            || dock == "exit"
            || destination == dock
            || ids.contains("haul")
            || ids.contains("dispatch")
            || p.initial.iter().any(|stock| {
                ids.contains(&stock.entity.id) || p.resources.contains_key(&stock.entity.id)
            })
        {
            return Err(failure("MANIFEST", "truck_dispatch"));
        }
        for job in &p.jobs {
            let Action::Transfer { id, to, .. } = &job.action else {
                return Err(failure("TRANSFER", &job.id));
            };
            // No timed work, extra cargo or collision with generated operation IDs.
            let load = format!("load/{}", job.id);
            identifier(&load, "truck_dispatch.load")?;
            if !ids.contains(&job.id)
                || ids.contains(&load)
                || id == truck
                || to != dock
                || p.resources.get(&job.resource) != Some(&1)
            {
                return Err(failure("MANIFEST", &job.id));
            }
        }
        Ok(())
    }

    fn dock_station(&self, truck: &str) -> Result<&str, Error> {
        self.project
            .initial
            .iter()
            .find(|stock| stock.entity.id == truck)
            .map(|stock| stock.at.as_str())
            .ok_or_else(|| failure("MANIFEST", "truck_dispatch.truck"))
    }

    /// Project one immutable observation. Repeated reads reconstruct the same
    /// history and never turn an interrupted trip into a second shipment.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dispatch_snapshot(
        &self,
        status: &str,
        elapsed: f64,
        receipts: &[Value],
        truck: &str,
        destination: &str,
        loads: &BTreeMap<String, u32>,
        departed: Option<u32>,
    ) -> Result<Value, Error> {
        let tick = |secs: f64| (secs * 1000.0 - 1e-7).ceil() as u32;
        let now = tick(elapsed);
        let mut gates: BTreeMap<_, _> = self.ids().into_iter().map(|id| (id, None)).collect();
        let mut last_dock = 0;
        for r in receipts {
            let id = r["job"].as_str().ok_or_else(|| failure("RECEIPT", "job"))?;
            let gate = gates.get_mut(id).ok_or_else(|| failure("RECEIPT", id))?;
            let t = tick(r["time_s"].as_f64().ok_or_else(|| failure("TIME", id))?);
            if r["status"] != "completed"
                || r["action_id"] != id
                || t == 0
                || t < last_dock
                || t > now
                || gate.is_some()
            {
                return Err(failure("RECEIPT", id));
            }
            *gate = Some(t);
            last_dock = t;
        }
        if !elapsed.is_finite()
            || elapsed < 0.
            || (!loads.is_empty() && receipts.len() != gates.len())
            || (status == "completed") != departed.is_some()
            || departed.is_some_and(|t| t != now || loads.len() != gates.len())
        {
            return Err(failure("MANIFEST", "truck_dispatch.departure"));
        }
        let (mut state, mut ledger) = simulate_with_ledger(
            Run {
                project: self.project.clone(),
                until: now,
                inputs: vec![],
            },
            Some(&gates),
        )?;
        let dock = self.dock_station(truck)?;
        let mut load_gates = BTreeMap::new();
        let mut reservations = BTreeSet::from([format!("entity/{truck}")]);
        let mut packs = Vec::new();
        for job in &self.project.jobs {
            let Action::Transfer { id, .. } = &job.action else {
                return Err(failure("TRANSFER", &job.id));
            };
            if gates[&job.id].is_some() {
                reservations.insert(format!("entity/{id}"));
            }
            let measured = loads.get(&job.id).copied();
            load_gates.insert(&job.id, measured);
            if let Some(t) = measured {
                if t <= last_dock || t > now || departed.is_some_and(|end| t >= end) {
                    return Err(failure("TIME", &job.id));
                }
                packs.push((t, &job.id, id));
            }
        }
        if packs.len() != loads.len() {
            return Err(failure("MANIFEST", "truck_dispatch.loads"));
        }
        // A single sample can release several cartons. Break ties by dock job.
        packs.sort_unstable();
        let mut commit = |operation: String, tick: u32, at: &str, action: Action| {
            ledger.apply(Event {
                operation,
                tick: tick.into(),
                at: at.into(),
                expected_revision: ledger.history().events.len() as u64,
                action,
            })
        };
        for (t, job, id) in packs {
            commit(
                format!("load/{job}"),
                t,
                dock,
                Action::Pack {
                    id: id.clone(),
                    container: truck.into(),
                },
            )?;
        }
        if let Some(t) = departed {
            commit(
                "haul".into(),
                t,
                dock,
                Action::Transfer {
                    id: truck.into(),
                    carrier: truck.into(),
                    to: "exit".into(),
                    evidence: format!("mujoco/{}/haul", self.digest),
                },
            )?;
            commit(
                "dispatch".into(),
                t,
                "exit",
                Action::Dispatch {
                    id: truck.into(),
                    reason: Exit::Shipment,
                    destination: destination.into(),
                },
            )?;
            state["completed"]
                .as_array_mut()
                .expect("scheduler job list")
                .push(json!("dispatch"));
        } else {
            // The dock scheduler still holds undelivered items. Its inventory
            // locks pass directly to the truck after each validated handoff.
            state["running"]["dispatch"] = json!({
                "locks": reservations, "resource": truck, "until": null,
            });
            state["status"] = json!(if matches!(status, "cancelled" | "faulted") {
                "reconciliation_required"
            } else {
                "awaiting_feedback"
            });
        }
        state["gates"] = json!(gates);
        state["load_gates"] = json!(load_gates);
        state["dispatch_tick"] = json!(departed);
        state["run_sha256"] = json!(self.digest);
        state["ledger"] = json!(ledger);
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::{History, Ledger};

    fn fixture() -> Transfer {
        let opening = |item: &str, at: &str| {
            json!({"source":item,"at":at,"entity":{"id":item,
                "components":[{"quantity":1,"unit":"piece","material":item}]}})
        };
        let shuttle = |job: &str, id: &str| {
            json!({"id":job,"resource":job,"at":"infeed","duration":0,
                "action":{"kind":"transfer","carrier":job,"evidence":"mujoco",
                    "id":id,"to":"dock"}})
        };
        let task = json!({"factory":{"job":"west","parallel":["east"],"project":{
            "name":"line","version":1,"resources":{"west":1,"east":1},
            "initial":[opening("van","dock"),opening("A","infeed"),opening("B","infeed")],
            "jobs":[shuttle("east","B"),shuttle("west","A")]}}});
        let binding = Transfer::bind(&task, &json!({})).unwrap().0;
        binding.validate_dispatch("van", "yard").unwrap();
        binding
    }

    fn receipts() -> [Value; 2] {
        [("east", 0.5), ("west", 1.)]
            .map(|(id, time)| json!({"status":"completed","job":id,"action_id":id,"time_s":time}))
    }

    #[test]
    fn dispatch_replays_in_measurement_order_and_retires_the_whole_manifest_once() {
        let line = fixture();
        let loads = BTreeMap::from([("east".into(), 2300), ("west".into(), 2000)]);
        let read = || {
            line.dispatch_snapshot(
                "completed",
                3.,
                &receipts(),
                "van",
                "yard",
                &loads,
                Some(3000),
            )
            .unwrap()
        };
        let state = read();
        assert_eq!(state, read());
        assert_eq!(state["status"], "complete");
        assert_eq!(state["running"], json!({}));
        assert_eq!(state["dispatch_tick"], 3000);
        let ledger = &state["ledger"];
        let history: History = serde_json::from_value(ledger["history"].clone()).unwrap();
        let events = &history.events;
        assert_eq!(events.len(), 6);
        assert_eq!(events[2].operation, "load/west");
        assert_eq!(events[3].operation, "load/east");
        assert_eq!(
            ledger["history"]["events"][4]["action"]["evidence"],
            format!("mujoco/{}/haul", line.digest)
        );
        assert_eq!(events[5].operation, "dispatch");
        let replay = Ledger::replay(history).unwrap();
        assert!(replay.active().is_empty());
        for id in ["A", "B", "van"] {
            assert_eq!(replay.record(id).unwrap().retired, Some(6));
        }
    }

    #[test]
    fn dispatch_retains_the_last_confirmed_placement_and_reservation() {
        let line = fixture();
        let partial = line
            .dispatch_snapshot(
                "cancelled",
                0.6,
                &receipts()[..1],
                "van",
                "yard",
                &BTreeMap::new(),
                None,
            )
            .unwrap();
        assert_eq!(partial["running"]["west"]["locks"], json!(["entity/A"]));
        assert_eq!(
            partial["running"]["dispatch"]["locks"],
            json!(["entity/B", "entity/van"])
        );
        let loads = BTreeMap::from([("east".into(), 2100)]);
        let held = line
            .dispatch_snapshot("faulted", 4., &receipts(), "van", "yard", &loads, None)
            .unwrap();
        assert_eq!(held["status"], "reconciliation_required");
        assert_eq!(held["dispatch_tick"], Value::Null);
        assert_eq!(held["load_gates"], json!({"east":2100, "west":null}));
        assert_eq!(
            held["ledger"]["active"],
            json!({"A":{"at":"dock"},"B":{"inside":"van"},"van":{"at":"dock"}})
        );
        assert_eq!(
            held["ledger"]["history"]["events"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }

    #[test]
    fn dispatch_rejects_an_incomplete_or_stale_handoff() {
        let line = fixture();
        let check = |docks: &[Value], times: [u32; 2], departed: u32| {
            let loads = BTreeMap::from([("east".into(), times[0]), ("west".into(), times[1])]);
            line.dispatch_snapshot(
                "completed",
                3.,
                docks,
                "van",
                "yard",
                &loads,
                Some(departed),
            )
        };
        assert!(check(&receipts()[..1], [2000, 2100], 3000).is_err());
        assert!(check(&receipts(), [1000, 2100], 3000).is_err());
        assert!(check(&receipts(), [2000, 3000], 3000).is_err());
        assert!(check(&receipts(), [2000, 2100], 2900).is_err());
        let [east, _] = receipts();
        assert!(check(&[east.clone(), east], [2000, 2100], 3000).is_err());
        let loads = BTreeMap::from([("east".into(), 2000)]);
        assert!(line
            .dispatch_snapshot(
                "completed",
                3.,
                &receipts(),
                "van",
                "yard",
                &loads,
                Some(3000)
            )
            .is_err());
    }

    #[test]
    fn dispatch_excludes_another_job_or_another_truck() {
        let mut line = fixture();
        assert!(line.validate_dispatch("A", "yard").is_err());
        assert!(line.validate_dispatch("missing", "yard").is_err());
        let mut extra = line.project.initial[0].clone();
        extra.entity.id = "unused".into();
        line.project.initial.push(extra);
        assert!(line.validate_dispatch("van", "yard").is_err());
        line.project.initial.pop();
        line.project.resources.insert("east".into(), 2);
        assert!(line.validate_dispatch("van", "yard").is_err());
        line.project.resources.insert("east".into(), 1);
        let mut duplicate = line.clone();
        duplicate.job = "load/east".into();
        duplicate.project.jobs[1].id = duplicate.job.clone();
        assert!(duplicate.validate_dispatch("van", "yard").is_err());
        let mut other = line.project.jobs[0].clone();
        other.id = "early".into();
        other.duration = 1;
        other.action = Action::Dispatch {
            id: "B".into(),
            reason: Exit::Shipment,
            destination: "yard".into(),
        };
        line.project.jobs.push(other);
        assert!(line.validate_dispatch("van", "yard").is_err());
    }
}
