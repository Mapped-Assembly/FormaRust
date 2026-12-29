//! Reuse the truck, never a carton or a release. All batches are drawn from
//! the opening stock. Only observed gates can advance this single history.
use super::{failure, identifier, json, Action, BTreeMap, Error, Manifest, Transfer, Value};
use serde::Serialize;

type Gates = BTreeMap<String, u32>;
type Batch = BTreeMap<String, String>;

/// The executor fills these clocks once. The initial dock comes from the
/// machine receipts, so no caller can substitute a second set of times.
#[derive(Clone, Default, Serialize)]
pub(crate) struct TripGates {
    pub payloads: Batch,
    pub dock: Gates,
    pub loads: Gates,
    pub arrival: Option<u32>,
    pub unloads: Gates,
    pub returned: Option<u32>,
}

impl Transfer {
    pub(crate) fn validate_round_trips(
        &self,
        truck: &str,
        destination: &str,
        batches: &[Batch],
    ) -> Result<(), Error> {
        self.validate_manifest(truck, destination, batches.len())?;
        self.reserve_delivery_names()?;
        for job in &self.project.jobs {
            // Replenishment uses this lane's original carrier and station.
            // Reserve the generated namespace before the first drive.
            if job.id == "return" || job.id.starts_with("trip/") || job.at == destination {
                return Err(failure("MANIFEST", &job.id));
            }
            identifier(
                &format!("mujoco/{}/trip/{}/{}", self.digest, batches.len(), job.id),
                "truck_dispatch.reload",
            )?;
        }
        self.check_batches(truck, batches.iter())
    }

    fn check_batches<'a>(
        &self,
        truck: &str,
        batches: impl ExactSizeIterator<Item = &'a Batch>,
    ) -> Result<(), Error> {
        if !(2..=3).contains(&batches.len()) {
            return Err(failure("MANIFEST", "truck_dispatch.trips"));
        }
        let mut opening: BTreeMap<_, _> = self
            .project
            .initial
            .iter()
            .map(|s| (s.entity.id.as_str(), s.at.as_str()))
            .collect();
        if opening.len() != self.project.initial.len() || opening.remove(truck).is_none() {
            return Err(failure("MANIFEST", "truck_dispatch.truck"));
        }
        for (index, batch) in batches.enumerate() {
            if batch.len() != self.project.jobs.len() {
                return Err(failure("MANIFEST", "truck_dispatch.payloads"));
            }
            for job in &self.project.jobs {
                let Action::Transfer { id, .. } = &job.action else {
                    return Err(failure("TRANSFER", &job.id));
                };
                let item = batch
                    .get(&job.id)
                    .ok_or_else(|| failure("MANIFEST", &job.id))?;
                if index == 0 && item != id
                    || opening.remove(item.as_str()) != Some(job.at.as_str())
                {
                    return Err(failure("MANIFEST", item));
                }
            }
        }
        if !opening.is_empty() {
            return Err(failure("MANIFEST", "truck_dispatch.payloads"));
        }
        Ok(())
    }

    /// Project a prefix of the physical history. A read during a failed return
    /// keeps released stock at receiving and the truck locked there. No later
    /// batch can use the dock until an empty return has actually settled.
    pub(crate) fn round_trip_snapshot(
        &self,
        status: &str,
        elapsed: f64,
        receipts: &[Value],
        truck: &str,
        destination: &str,
        trips: &[TripGates],
    ) -> Result<Value, Error> {
        self.check_batches(truck, trips.iter().map(|t| &t.payloads))?;
        let mut trips = trips.to_vec();
        let first = &mut trips[0];
        if !first.dock.is_empty() {
            return Err(failure("RECEIPT", "truck_dispatch.dock"));
        }
        let mut run = self.loaded_manifest(
            elapsed,
            receipts,
            truck,
            &first.loads,
            first.arrival.map(|t| (t, destination)),
        )?;
        for event in &run.ledger.history().events {
            if first.payloads.contains_key(&event.operation) {
                first
                    .dock
                    .insert(event.operation.clone(), event.tick as u32);
            }
        }
        // The first shuttles already own their active reservations. All queued
        // stock is exclusive to this route from the time it is bound.
        for trip in &trips[1..] {
            run.reservations
                .extend(trip.payloads.values().map(|item| format!("entity/{item}")));
        }
        let dock = self.dock_station(truck)?;
        let mut prior = None;
        let mut current = 0;
        for (index, trip) in trips.iter().enumerate() {
            let prefix = if index == 0 {
                String::new()
            } else {
                format!("trip/{}/", index + 1)
            };
            if index > 0 {
                run.reload(self, trip, &prefix, truck, destination, prior)?;
            }
            for (t, job, item) in trip.ordered(&trip.unloads, trip.arrival, run.now)? {
                run.apply(
                    format!("{prefix}unload/{job}"),
                    t,
                    destination,
                    Action::Unpack {
                        id: item.into(),
                        container: truck.into(),
                    },
                )?;
                run.reservations.remove(&format!("entity/{item}"));
            }
            if let Some(t) = trip.returned {
                trip.require_all(&trip.unloads, t, run.now)?;
                run.apply(
                    format!("{prefix}return"),
                    t,
                    destination,
                    Action::Transfer {
                        id: truck.into(),
                        carrier: truck.into(),
                        to: dock.into(),
                        evidence: format!("mujoco/{}/{prefix}return", self.digest),
                    },
                )?;
                current = (index + 1).min(trips.len() - 1);
            }
            prior = trip.returned;
        }
        if (status == "completed") != prior.is_some() || prior.is_some_and(|t| t != run.now) {
            return Err(failure("MANIFEST", "truck_dispatch.return"));
        }
        let trip = &trips[current];
        let full = |gates: &Gates| -> Value {
            trip.payloads
                .keys()
                .map(|job| (job.clone(), json!(gates.get(job))))
                .collect()
        };
        run.state["gates"] = full(&trip.dock);
        run.state["load_gates"] = full(&trip.loads);
        run.state["arrival_tick"] = json!(trip.arrival);
        run.state["unload_gates"] = full(&trip.unloads);
        run.state["return_tick"] = json!(trip.returned);
        run.state["dispatch_tick"] = Value::Null;
        run.state["trips"] = json!(trips);
        Ok(run.finish("delivery", truck, status))
    }
}

impl TripGates {
    /// Order independent releases by measured time, breaking ties by lane.
    fn ordered<'a>(
        &'a self,
        gates: &'a Gates,
        after: Option<u32>,
        now: u32,
    ) -> Result<Vec<(u32, &'a str, &'a str)>, Error> {
        let mut events = Vec::with_capacity(gates.len());
        for (job, &t) in gates {
            let id = self
                .payloads
                .get(job)
                .ok_or_else(|| failure("MANIFEST", job))?;
            if after.is_none_or(|start| t <= start) || t > now {
                return Err(failure("TIME", job));
            }
            events.push((t, job.as_str(), id.as_str()));
        }
        events.sort_unstable();
        Ok(events)
    }

    fn require_all(&self, gates: &Gates, t: u32, now: u32) -> Result<(), Error> {
        if gates.len() != self.payloads.len() || t > now || gates.values().any(|&at| at >= t) {
            return Err(failure("TIME", "truck_dispatch.trips"));
        }
        Ok(())
    }
}

impl Manifest {
    fn reload(
        &mut self,
        line: &Transfer,
        trip: &TripGates,
        prefix: &str,
        truck: &str,
        destination: &str,
        returned: Option<u32>,
    ) -> Result<(), Error> {
        let dock = line.dock_station(truck)?;
        for (t, job, item) in trip.ordered(&trip.dock, returned, self.now)? {
            let lane = line
                .project
                .jobs
                .iter()
                .find(|j| j.id == job)
                .expect("bound lane");
            self.apply(
                format!("{prefix}{job}"),
                t,
                &lane.at,
                Action::Transfer {
                    id: item.into(),
                    carrier: lane.resource.clone(),
                    to: dock.into(),
                    evidence: format!("mujoco/{}/{prefix}{job}", line.digest),
                },
            )?;
        }
        let ready = (trip.dock.len() == trip.payloads.len())
            .then(|| trip.dock.values().max().copied())
            .flatten();
        for (t, job, item) in trip.ordered(&trip.loads, ready, self.now)? {
            self.apply(
                format!("{prefix}load/{job}"),
                t,
                dock,
                Action::Pack {
                    id: item.into(),
                    container: truck.into(),
                },
            )?;
        }
        if let Some(t) = trip.arrival {
            trip.require_all(&trip.loads, t, self.now)?;
            self.apply(
                format!("{prefix}haul"),
                t,
                dock,
                Action::Transfer {
                    id: truck.into(),
                    carrier: truck.into(),
                    to: destination.into(),
                    evidence: format!("mujoco/{}/{prefix}haul", line.digest),
                },
            )?;
        }
        Ok(())
    }
}
