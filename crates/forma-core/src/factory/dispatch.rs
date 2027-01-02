//! A single reserved truck continues the measured dock jobs on the same ledger.
//! Only the executor supplies loading, travel and unloading times. No calendar job can
//! predict a shipment or drain the manifest after a failed physical run.
use super::{failure, simulate_with_ledger, Run, Transfer};
use crate::{
    identifier,
    lifecycle::{Action, Event, Exit, Ledger},
    Error,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

mod round_trips;
pub(crate) use round_trips::TripGates;

/// A projection from one observation. The scheduler releases a payload to
/// the truck at the dock. A local recipient takes it only at measured unpack.
struct Manifest {
    state: Value,
    ledger: Ledger,
    reservations: BTreeSet<String>,
    now: u32,
}

impl Manifest {
    fn apply(
        &mut self,
        operation: String,
        tick: u32,
        at: &str,
        action: Action,
    ) -> Result<(), Error> {
        self.ledger.apply(Event {
            operation,
            tick: tick.into(),
            at: at.into(),
            expected_revision: self.ledger.history().events.len() as u64,
            action,
        })?;
        Ok(())
    }

    fn finish(mut self, job: &str, truck: &str, status: &str) -> Value {
        if status == "completed" {
            self.state["completed"]
                .as_array_mut()
                .expect("scheduler job list")
                .push(json!(job));
        } else {
            self.state["running"][job] = json!({
                "locks": self.reservations, "resource": truck, "until": null,
            });
            self.state["status"] = json!(if matches!(status, "cancelled" | "faulted") {
                "reconciliation_required"
            } else {
                "awaiting_feedback"
            });
        }
        self.state["ledger"] = json!(self.ledger);
        self.state
    }
}

impl Transfer {
    /// Bind a closed manifest before motion. Transfer::bind has already checked
    /// the dock reservations, distinct payloads, carriers and opening inventory.
    pub(crate) fn validate_dispatch(&self, truck: &str, destination: &str) -> Result<(), Error> {
        self.validate_manifest(truck, destination, 1)
    }

    fn validate_manifest(&self, truck: &str, destination: &str, trips: usize) -> Result<(), Error> {
        identifier(truck, "truck_dispatch.truck")?;
        identifier(destination, "truck_dispatch.destination")?;
        let p = &self.project;
        let dock = self.dock_station(truck)?;
        let ids: BTreeSet<_> = self.ids().into_iter().collect();
        if self.pipeline.is_some()
            || !(2..=16).contains(&ids.len())
            || p.jobs.len() != ids.len()
            || p.initial.len() != trips * ids.len() + 1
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

    /// Reserve the operation names unique to a receiving bay. Outbound
    /// shipments do not use these operations and keep their original contract.
    pub(crate) fn validate_delivery(&self, truck: &str, destination: &str) -> Result<(), Error> {
        self.validate_dispatch(truck, destination)?;
        self.reserve_delivery_names()
    }

    fn reserve_delivery_names(&self) -> Result<(), Error> {
        let ids: BTreeSet<_> = self.ids().into_iter().collect();
        if ids.contains("delivery") {
            return Err(failure("MANIFEST", "delivery"));
        }
        for id in &ids {
            let unload = format!("unload/{id}");
            identifier(&unload, "truck_dispatch.unload")?;
            if ids.contains(&unload) {
                return Err(failure("MANIFEST", &unload));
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
        if (status == "completed") != departed.is_some() {
            return Err(failure("MANIFEST", "truck_dispatch.departure"));
        }
        let mut run = self.loaded_manifest(
            elapsed,
            receipts,
            truck,
            loads,
            departed.map(|t| (t, "exit")),
        )?;
        if let Some(t) = departed {
            if t != run.now {
                return Err(failure("MANIFEST", "truck_dispatch.departure"));
            }
            run.apply(
                "dispatch".into(),
                t,
                "exit",
                Action::Dispatch {
                    id: truck.into(),
                    reason: Exit::Shipment,
                    destination: destination.into(),
                },
            )?;
        }
        run.state["dispatch_tick"] = json!(departed);
        Ok(run.finish("dispatch", truck, status))
    }

    /// A local receiving bay keeps the truck and all cartons in active stock.
    /// Arrival transfers the container once. Each measured unload releases
    /// just that carton, even if a later transfer jams or is cancelled.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn delivery_snapshot(
        &self,
        status: &str,
        elapsed: f64,
        receipts: &[Value],
        truck: &str,
        destination: &str,
        loads: &BTreeMap<String, u32>,
        arrival: Option<u32>,
        unloads: &BTreeMap<String, u32>,
    ) -> Result<Value, Error> {
        if status == "completed" && unloads.len() != self.project.jobs.len() {
            return Err(failure("MANIFEST", "truck_dispatch.delivery"));
        }
        let mut run = self.loaded_manifest(
            elapsed,
            receipts,
            truck,
            loads,
            arrival.map(|t| (t, destination)),
        )?;
        let mut gates = BTreeMap::new();
        let mut unpacks = Vec::new();
        for job in &self.project.jobs {
            let Action::Transfer { id, .. } = &job.action else {
                return Err(failure("TRANSFER", &job.id));
            };
            let measured = unloads.get(&job.id).copied();
            gates.insert(&job.id, measured);
            if let Some(t) = measured {
                if arrival.is_none_or(|at| t <= at) || t > run.now {
                    return Err(failure("TIME", &job.id));
                }
                unpacks.push((t, &job.id, id));
            }
        }
        if unpacks.len() != unloads.len() {
            return Err(failure("MANIFEST", "truck_dispatch.unloads"));
        }
        unpacks.sort_unstable();
        for (t, job, id) in unpacks {
            run.apply(
                format!("unload/{job}"),
                t,
                destination,
                Action::Unpack {
                    id: id.clone(),
                    container: truck.into(),
                },
            )?;
            run.reservations.remove(&format!("entity/{id}"));
        }
        run.state["dispatch_tick"] = Value::Null;
        run.state["arrival_tick"] = json!(arrival);
        run.state["unload_gates"] = json!(gates);
        Ok(run.finish("delivery", truck, status))
    }

    /// Replay the common measured dock and loading history. Haul is one
    /// container transfer, committed only after every pack has been verified.
    fn loaded_manifest(
        &self,
        elapsed: f64,
        receipts: &[Value],
        truck: &str,
        loads: &BTreeMap<String, u32>,
        haul: Option<(u32, &str)>,
    ) -> Result<Manifest, Error> {
        let now = super::measured_tick(elapsed, 0);
        let gates = self.receipt_gates(elapsed, receipts, true)?;
        let last_dock = gates.values().flatten().copied().max().unwrap_or_default();
        if !elapsed.is_finite()
            || elapsed < 0.
            || (!loads.is_empty() && receipts.len() != gates.len())
            || haul.is_some_and(|(t, _)| t > now || loads.len() != gates.len())
        {
            return Err(failure("MANIFEST", "truck_dispatch.departure"));
        }
        let (mut state, ledger) = simulate_with_ledger(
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
                if t <= last_dock || t > now || haul.is_some_and(|(end, _)| t >= end) {
                    return Err(failure("TIME", &job.id));
                }
                packs.push((t, &job.id, id));
            }
        }
        if packs.len() != loads.len() {
            return Err(failure("MANIFEST", "truck_dispatch.loads"));
        }
        state["gates"] = json!(gates);
        state["load_gates"] = json!(load_gates);
        state["run_sha256"] = json!(self.digest);
        let mut run = Manifest {
            state,
            ledger,
            reservations,
            now,
        };
        // A single sample can release several cartons. Break ties by dock job.
        packs.sort_unstable();
        for (t, job, id) in packs {
            run.apply(
                format!("load/{job}"),
                t,
                dock,
                Action::Pack {
                    id: id.clone(),
                    container: truck.into(),
                },
            )?;
        }
        if let Some((t, to)) = haul {
            run.apply(
                "haul".into(),
                t,
                dock,
                Action::Transfer {
                    id: truck.into(),
                    carrier: truck.into(),
                    to: to.into(),
                    evidence: format!("mujoco/{}/haul", self.digest),
                },
            )?;
        }
        Ok(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::History;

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
    fn dock_gates_and_manifest_agree_across_millisecond_boundaries() {
        let line = fixture();
        let opening = line
            .loaded_manifest(0., &[], "van", &BTreeMap::new(), None)
            .unwrap();
        assert_eq!(opening.now, 0);
        assert_eq!(opening.state["tick"], 0);
        for (elapsed, expected) in [
            (0.999999999999, 1000),
            (1., 1000),
            (1.000000000001, 1000),
            (1.000000001, 1001),
            (1.00025, 1001),
        ] {
            let mut measured = receipts();
            measured[1]["time_s"] = json!(elapsed);
            let manifest = line
                .loaded_manifest(elapsed, &measured, "van", &BTreeMap::new(), None)
                .unwrap();
            assert_eq!(manifest.now, expected);
            assert_eq!(manifest.state["gates"]["west"], expected);
            assert_eq!(
                manifest.ledger.history().events[1].tick,
                u64::from(expected)
            );
            let terminal = line.snapshot("completed", elapsed, &measured);
            assert_eq!(terminal["tick"], expected);
            assert_eq!(terminal["gates"]["west"], expected);
        }
        // The calendar cannot advance to a future virtual deadline.
        assert_eq!(line.snapshot("running", 1.00025, &[])["tick"], 1000);
        let mut early = receipts();
        early[0]["time_s"] = json!(1e-12);
        assert_eq!(
            line.receipt_gates(1., &early, true).unwrap()["east"],
            Some(1)
        );
        early[0]["time_s"] = json!(0.);
        assert!(line.receipt_gates(1., &early, true).is_err());
    }

    fn shuttle() -> (Transfer, [TripGates; 2]) {
        let mut line = fixture();
        for id in ["C", "D"] {
            let mut next = line.project.initial[1].clone();
            next.entity.id = id.into();
            next.source = id.into();
            line.project.initial.push(next);
        }
        let trips = [("A", "B", 0u32), ("C", "D", 5000)].map(|(west, east, start)| {
            let pair =
                |t: u32| BTreeMap::from([("east".into(), start + t), ("west".into(), start + t)]);
            TripGates {
                payloads: BTreeMap::from([
                    ("east".into(), east.into()),
                    ("west".into(), west.into()),
                ]),
                dock: if start == 0 {
                    BTreeMap::new()
                } else {
                    pair(1000)
                },
                loads: pair(2000),
                arrival: Some(start + 3000),
                unloads: pair(4000),
                returned: Some(start + 5000),
            }
        });
        (line, trips)
    }

    #[test]
    fn returns_use_one_replayable_ledger_and_distinct_infeed_stock() {
        let (line, trips) = shuttle();
        let batches = trips.each_ref().map(|t| t.payloads.clone());
        line.validate_round_trips("van", "yard", &batches).unwrap();
        let read = || {
            line.round_trip_snapshot("completed", 10., &receipts(), "van", "yard", &trips)
                .unwrap()
        };
        let state = read();
        assert_eq!(read(), state);
        assert_eq!(state["running"], json!({}));
        assert_eq!(state["trips"][0]["dock"], json!({"east":500,"west":1000}));
        assert_eq!(state["return_tick"], 10000);
        let ledger = &state["ledger"];
        assert_eq!(
            ledger["active"],
            json!({
                "A":{"at":"yard"}, "B":{"at":"yard"}, "C":{"at":"yard"}, "D":{"at":"yard"},
                "van":{"at":"dock"}
            })
        );
        let events = &ledger["history"]["events"];
        assert_eq!(events.as_array().unwrap().len(), 16);
        assert_eq!(events[7]["operation"], "return");
        assert_eq!(events[8]["operation"], "trip/2/east");
        assert_eq!(events[8]["action"]["id"], "D");
        assert_eq!(events[15]["operation"], "trip/2/return");
        let replay =
            Ledger::replay(serde_json::from_value(ledger["history"].clone()).unwrap()).unwrap();
        assert_eq!(json!(replay), *ledger);
    }

    #[test]
    fn a_failed_return_or_reload_never_erases_the_prior_delivery() {
        let (line, mut trips) = shuttle();
        trips[1] = TripGates {
            payloads: trips[1].payloads.clone(),
            ..TripGates::default()
        };
        trips[0].returned = None;
        let read = |records: &[TripGates]| {
            line.round_trip_snapshot("cancelled", 6., &receipts(), "van", "yard", records)
                .unwrap()
        };
        let missed = read(&trips);
        assert_eq!(missed["status"], "reconciliation_required");
        assert_eq!(missed["ledger"]["active"]["van"], json!({"at":"yard"}));
        assert_eq!(
            missed["running"]["delivery"]["locks"],
            json!(["entity/C", "entity/D", "entity/van"])
        );
        trips[0].returned = Some(5000);
        trips[1].dock.insert("west".into(), 6000);
        let jam = read(&trips);
        assert_eq!(
            jam["ledger"]["active"],
            json!({
                "A":{"at":"yard"}, "B":{"at":"yard"}, "C":{"at":"dock"}, "D":{"at":"infeed"},
                "van":{"at":"dock"}
            })
        );
        assert_eq!(jam["gates"], json!({"east":null,"west":6000}));
        assert_eq!(jam["running"]["delivery"], missed["running"]["delivery"]);
        assert_eq!(
            &jam["ledger"]["history"]["events"].as_array().unwrap()[..7],
            missed["ledger"]["history"]["events"].as_array().unwrap()
        );
    }

    #[test]
    fn reload_rejects_aliases_missing_and_surplus_stock() {
        let (mut line, trips) = shuttle();
        let batches = trips.each_ref().map(|t| t.payloads.clone());
        let check = |line: &Transfer, batches: &[_]| {
            line.validate_round_trips("van", "yard", batches).is_err()
        };
        let mut swapped = batches.clone();
        swapped.swap(0, 1);
        assert!(check(&line, &swapped));
        for invalid in ["A", "D", "van", "unknown"] {
            let mut broken = batches.clone();
            broken[1].insert("west".into(), invalid.into());
            assert!(check(&line, &broken));
        }
        line.project.initial.last_mut().unwrap().at = "yard".into();
        assert!(check(&line, &batches));
        line.project.initial.pop();
        assert!(check(&line, &batches));
        assert!(check(&line, &batches[..1]));
    }

    #[test]
    fn round_trips_reject_early_credit_and_incomplete_returns() {
        let (line, trips) = shuttle();
        let invalid = |change: fn(&mut [TripGates; 2])| {
            let mut broken = trips.clone();
            change(&mut broken);
            assert!(line
                .round_trip_snapshot("completed", 10., &receipts(), "van", "yard", &broken)
                .is_err());
        };
        invalid(|r| r[0].returned = None);
        invalid(|r| r[0].returned = Some(4000));
        invalid(|r| r[0].returned = Some(6000));
        invalid(|r| r[1].dock.clear());
        invalid(|r| {
            r[1].loads.remove("east");
        });
        invalid(|r| r[1].arrival = Some(7000));
        invalid(|r| r[1].arrival = Some(9000));
        invalid(|r| r[1].unloads.clear());
        invalid(|r| r[1].returned = None);
        invalid(|r| r[1].returned = Some(10001));
    }

    fn delivery(
        line: &Transfer,
        status: &str,
        arrival: Option<u32>,
        unloads: &[(&str, u32)],
    ) -> Result<Value, Error> {
        line.validate_delivery("van", "yard")?;
        line.delivery_snapshot(
            status,
            4.,
            &receipts(),
            "van",
            "yard",
            &BTreeMap::from([("east".into(), 2000), ("west".into(), 2100)]),
            arrival,
            &unloads
                .iter()
                .map(|&(job, t)| (job.to_owned(), t))
                .collect(),
        )
    }

    #[test]
    fn delivery_replays_measured_handoffs_without_retiring_any_stock() {
        let line = fixture();
        let read = || {
            delivery(
                &line,
                "completed",
                Some(3000),
                &[("east", 3900), ("west", 3600)],
            )
            .unwrap()
        };
        let state = read();
        assert_eq!(state, read());
        assert_eq!(state["status"], "complete");
        assert_eq!(state["running"], json!({}));
        assert_eq!(state["completed"], json!(["east", "west", "delivery"]));
        assert_eq!(state["arrival_tick"], 3000);
        assert_eq!(state["dispatch_tick"], Value::Null);
        assert_eq!(state["unload_gates"], json!({"east":3900,"west":3600}));
        let ledger = &state["ledger"];
        assert_eq!(
            ledger["active"],
            json!({"A":{"at":"yard"},"B":{"at":"yard"},"van":{"at":"yard"}})
        );
        let events = &ledger["history"]["events"];
        assert_eq!(events.as_array().unwrap().len(), 7);
        assert_eq!(
            events[4],
            json!({
                "operation":"haul", "expected_revision":4, "at":"dock", "tick":3000,
                "action":{"kind":"transfer","carrier":"van","id":"van","to":"yard",
                    "evidence":format!("mujoco/{}/haul", line.digest)}
            })
        );
        assert_eq!(
            events[5],
            json!({
                "operation":"unload/west", "expected_revision":5, "at":"yard", "tick":3600,
                "action":{"kind":"unpack","id":"A","container":"van"}
            })
        );
        assert_eq!(events[6]["operation"], "unload/east");
        let replay =
            Ledger::replay(serde_json::from_value(ledger["history"].clone()).unwrap()).unwrap();
        assert_eq!(json!(replay), *ledger);
        for id in ["A", "B", "van"] {
            let record = replay.record(id).unwrap();
            assert_eq!(record.retired, None);
            assert!(record.contents.is_empty());
        }
    }

    #[test]
    fn delivery_only_releases_confirmed_unloads_on_an_interrupted_run() {
        let line = fixture();
        let en_route = delivery(&line, "faulted", None, &[]).unwrap();
        assert_eq!(en_route["arrival_tick"], Value::Null);
        assert_eq!(
            en_route["ledger"]["history"]["events"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        assert_eq!(
            en_route["ledger"]["active"],
            json!({"A":{"inside":"van"},"B":{"inside":"van"},"van":{"at":"dock"}})
        );
        let arrived = delivery(&line, "running", Some(3000), &[]).unwrap();
        assert_eq!(arrived["status"], "awaiting_feedback");
        assert_eq!(arrived["ledger"]["active"]["van"], json!({"at":"yard"}));
        for pending in [&en_route, &arrived] {
            assert_eq!(pending["unload_gates"], json!({"east":null,"west":null}));
            assert_eq!(
                pending["running"]["delivery"]["locks"],
                json!(["entity/A", "entity/B", "entity/van"])
            );
        }
        let held = delivery(&line, "cancelled", Some(3000), &[("east", 3500)]).unwrap();
        assert_eq!(held["status"], "reconciliation_required");
        assert_eq!(held["unload_gates"], json!({"east":3500,"west":null}));
        assert_eq!(held["completed"], json!(["east", "west"]));
        assert_eq!(
            held["running"]["delivery"]["locks"],
            json!(["entity/A", "entity/van"])
        );
        assert_eq!(held["ledger"]["entities"]["van"]["contents"], json!(["A"]));
        assert_eq!(
            held["ledger"]["active"],
            json!({"A":{"inside":"van"},"B":{"at":"yard"},"van":{"at":"yard"}})
        );
    }

    #[test]
    fn delivery_requires_the_full_load_before_arrival_and_bounded_unload_times() {
        let line = fixture();
        assert!(line
            .delivery_snapshot(
                "running",
                4.,
                &receipts(),
                "van",
                "yard",
                &BTreeMap::from([("east".into(), 2000)]),
                Some(3000),
                &BTreeMap::new(),
            )
            .is_err());
        assert!(delivery(&line, "running", Some(2100), &[]).is_err());
        assert!(delivery(&line, "running", Some(4100), &[]).is_err());
        let partial = [("east", 3500)];
        assert!(delivery(&line, "running", None, &partial).is_err());
        assert!(delivery(&line, "running", Some(3500), &partial).is_err());
        assert!(delivery(&line, "running", Some(3000), &[("east", 4100)]).is_err());
        assert!(delivery(&line, "completed", Some(3000), &partial).is_err());
        assert!(delivery(
            &line,
            "completed",
            Some(3000),
            &[("east", 3500), ("fake", 3600)]
        )
        .is_err());
    }

    #[test]
    fn delivery_reserves_its_operation_names_only_for_local_handoffs() {
        for conflict in ["delivery", "unload/east"] {
            let mut line = fixture();
            line.job = conflict.into();
            line.project.jobs[1].id = conflict.into();
            line.validate_dispatch("van", "yard").unwrap();
            assert!(line.validate_delivery("van", "yard").is_err());
        }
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
