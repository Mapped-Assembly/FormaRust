//! A pinned series of position actions owns both the next goal and the
//! inventory decision. Each observer consumes the same uninterrupted stream
//! on initial execution and on checkpoint replay.
use super::{
    assay::Analyzer,
    assembly::Assembly,
    fail,
    instance::{Binding, Position},
    json,
    process::Process,
    production::Production,
    routing::Router,
    ActionRequest, Error, Feedback, Map, Value,
};

// Keep the three names of a pinned sequence together. Input pinning,
// checkpoint replay and HTML eligibility must recognize the same profiles.
pub(crate) struct Profile {
    pub input: &'static str,
    pub inventory: &'static str,
    pub profile: &'static str,
}
const PRODUCTION: Profile = Profile {
    input: "live_production",
    inventory: "production",
    profile: "interactive-production/1",
};
const PROCESS: Profile = Profile {
    input: "live_process",
    inventory: "process",
    profile: "interactive-process/1",
};
const ASSEMBLY: Profile = Profile {
    input: "live_assembly",
    inventory: "assembly",
    profile: "interactive-assembly/1",
};
const ASSAY: Profile = Profile {
    input: "live_assay",
    inventory: "assay",
    profile: "interactive-assay/1",
};
const ROUTING: Profile = Profile {
    input: "live_routing",
    inventory: "routing",
    profile: "interactive-routing/1",
};
pub(crate) const PROFILES: &[Profile] = &[PRODUCTION, PROCESS, ASSEMBLY, ASSAY, ROUTING];

pub(crate) fn pinned(config: &Value) -> bool {
    PROFILES.iter().any(|p| config.get(p.input).is_some())
}

#[derive(Clone)]
pub(super) enum Sequence {
    Production(Box<Production>),
    Process(Box<Process>),
    Assembly(Box<Assembly>),
    Assay(Box<Analyzer>),
    Routing(Box<Router>),
}

impl Sequence {
    pub(super) fn running(&self) -> bool {
        match self {
            Self::Production(p) => p.running(),
            Self::Process(p) => p.running(),
            Self::Assembly(a) => a.running(),
            Self::Routing(a) => a.running(),
            Self::Assay(a) => a.running(),
        }
    }

    pub(super) fn next_goal(&self) -> (&str, &Map) {
        match self {
            Self::Production(p) => p.next_goal(),
            Self::Process(p) => p.next_goal(),
            Self::Assembly(a) => a.next_goal(),
            Self::Routing(a) => a.next_goal(),
            Self::Assay(a) => a.next_goal(),
        }
    }

    pub(super) fn authorize(
        &self,
        binding: Option<&Binding>,
        request: &ActionRequest,
    ) -> Result<(), Error> {
        let (owner, goal) = self.next_goal();
        let kind = match self {
            Self::Production(_) => "production",
            Self::Process(_) => "process",
            Self::Assembly(_) => "assembly",
            Self::Routing(_) => "routing",
            Self::Assay(_) => "assay",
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
            Self::Production(p) => p.sample(f, tick, boundary),
            Self::Process(p) => p.sample(f, tick, boundary),
            Self::Assembly(a) => a.sample(f, tick, boundary),
            Self::Routing(a) => a.sample(f, tick, boundary),
            Self::Assay(a) => a.sample(f, tick, boundary),
        }
    }

    pub(super) fn snapshot(&self) -> Value {
        match self {
            Self::Production(p) => json!({"production":p.snapshot()}),
            Self::Process(p) => json!({"process":p.snapshot()}),
            Self::Assembly(a) => json!({"assembly":a.snapshot()}),
            Self::Routing(a) => json!({"routing":a.snapshot()}),
            Self::Assay(a) => json!({"assay":a.snapshot()}),
        }
    }

    pub(super) fn profile(&self) -> &'static str {
        match self {
            Self::Production(_) => PRODUCTION.profile,
            Self::Process(_) => PROCESS.profile,
            Self::Assembly(_) => ASSEMBLY.profile,
            Self::Routing(_) => ROUTING.profile,
            Self::Assay(_) => ASSAY.profile,
        }
    }

    pub(super) fn verify(&self, state: &Value, running: bool, has_tail: bool) -> Result<(), Error> {
        let mut replay = self.snapshot();
        // Older process/1 archives predate both window start fields. Compare
        // their entire original trace against the newly adjudicated replay.
        if matches!(self, Self::Process(_))
            && state["process"]["trace"].as_array().is_some_and(|rows| {
                rows.iter().all(|r| {
                    r.get("settled_first_tick").is_none() && r.get("jam_first_tick").is_none()
                })
            })
        {
            for row in replay["process"]["trace"].as_array_mut().unwrap() {
                let fields = row.as_object_mut().unwrap();
                fields.remove("settled_first_tick");
                fields.remove("jam_first_tick");
            }
        }
        if replay != *state || self.running() != running || has_tail {
            return Err(fail(match self {
                Self::Production(_) => "Production evidence or command history differs from replay",
                Self::Process(_) => "Process evidence or command history differs from replay",
                Self::Assembly(_) => "Assembly evidence or command history differs from replay",
                Self::Routing(_) => "Routing evidence or command history differs from replay",
                Self::Assay(_) => "Assay evidence or command history differs from replay",
            }));
        }
        Ok(())
    }
}
