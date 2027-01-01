//! Planned orders on one pinned live machine. The planner selects resource
//! transformations, while only measured handoffs can publish outputs.
mod book;
mod gantry;
mod machining;

use super::{
    fail,
    instance::Position,
    live::MAX_TICKS,
    observed,
    sequence::Sequence,
    transfer::{distance, position},
    validate_invocation, Execution, Feedback, Map,
};
use crate::{
    identifier,
    observation::contact_key,
    production::{Decision, Order},
    Error,
};
use book::{Book, Ticket};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

type Point = [f64; 3];

fn invalid() -> Error {
    fail("Invalid production plan")
}

fn point(f: &Feedback, id: &str) -> Result<Point, Error> {
    position(f, id).ok_or_else(invalid)
}

// Bind against the initial complete set so sparse samples cannot turn a
// misspelled support into a permanently released contact.
#[derive(Clone)]
struct Pair(String);
impl Pair {
    fn bind(f: &Feedback, a: &str, b: &str) -> Result<Self, Error> {
        let k = contact_key(a, b).replacen("contact:", "body_contact:", 1);
        observed(f, &k).ok_or_else(invalid)?;
        Ok(Self(k))
    }
    fn force(&self, f: &Feedback) -> f64 {
        f.observations.get(&self.0).copied().unwrap_or_default()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    owner: String,
    order: Order,
    gantry: Option<gantry::Plan>,
    machining: Option<machining::Plan>,
}

#[derive(Clone)]
struct Step {
    position: Map,
    phase: &'static str,
    lane: usize,
    commit: bool,
}

#[derive(Clone)]
enum Observer {
    Gantry(Box<gantry::Gantry>),
    Machining(Box<machining::Cell>),
}

#[derive(Clone)]
pub(super) struct Production {
    owner: String,
    steps: Vec<Step>,
    stage: usize,
    observer: Observer,
    status: &'static str,
    book: Book,
    tickets: Vec<Ticket>,
    trace: Vec<Value>,
}

impl Execution {
    pub(super) fn bind_production(&mut self, raw: &Value) -> Result<(), Error> {
        let Plan {
            owner,
            mut order,
            gantry,
            machining,
        } = serde_json::from_value(raw.clone()).map_err(|_| invalid())?;
        let s = self.interactive.as_mut().ok_or_else(invalid)?;
        let binding = s
            .agents
            .choices
            .get(&owner)
            .filter(|_| s.target.as_ref().is_some_and(|t| t["instance_id"] == owner))
            .ok_or_else(invalid)?;
        if s.stock.is_some() || order.operations.len() > 32 || order.state_limit > 1024 {
            return Err(invalid());
        }
        let f = &self.feedback;
        let mut book = Book::default();
        let mut steps = vec![];
        let mut projected;
        let observer = match (gantry, machining) {
            (Some(g), None) => {
                g.open(&mut book)?;
                projected = book.clone();
                Observer::Gantry(Box::new(g.compile(
                    f,
                    &mut order,
                    &mut projected,
                    &mut steps,
                    self.timestep,
                )?))
            }
            (None, Some(m)) => {
                m.open(&mut book)?;
                projected = book.clone();
                Observer::Machining(Box::new(m.compile(
                    f,
                    &mut order,
                    &mut projected,
                    &mut steps,
                    self.timestep,
                )?))
            }
            _ => return Err(invalid()),
        };
        if !matches!(order.plan()?, Decision::Complete)
            || projected.receipts.is_empty()
            || steps.is_empty()
            || steps.len() > 256
            || !steps.last().is_some_and(|x| x.commit)
            || steps.iter().filter(|s| s.commit).count() != projected.receipts.len()
        {
            return Err(invalid());
        }
        let mut budget = 0.;
        for step in &steps {
            let (action, _) = validate_invocation(
                &s.definitions,
                &self.axes,
                f,
                binding.invocation(Position::Axes(step.position.clone()))?,
            )?;
            let c = &action.completion;
            if !c.positions
                || c.tolerance <= 0.
                || c.tolerance >= 5.
                || c.dwell_s <= 0.
                || !c.conditions.is_empty()
                || c.bilateral.is_some()
            {
                return Err(invalid());
            }
            budget += (c.timeout_s / self.timestep).ceil() + 1.;
        }
        if budget > MAX_TICKS as f64 {
            return Err(invalid());
        }
        s.sequence = Some(Sequence::Production(Box::new(Production {
            owner,
            steps,
            stage: 0,
            observer,
            status: "running",
            book,
            tickets: projected.receipts,
            trace: vec![],
        })));
        Ok(())
    }
}

impl Production {
    pub(super) fn running(&self) -> bool {
        self.status == "running"
    }
    pub(super) fn next_goal(&self) -> (&str, &Map) {
        (&self.owner, &self.steps[self.stage].position)
    }

    pub(super) fn snapshot(&self) -> Value {
        let verified = self.book.receipts.len();
        let pending = self.tickets.get(verified);
        let kind = match self.observer {
            Observer::Gantry(_) => "gantry",
            Observer::Machining(_) => "machining",
        };
        let reservation=pending.map(|t|json!({"operation":t.operation,"machine":t.machine,"inputs":t.inputs,"tools":t.tools,"output":t.output}));
        let active = pending.or_else(|| self.book.receipts.last()).unwrap();
        json!({"kind":kind,"status":self.status,"stage":self.stage,"phase":self.steps[self.stage].phase,
            "operation":active.operation,"verified":verified,"held":self.tickets.len()-verified,"virtual":0,
            "reservation":reservation,"stock":self.book.stock(),"lots":self.book.lots,
            "receipts":self.book.receipts,"scrap":self.book.scrap,"trace":self.trace})
    }

    pub(super) fn sample(
        &mut self,
        f: &Feedback,
        tick: u64,
        boundary: Option<bool>,
    ) -> Result<(), Error> {
        if !self.running()
            || observed(f, "contact_pairs_complete") != Some(1.)
            || observed(f, "body_contact_pairs_complete") != Some(1.)
        {
            return Err(fail("Missing production contact evidence"));
        }
        let step = &self.steps[self.stage];
        let issue = match &mut self.observer {
            Observer::Gantry(g) => g.observe(step, f)?,
            Observer::Machining(m) => m.observe(step, f)?,
        };
        let Some(done) = boundary else { return Ok(()) };
        let cause = if done { issue } else { Some("motion timeout") };
        let mut row = match &self.observer {
            Observer::Gantry(g) => g.report(step),
            Observer::Machining(m) => m.report(step),
        };
        let ticket = &self.tickets[self.book.receipts.len()];
        row["tick"] = json!(tick);
        row["stage"] = json!(self.stage);
        row["phase"] = json!(step.phase);
        row["operation"] = json!(ticket.operation);
        row["motion"] = json!(if done { "completed" } else { "timed_out" });
        row["verified"] = json!(cause.is_none());
        row["cause"] = json!(cause);
        self.trace.push(row);
        if cause.is_some() {
            self.status = "blocked";
            return Ok(());
        }
        if step.commit {
            self.book.commit(ticket.clone(), tick)?;
        }
        if self.stage + 1 == self.steps.len() {
            self.status = "completed";
        } else {
            self.stage += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
