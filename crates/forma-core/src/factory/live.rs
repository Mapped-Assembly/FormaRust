//! Run the finite scheduler on accepted physics ticks. Material effects remain
//! simulated. A position receipt can authorize a job, never prove a transfer.
use super::*;

type Goal = BTreeMap<String, f64>;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    project: Project,
    #[serde(default)]
    inputs: Vec<Input>,
    #[serde(default)]
    gates: BTreeMap<String, Goal>,
}

#[derive(Clone)]
pub(crate) struct Live {
    spec: Spec,
    ends: BTreeMap<String, Option<u32>>,
    in_flight: Option<String>,
    tick: u32,
    next: Option<u32>,
    state: Value,
}

impl Live {
    pub(crate) fn bind(
        raw: &Value,
        mut validate: impl FnMut(&str, &Goal) -> Result<(), Error>,
    ) -> Result<Self, Error> {
        let spec: Spec = serde_json::from_value(raw.clone())
            .map_err(|e| Error::new("SCHEMA", "live_factory", &e.to_string()))?;
        if spec.inputs.len() > 512 || spec.inputs.windows(2).any(|w| w[0].tick > w[1].tick) {
            return Err(failure("TIME", "live_factory.inputs"));
        }
        for job in &spec.project.jobs {
            if let Action::Transfer { evidence, .. } = &job.action {
                if !evidence.starts_with("virtual/") {
                    return Err(failure("VIRTUAL_ONLY", &job.id));
                }
            }
        }
        for (id, goal) in &spec.gates {
            let job = spec
                .project
                .jobs
                .iter()
                .find(|j| j.id == *id)
                .ok_or_else(|| failure("JOB", id))?;
            if job.duration != 0
                || spec.project.resources.get(&job.resource) != Some(&1)
                || spec
                    .inputs
                    .iter()
                    .any(|c| matches!(&c.change,Change::Cancel{job} if job==id))
            {
                return Err(failure("BINDING", id));
            }
            validate(&job.resource, goal)?;
        }
        let ends = spec.gates.keys().map(|id| (id.clone(), None)).collect();
        let mut live = Self {
            spec,
            ends,
            in_flight: None,
            tick: 0,
            next: None,
            state: Value::Null,
        };
        live.refresh()?;
        Ok(live)
    }

    // Rebuild only at event boundaries. The original project, control log and
    // measured ends are the inputs, never a previously projected balance.
    fn refresh(&mut self) -> Result<(), Error> {
        let count = self.spec.inputs.partition_point(|i| i.tick <= self.tick);
        let run = Run {
            project: self.spec.project.clone(),
            until: self.tick,
            inputs: self.spec.inputs[..count].to_vec(),
        };
        let (mut state, ledger) = simulate_with_ledger(run, Some(&self.ends))?;
        // Keep quantities exact even when the Studio host parses a u64 as JS Number.
        let mut balances = BTreeMap::<_, u128>::new();
        let mut inventory = BTreeMap::new();
        for id in ledger.active().keys() {
            let record = ledger.record(id).ok_or_else(|| failure("MISSING", id))?;
            let mut stock = Vec::new();
            for amount in record.components() {
                *balances.entry((&amount.material, amount.unit)).or_default() +=
                    u128::from(amount.quantity);
                stock.push(json!({"material":amount.material,"unit":amount.unit,"quantity":amount.quantity.to_string()}));
            }
            inventory.insert(id, stock);
        }
        state["inventory"] = json!(inventory);
        state["balances"]=Value::Array(balances.into_iter().map(|((material,unit),qty)|
            json!({"material":material,"unit":unit,"quantity":qty.to_string()})).collect());
        state["capacity"] = json!(self.spec.project.resources);
        state["goals"] = json!(self.spec.gates);
        self.next = state["next_tick"]
            .as_u64()
            .map(|v| v as u32)
            .into_iter()
            .chain(self.spec.inputs.get(count).map(|i| i.tick))
            .min();
        state["next_tick"] = json!(self.next);
        state["mode"] = json!("live_factory");
        state["name"] = json!(self.spec.project.name);
        state["gate_ticks"] = json!(self.ends);
        self.state = state;
        Ok(())
    }

    // Latch at dispatch. A job that only acquired its locks during this
    // motion must wait for its own subsequent move.
    pub(crate) fn dispatched(&mut self, instance: &str, goal: &Goal) {
        self.in_flight = self
            .spec
            .gates
            .iter()
            .find(|(id, expected)| {
                *expected == goal && self.state["running"][*id]["resource"] == instance
            })
            .map(|(id, _)| id.clone());
    }

    pub(crate) fn step(&mut self, completed: bool) -> Result<(), Error> {
        self.tick = self
            .tick
            .checked_add(1)
            .ok_or_else(|| failure("TIME", "live_factory"))?;
        let end = if completed {
            self.in_flight.take()
        } else {
            None
        };
        if let Some(id) = end {
            self.ends.insert(id, Some(self.tick));
            self.refresh()?;
        } else if self.next == Some(self.tick) {
            self.refresh()?;
        }
        Ok(())
    }

    pub(crate) fn snapshot(&self) -> Value {
        let mut state = self.state.clone();
        state["tick"] = json!(self.tick);
        state["in_flight"] = json!(self.in_flight);
        state
    }
}
