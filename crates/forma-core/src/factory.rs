//! Deterministic finite production runs. Hosts supply time and controls, never inventory.
use crate::{
    identifier,
    lifecycle::{Action, Event, Ledger, Opening},
    Error,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    version: u32,
    name: String,
    initial: Vec<Opening>,
    resources: BTreeMap<String, u32>,
    jobs: Vec<Job>,
}
#[derive(Deserialize)]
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
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Input {
    id: String,
    tick: u32,
    expected_revision: u32,
    change: Change,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Hold { resource: String },
    Resume { resource: String },
    Cancel { job: String },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    project: Project,
    until: u32,
    #[serde(default)]
    inputs: Vec<Input>,
}

fn failure(code: &str, path: &str) -> Error {
    Error::new(code, path, "Invalid virtual factory request")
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

fn simulate(mut run: Run) -> Result<Value, Error> {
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
        if !ids.insert(j.id.clone()) || !p.resources.contains_key(&j.resource) || j.duration == 0 {
            return Err(failure("JOB", &j.id));
        }
        if let Action::Transfer { evidence, .. } = &j.action {
            if !evidence.starts_with("virtual/") {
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
    let mut active: BTreeMap<String, (u32, &Job)> = BTreeMap::new();
    let mut receipts = Vec::new();
    let mut controls = BTreeMap::new();
    let mut times = BTreeSet::from([0]);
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
            .filter(|(_, v)| v.0 == t)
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
            // Reject overdraw and invalid material balances before work acquires capacity.
            let mut preview = ledger.clone();
            if let Err(e) = preview.apply(j.event(t, &ledger)) {
                if e.code == "LOCATION" {
                    continue;
                }
                return Err(e);
            }
            let end = t
                .checked_add(j.duration)
                .ok_or_else(|| failure("TIME", &j.id))?;
            pending.remove(&j.id);
            locked.extend(keys.clone());
            *used += 1;
            active.insert(j.id.clone(), (end, j));
            times.insert(end);
            receipts.push(json!({"tick":t,"job":j.id,"event":"started","until":end,"locks":keys}));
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
        .map(|(end, _)| *end)
        .chain(
            p.jobs
                .iter()
                .filter(|j| pending.contains(&j.id) && j.arrival > run.until)
                .map(|j| j.arrival),
        )
        .min();
    let status = if next_tick.is_some() {
        "running"
    } else if !pending.is_empty() {
        "waiting"
    } else if finished.len() != ids.len() {
        "cancelled"
    } else {
        "complete"
    };
    Ok(json!({
        "version":1, "mode":"virtual", "tick":run.until, "status":status, "next_tick":next_tick,
        "input_revision":controls.len(), "held":held, "running":running, "pending":pending,
        "completed":finished, "receipts":receipts, "ledger":ledger
    }))
}

/// Run a bounded virtual project through an inclusive tick. Exact command retries are idempotent.
pub fn run_json(input: &str) -> String {
    let result = serde_json::from_str::<Run>(input)
        .map_err(|e| Error::new("SCHEMA", "request", &e.to_string()))
        .and_then(simulate);
    match result {
        Ok(snapshot) => json!({"snapshot":snapshot}),
        Err(e) => json!({"error":e}),
    }
    .to_string()
}
