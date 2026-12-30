//! Explicit virtual clock. Rebuild from the project and accepted batches only.
//! A host publishes the candidate checkpoint atomically before acknowledging it.
use super::{failure, identifier, simulate_calendar, Error, Input, Project, Run};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Calendar = BTreeMap<String, Vec<[u32; 2]>>;

fn valid_windows(windows: &[[u32; 2]]) -> bool {
    !windows.is_empty()
        && windows.iter().all(|w| w[0] < w[1])
        && windows.windows(2).all(|w| w[0][1] <= w[1][0])
}

/// Admit a non-interruptible operation only if no off-shift ticks are needed.
/// This preflight neither advances the calendar nor awards physical credit.
pub fn admits_continuous(windows: &[[u32; 2]], tick: u32, duration: u32) -> bool {
    duration > 0
        && windows.len() <= 512
        && valid_windows(windows)
        && finish(windows, tick, duration).is_some_and(|end| end - tick == duration)
}

/// Consume working ticks only. A job keeps its resource and entity locks in gaps.
/// Never acquire locks without a feasible finish in the declared horizon.
pub(super) fn finish(windows: &[[u32; 2]], tick: u32, mut remaining: u32) -> Option<u32> {
    let i = windows.partition_point(|w| w[1] <= tick);
    if windows.get(i)?[0] > tick {
        return None;
    }
    for &[start, end] in &windows[i..] {
        let from = start.max(tick);
        if remaining <= end - from {
            return Some(from + remaining);
        }
        remaining -= end - from;
    }
    None
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    project: Project,
    #[serde(default)]
    shifts: Calendar,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Advance {
    id: String,
    expected_revision: u32,
    target: u32,
    max_ticks: u32,
    #[serde(default)]
    inputs: Vec<Input>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    version: u32,
    plan: Plan,
    batches: Vec<Advance>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Request {
    Open(Plan),
    Advance(Advance),
    Inspect,
}

fn transact(saved: &str, input: &str) -> Result<Value, Error> {
    let request: Request = serde_json::from_str(input).map_err(|_| failure("SCHEMA", "request"))?;
    let (mut journal, command, mut publish) = match request {
        Request::Open(plan) if saved.is_empty() => (
            Journal {
                version: 1,
                plan,
                batches: vec![],
            },
            None,
            true,
        ),
        Request::Open(_) => return Err(failure("EXISTS", "schedule")),
        _ if saved.is_empty() => return Err(failure("MISSING", "schedule")),
        _ => {
            let journal: Journal =
                serde_json::from_str(saved).map_err(|_| failure("SCHEMA", "checkpoint"))?;
            let command = if let Request::Advance(c) = request {
                Some(c)
            } else {
                None
            };
            (journal, command, false)
        }
    };
    let plan = &journal.plan;
    if journal.version != 1 {
        return Err(failure("SCHEMA", "version"));
    }
    if plan.shifts.values().map(Vec::len).sum::<usize>() > 512 {
        return Err(failure("LIMIT", "shifts"));
    }
    for (resource, windows) in &plan.shifts {
        if !plan.project.resources.contains_key(resource) || !valid_windows(windows) {
            return Err(failure("SHIFT", resource));
        }
    }
    let mut receipt_index = None;
    if let Some(c) = command {
        receipt_index = Some(match journal.batches.iter().position(|b| b.id == c.id) {
            Some(i) if journal.batches[i] == c => i,
            Some(_) => return Err(failure("CONFLICT", &c.id)),
            None => {
                publish = true;
                journal.batches.push(c);
                journal.batches.len() - 1
            }
        });
    }
    if journal.batches.len() > 1024 {
        return Err(failure("LIMIT", "batches"));
    }
    let mut seen = BTreeSet::new();
    let mut inputs = Vec::new();
    let mut until = 0;
    let mut receipt = Value::Null;
    for (i, b) in journal.batches.iter().enumerate() {
        identifier(&b.id, "batch.id")?;
        if !seen.insert(&b.id) {
            return Err(failure("CONFLICT", &b.id));
        }
        if b.expected_revision as usize != i {
            return Err(failure("REVISION", &b.id));
        }
        if !(1..=4096).contains(&b.max_ticks) {
            return Err(failure("LIMIT", "max_ticks"));
        }
        if b.target <= until {
            return Err(failure("TIME", &b.id));
        }
        let reached = b.target.min(until.saturating_add(b.max_ticks));
        if b.inputs.iter().any(|c| c.tick <= until || c.tick > reached) {
            return Err(failure("TIME", "inputs"));
        }
        if inputs.len() + b.inputs.len() > 512 {
            return Err(failure("LIMIT", "inputs"));
        }
        inputs.extend_from_slice(&b.inputs);
        if receipt_index == Some(i) {
            receipt = json!({"id":b.id,"revision":i+1,"from":until,"tick":reached,"remaining":b.target-reached});
        }
        until = reached;
    }
    let run = Run {
        project: plan.project.clone(),
        until,
        inputs,
    };
    let (mut state, _) = simulate_calendar(run, None, &plan.shifts)?;
    let paused: Vec<_> = state["running"]
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(id, job)| {
            let windows = plan.shifts.get(job["resource"].as_str()?)?;
            (!windows.iter().any(|w| w[0] <= until && until < w[1])).then_some(id)
        })
        .cloned()
        .collect();
    state["paused"] = json!(paused);
    state["revision"] = json!(journal.batches.len());
    let mut result = json!({"ok":true,"state":state,"receipt":receipt});
    if publish {
        result["checkpoint"] =
            json!(serde_json::to_string(&journal).map_err(|_| failure("SCHEMA", "checkpoint"))?);
    }
    Ok(result)
}

/// Apply one request to a trusted virtual scheduling journal. Errors never publish.
pub fn run(saved: &str, input: &str) -> Value {
    transact(saved, input).unwrap_or_else(|error| json!({"ok":false,"error":error}))
}

#[cfg(test)]
mod tests {
    use super::admits_continuous;

    #[test]
    fn continuous_motion_can_cross_touching_shifts_but_cannot_pause() {
        let shifts = [[3, 7], [7, 10], [13, 15]];
        assert!(admits_continuous(&shifts, 4, 6));
        assert!(!admits_continuous(&shifts, 4, 7));
        assert!(!admits_continuous(&shifts, 10, 1));
        assert!(!admits_continuous(&[[0, 6], [5, 12]], 0, 4));
        assert!(!admits_continuous(&[], 0, 1));
    }
}
