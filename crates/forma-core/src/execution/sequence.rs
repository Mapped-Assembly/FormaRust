//! A pinned series of position actions owns both the next goal and the
//! inventory decision. Each observer consumes the same uninterrupted stream
//! on initial execution and on checkpoint replay.
use super::{
    assembly::Assembly,
    fail,
    instance::{Binding, Position},
    json,
    process::Process,
    ActionRequest, Error, Feedback, Map, Value,
};

#[derive(Clone)]
pub(super) enum Sequence {
    Process(Box<Process>),
    Assembly(Box<Assembly>),
}

impl Sequence {
    pub(super) fn running(&self) -> bool {
        match self {
            Self::Process(p) => p.running(),
            Self::Assembly(a) => a.running(),
        }
    }

    pub(super) fn next_goal(&self) -> (&str, &Map) {
        match self {
            Self::Process(p) => p.next_goal(),
            Self::Assembly(a) => a.next_goal(),
        }
    }

    pub(super) fn authorize(
        &self,
        binding: Option<&Binding>,
        request: &ActionRequest,
    ) -> Result<(), Error> {
        let (owner, goal) = self.next_goal();
        let kind = match self {
            Self::Process(_) => "process",
            Self::Assembly(_) => "assembly",
        };
        let b = binding
            .filter(|b| self.running() && b.target["instance_id"] == owner)
            .ok_or_else(|| fail(&format!("Expected active {kind} owner")))?;
        if b.invocation(Position::Axes(goal.clone()))?.parameters != request.parameters {
            return Err(fail(&format!("Position differs from pinned {kind} goal")));
        }
        Ok(())
    }

    pub(super) fn sample(
        &mut self,
        f: &Feedback,
        tick: u64,
        boundary: Option<bool>,
    ) -> Result<(), Error> {
        match self {
            Self::Process(p) => p.sample(f, tick, boundary),
            Self::Assembly(a) => a.sample(f, tick, boundary),
        }
    }

    pub(super) fn snapshot(&self) -> Value {
        match self {
            Self::Process(p) => json!({"process":p.snapshot()}),
            Self::Assembly(a) => json!({"assembly":a.snapshot()}),
        }
    }

    pub(super) fn profile(&self) -> &'static str {
        match self {
            Self::Process(_) => "interactive-process/1",
            Self::Assembly(_) => "interactive-assembly/1",
        }
    }

    pub(super) fn verify(&self, state: &Value, running: bool, has_tail: bool) -> Result<(), Error> {
        if self.snapshot() != *state || self.running() != running || has_tail {
            return Err(fail(match self {
                Self::Process(_) => "Process evidence or command history differs from replay",
                Self::Assembly(_) => "Assembly evidence or command history differs from replay",
            }));
        }
        Ok(())
    }
}
