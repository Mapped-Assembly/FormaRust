//! Deterministic finite production runs. Hosts supply time and controls, never inventory.
mod dispatch;
pub(crate) use dispatch::TripGates;
pub mod inventory;
pub(crate) mod live;
pub mod schedule;
use crate::{
    identifier,
    lifecycle::{Action, Event, Ledger, Opening},
    Error,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Project {
    version: u32,
    name: String,
    initial: Vec<Opening>,
    resources: BTreeMap<String, u32>,
    jobs: Vec<Job>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Job {
    id: String,
    resource: String,
    at: String,
    duration: u32,
    action: Action,
    #[serde(default)]
    after: BTreeSet<String>,
    #[serde(default)]
    priority: i32,
    #[serde(default)]
    arrival: u32,
}
#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Input {
    id: String,
    tick: u32,
    expected_revision: u32,
    change: Change,
}
#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Hold { resource: String },
    Resume { resource: String },
    Cancel { job: String },
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    project: Project,
    until: u32,
    #[serde(default)]
    inputs: Vec<Input>,
}

// Allow solver accumulation noise at integral millisecond boundaries.
const CLOCK_EPSILON_MS: f64 = 1e-7;

/// Timestamp an observation at the first factory tick covering it. Opening
/// clocks may read zero, while a physical completion must follow admission.
pub(crate) fn measured_tick(seconds: f64, minimum: u32) -> u32 {
    ((seconds * 1000. - CLOCK_EPSILON_MS).ceil() as u32).max(minimum)
}

fn failure(code: &str, path: &str) -> Error {
    Error::new(code, path, "Invalid factory request")
}

impl Job {
    fn event(&self, tick: u32, ledger: &Ledger) -> Event {
        Event {
            operation: self.id.clone(),
            expected_revision: ledger.history().events.len() as u64,
            tick: tick.into(),
            at: self.at.clone(),
            action: self.action.clone(),
        }
    }
    // Lock both ends of containment and future identities. The ledger still owns all effects.
    fn keys(&self) -> BTreeSet<String> {
        match &self.action {
            Action::Receive { entity, delivery } => [
                format!("entity/{}", entity.id),
                format!("delivery/{delivery}"),
            ]
            .into(),
            Action::Transform {
                inputs, outputs, ..
            } => inputs
                .iter()
                .chain(outputs.iter().map(|e| &e.id))
                .map(|i| format!("entity/{i}"))
                .collect(),
            Action::Pack { id, container } | Action::Unpack { id, container } => {
                [format!("entity/{id}"), format!("entity/{container}")].into()
            }
            Action::Dispatch { id, .. } | Action::Transfer { id, .. } => {
                [format!("entity/{id}")].into()
            }
        }
    }
}

/// A finite queue of measured transfers. The support body is shared by the line.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pipeline {
    following: Vec<String>,
    pub support: String,
    pub minimum_support_n: f64,
}

// Only Execution can supply a completion. Run JSON has no evidence or clock override.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Transfer {
    project: Project,
    job: String,
    #[serde(default)]
    parallel: Vec<String>,
    pub pipeline: Option<Pipeline>,
    #[serde(skip)]
    digest: String,
}

impl Transfer {
    pub(crate) fn bind(task: &Value, package: &Value) -> Result<(Self, Vec<String>), Error> {
        use sha2::{Digest, Sha256};
        let mut binding: Self = serde_json::from_value(task["factory"].clone())
            .map_err(|e| Error::new("SCHEMA", "task.factory", &e.to_string()))?;
        binding.digest = format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&(task, package)).map_err(|_| failure("SCHEMA", "task"))?
            )
        );
        let ids = binding.ids();
        if ids.len() > 16 {
            return Err(failure("LIMIT", "factory.parallel"));
        }
        if let Some(line) = &binding.pipeline {
            if !binding.parallel.is_empty()
                || line.following.is_empty()
                || ids.len() != binding.project.jobs.len()
                || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
                || !line.minimum_support_n.is_finite()
                || line.minimum_support_n <= 0.
            {
                return Err(failure("BINDING", "factory.pipeline"));
            }
        }
        let mut previous = BTreeMap::new();
        let mut bodies = vec![];
        let mut carriers = BTreeSet::new();
        for name in &ids {
            let job = binding
                .project
                .jobs
                .iter_mut()
                .find(|j| &j.id == name)
                .ok_or_else(|| failure("BINDING", "factory.job"))?;
            let Action::Transfer {
                id,
                carrier,
                evidence,
                to,
            } = &mut job.action
            else {
                return Err(failure("TRANSFER", &job.id));
            };
            if (ids.len() == 1 && task["machine_id"].as_str() != Some(carrier.as_str()))
                || (binding.pipeline.is_none()
                    && (!carriers.insert(carrier.clone())
                        || bodies.contains(id)
                        || !job.after.is_empty()))
                || job.resource != *carrier
                || evidence != "mujoco"
                || job.duration != 0
                || job.arrival != 0
            {
                return Err(failure("BINDING", &job.id));
            }
            if binding.pipeline.is_some() {
                // Reuse a drive only under an exclusive reservation. A second
                // leg must consume the actual destination of its predecessor.
                if binding.project.resources.get(carrier) != Some(&1)
                    || previous
                        .insert(id.clone(), (job.id.clone(), to.clone()))
                        .is_some_and(|(prior, at)| !job.after.contains(&prior) || job.at != at)
                {
                    return Err(failure("HANDOFF", name));
                }
            }
            *evidence = format!("mujoco/{}/{}", binding.digest, job.id);
            bodies.push(id.clone());
        }
        let mut ends: BTreeMap<_, _> = ids.iter().map(|id| (id.clone(), None)).collect();
        if binding.pipeline.is_some() {
            // Validate reachability on a disposable projection. Only live
            // receipts supply end times to the actual execution.
            for tick in 0..=ids.len() as u32 {
                let state = binding.project_at(tick, &ends)?;
                if state["status"] == "complete" {
                    return Ok((binding, bodies));
                }
                if state["status"] != "awaiting_feedback" {
                    return Err(failure("RESERVATION", "factory.pipeline"));
                }
                for (id, end) in &mut ends {
                    if state["running"].get(id).is_some() {
                        *end = Some(tick + 1);
                    }
                }
            }
            return Err(failure("RESERVATION", "factory.pipeline"));
        }
        let opening = binding.project_at(0, &ends)?;
        for id in ids {
            if opening["running"].get(&id).is_none() {
                return Err(failure("RESERVATION", &id));
            }
        }
        binding.project_at(u32::MAX, &ends)?;
        ends.values_mut().for_each(|end| *end = Some(1));
        binding.project_at(u32::MAX, &ends)?;
        Ok((binding, bodies))
    }

    pub(crate) fn carrier(&self, id: &str) -> &str {
        &self
            .project
            .jobs
            .iter()
            .find(|j| j.id == id)
            .expect("validated job")
            .resource
    }

    pub(crate) fn ids(&self) -> Vec<String> {
        std::iter::once(&self.job)
            .chain(
                self.pipeline
                    .as_ref()
                    .map_or(&self.parallel, |line| &line.following),
            )
            .cloned()
            .collect()
    }

    fn project_at(&self, until: u32, ends: &BTreeMap<String, Option<u32>>) -> Result<Value, Error> {
        simulate(
            Run {
                project: self.project.clone(),
                until,
                inputs: vec![],
            },
            Some(ends),
        )
    }

    /// Return the actual ledger binding, never a caller-supplied evidence string.
    pub(crate) fn transfer_evidence(&self, job: &str, entity: &str) -> Result<&str, Error> {
        match self
            .project
            .jobs
            .iter()
            .find(|j| j.id == job)
            .map(|j| &j.action)
        {
            Some(Action::Transfer { id, evidence, .. }) if id == entity => Ok(evidence),
            _ => Err(failure("EVIDENCE", job)),
        }
    }

    pub(crate) fn virtual_count(&self, state: &Value) -> usize {
        self.project
            .jobs
            .iter()
            .filter(|j| {
                j.duration > 0
                    && state["completed"]
                        .as_array()
                        .is_some_and(|ids| ids.iter().any(|id| id == &j.id))
            })
            .count()
    }

    /// Receipt order is solver order. Simultaneous independent transfers are
    /// legal, but a second receipt for the same reservation never is.
    fn receipt_gates(
        &self,
        elapsed: f64,
        receipts: &[Value],
        manifest: bool,
    ) -> Result<BTreeMap<String, Option<u32>>, Error> {
        let mut gates: BTreeMap<_, _> = self.ids().into_iter().map(|id| (id, None)).collect();
        let mut last = 0.;
        for receipt in receipts {
            let id = receipt["job"]
                .as_str()
                .ok_or_else(|| failure("RECEIPT", "job"))?;
            let gate = gates.get_mut(id).ok_or_else(|| failure("RECEIPT", id))?;
            let time = receipt["time_s"]
                .as_f64()
                .ok_or_else(|| failure("TIME", id))?;
            if receipt["status"] != "completed"
                || gate.is_some()
                || time <= 0.
                || time < last
                || time > elapsed
                || (manifest && receipt["action_id"] != id)
            {
                return Err(failure("RECEIPT", id));
            }
            *gate = Some(measured_tick(time, 1));
            last = time;
        }
        Ok(gates)
    }

    pub(crate) fn snapshot(&self, status: &str, elapsed: f64, receipts: &[Value]) -> Value {
        // Factory time is integer milliseconds. Never backdate an accepted measurement.
        let tick = measured_tick(elapsed, 1);
        let accepted = status == "completed"
            && receipts
                .last()
                .is_some_and(|r| r["status"] == "completed" && r["time_s"] == elapsed);
        let terminal = matches!(status, "faulted" | "cancelled" | "completed");
        let until = if terminal {
            u32::MAX
        } else if self.pipeline.is_some() && elapsed > 0. {
            // All jobs here are receipt-gated. Include the just-completed
            // measurement even when the solver clock is between milliseconds.
            tick
        } else {
            // Independent virtual jobs can use only fully elapsed milliseconds.
            (elapsed * 1000.0 + CLOCK_EPSILON_MS).floor() as u32
        };
        let ends = if self.pipeline.is_some() || !self.parallel.is_empty() {
            match self.receipt_gates(elapsed, receipts, false) {
                Ok(ends) => ends,
                Err(e) => return json!({"status":"reconciliation_required","error":e}),
            }
        } else {
            BTreeMap::from([(self.job.clone(), accepted.then_some(tick))])
        };
        let mut state = match self.project_at(until, &ends) {
            Ok(s) => s,
            Err(e) => return json!({"status":"reconciliation_required","error":e}),
        };
        if terminal {
            // Drain independent virtual work in event order, without advancing MuJoCo.
            let last = state["receipts"]
                .as_array()
                .and_then(|v| v.last())
                .and_then(|v| v["tick"].as_u64())
                .unwrap_or(0);
            state["tick"] = json!(last.max(tick.into()));
            if !accepted {
                state["status"] = json!("reconciliation_required");
            }
        }
        if self.pipeline.is_some() || !self.parallel.is_empty() {
            state["gates"] = json!(ends);
            state["run_sha256"] = json!(self.digest);
            return state;
        }
        state["gate"] = json!({"job":self.job,"run_sha256":self.digest,"machine_status":status,
            "receipt_index":if accepted {receipts.len().checked_sub(1)}else{None}});
        state
    }
}

fn simulate(run: Run, gate: Option<&BTreeMap<String, Option<u32>>>) -> Result<Value, Error> {
    simulate_with_ledger(run, gate).map(|(state, _)| state)
}

fn simulate_with_ledger(
    run: Run,
    gate: Option<&BTreeMap<String, Option<u32>>>,
) -> Result<(Value, Ledger), Error> {
    simulate_calendar(run, gate, &BTreeMap::new())
}

fn simulate_calendar(
    mut run: Run,
    gate: Option<&BTreeMap<String, Option<u32>>>,
    shifts: &schedule::Calendar,
) -> Result<(Value, Ledger), Error> {
    let p = &mut run.project;
    if p.version != 1 {
        return Err(failure("SCHEMA", "project.version"));
    }
    identifier(&p.name, "project.name")?;
    if p.jobs.is_empty() || p.jobs.len() > 256 || run.inputs.len() > 512 || p.initial.len() > 1024 {
        return Err(failure("LIMIT", "project"));
    }
    for (id, &capacity) in &p.resources {
        identifier(id, "resource")?;
        if capacity == 0 {
            return Err(failure("CAPACITY", id));
        }
    }
    p.jobs
        .sort_by(|a, b| b.priority.cmp(&a.priority).then(a.id.cmp(&b.id)));
    let mut ids = BTreeSet::new();
    for j in &p.jobs {
        identifier(&j.id, "job.id")?;
        let bound = gate.is_some_and(|ends| ends.contains_key(&j.id));
        if !ids.insert(j.id.clone())
            || !p.resources.contains_key(&j.resource)
            || (j.duration == 0 && !bound)
        {
            return Err(failure("JOB", &j.id));
        }
        if let Action::Transfer { evidence, .. } = &j.action {
            if !bound && !evidence.starts_with("virtual/") {
                return Err(failure("VIRTUAL_ONLY", &j.id));
            }
        }
    }
    let mut ordered = BTreeSet::new();
    while ordered.len() < ids.len() {
        let n = ordered.len();
        for j in &p.jobs {
            if j.after.is_subset(&ordered) {
                ordered.insert(j.id.clone());
            }
        }
        if n == ordered.len() {
            return Err(failure("DEPENDENCY", "project.jobs"));
        }
    }
    let mut ledger = Ledger::new(std::mem::take(&mut p.initial))?;
    let mut pending = ids.clone();
    let mut finished = BTreeSet::new();
    let mut held = BTreeSet::new();
    let mut active: BTreeMap<String, (Option<u32>, &Job)> = BTreeMap::new();
    let mut receipts = Vec::new();
    let mut controls = BTreeMap::new();
    let mut times = BTreeSet::from([0]);
    for windows in shifts.values() {
        times.extend(windows.iter().map(|w| w[0]));
    }
    for j in &p.jobs {
        times.insert(j.arrival);
    }
    let mut commands: BTreeMap<u32, Vec<&Input>> = BTreeMap::new();
    let mut last = 0;
    for c in &run.inputs {
        identifier(&c.id, "input.id")?;
        if let Some(old) = controls.get(&c.id) {
            if *old == c {
                continue;
            }
            return Err(failure("CONFLICT", &c.id));
        }
        if c.expected_revision as usize != controls.len() {
            return Err(failure("REVISION", &c.id));
        }
        if c.tick < last || c.tick > run.until {
            return Err(failure("TIME", &c.id));
        }
        controls.insert(&c.id, c);
        last = c.tick;
        commands.entry(c.tick).or_default().push(c);
        times.insert(c.tick);
    }
    while let Some(t) = times.pop_first() {
        if t > run.until {
            break;
        }
        // Completed work commits before commands on the same boundary, in ID order.
        let due: Vec<_> = active
            .iter()
            .filter(|(_, v)| v.0 == Some(t))
            .map(|(k, _)| k.clone())
            .collect();
        for id in due {
            let (_, j) = active.remove(&id).unwrap();
            let rev = ledger.apply(j.event(t, &ledger))?;
            finished.insert(id.clone());
            receipts.push(json!({"tick":t,"job":id,"event":"completed","inventory_revision":rev}));
        }
        for c in commands.remove(&t).unwrap_or_default() {
            match &c.change {
                Change::Cancel { job } => {
                    if !pending.remove(job) && active.remove(job).is_none() {
                        return Err(failure("CANCEL", job));
                    }
                }
                Change::Hold { resource } | Change::Resume { resource } => {
                    if !p.resources.contains_key(resource) {
                        return Err(failure("RESOURCE", resource));
                    }
                    if matches!(c.change, Change::Hold { .. }) {
                        held.insert(resource.clone());
                    } else {
                        held.remove(resource);
                    }
                }
            }
            receipts.push(json!({"tick":t,"event":"control","input":c}));
        }
        let mut locked = BTreeSet::new();
        let mut busy = BTreeMap::<&str, u32>::new();
        for (_, j) in active.values() {
            locked.extend(j.keys());
            *busy.entry(&j.resource).or_default() += 1;
        }
        for j in &p.jobs {
            if !pending.contains(&j.id)
                || j.arrival > t
                || !j.after.is_subset(&finished)
                || held.contains(&j.resource)
            {
                continue;
            }
            let used = busy.entry(&j.resource).or_default();
            if *used >= p.resources[&j.resource] {
                continue;
            }
            let keys = j.keys();
            if !keys.is_disjoint(&locked) {
                continue;
            }
            let shift_end = if let Some(windows) = shifts.get(&j.resource) {
                let Some(end) = schedule::finish(windows, t, j.duration) else {
                    continue;
                };
                Some(end)
            } else {
                None
            };
            // Reject overdraw and invalid material balances before work acquires capacity.
            let mut preview = ledger.clone();
            if let Err(e) = preview.apply(j.event(t, &ledger)) {
                if e.code == "LOCATION" {
                    continue;
                }
                return Err(e);
            }
            let end = match gate.and_then(|ends| ends.get(&j.id)) {
                Some(finish) => *finish,
                None if shift_end.is_some() => shift_end,
                _ => Some(
                    t.checked_add(j.duration)
                        .ok_or_else(|| failure("TIME", &j.id))?,
                ),
            };
            pending.remove(&j.id);
            locked.extend(keys.clone());
            *used += 1;
            active.insert(j.id.clone(), (end, j));
            if end.is_some_and(|tick| tick <= t) {
                return Err(failure("TIME", &j.id));
            }
            if let Some(tick) = end {
                times.insert(tick);
            }
            // A replay cannot retroactively add a predicted end to a physical start.
            let planned_end = end.filter(|_| j.duration > 0);
            receipts.push(
                json!({"tick":t,"job":j.id,"event":"started","until":planned_end,"locks":keys}),
            );
        }
    }
    let running: BTreeMap<_, _> = active
        .iter()
        .map(|(k, (end, j))| {
            (
                k,
                json!({"until":end,"locks":j.keys(),"resource":j.resource}),
            )
        })
        .collect();
    let next_tick = active
        .values()
        .filter_map(|(end, _)| *end)
        .chain(
            p.jobs
                .iter()
                .filter(|j| pending.contains(&j.id))
                .filter_map(|j| shifts.get(&j.resource))
                .filter_map(|windows| {
                    windows
                        .iter()
                        .map(|w| w[0])
                        .find(|&start| start > run.until)
                }),
        )
        .chain(
            p.jobs
                .iter()
                .filter(|j| pending.contains(&j.id) && j.arrival > run.until)
                .map(|j| j.arrival),
        )
        .min();
    let status = if next_tick.is_some() {
        "running"
    } else if !active.is_empty() {
        "awaiting_feedback"
    } else if !pending.is_empty() {
        "waiting"
    } else if finished.len() != ids.len() {
        "cancelled"
    } else {
        "complete"
    };
    Ok((
        json!({
            "version":1, "mode":if gate.is_some(){"mujoco_transfer"}else{"virtual"}, "tick":run.until, "status":status, "next_tick":next_tick,
            "input_revision":controls.len(), "held":held, "running":running, "pending":pending,
            "completed":finished, "receipts":receipts, "ledger":ledger
        }),
        ledger,
    ))
}

/// Run a bounded virtual project through an inclusive tick. Exact command retries are idempotent.
pub fn run_json(input: &str) -> String {
    let result = serde_json::from_str::<Run>(input)
        .map_err(|e| Error::new("SCHEMA", "request", &e.to_string()))
        .and_then(|run| simulate(run, None));
    match result {
        Ok(snapshot) => json!({"snapshot":snapshot}),
        Err(e) => json!({"error":e}),
    }
    .to_string()
}
