//! A pinned series of position actions owns both the next goal and the
//! inventory decision. Each observer consumes the same uninterrupted stream
//! on initial execution and on checkpoint replay.
use super::{
    assay::Analyzer,
    assembly::Assembly,
    fail,
    instance::{Binding, Position},
    json,
    live::Profile as LiveProfile,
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
    pub profile: LiveProfile,
}
const PRODUCTION: Profile = Profile {
    input: "live_production",
    inventory: "production",
    profile: LiveProfile::Production,
};
const PROCESS: Profile = Profile {
    input: "live_process",
    inventory: "process",
    profile: LiveProfile::Process,
};
const ASSEMBLY: Profile = Profile {
    input: "live_assembly",
    inventory: "assembly",
    profile: LiveProfile::Assembly,
};
const ASSAY: Profile = Profile {
    input: "live_assay",
    inventory: "assay",
    profile: LiveProfile::Assay,
};
const ROUTING: Profile = Profile {
    input: "live_routing",
    inventory: "routing",
    profile: LiveProfile::Routing,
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
        let kind = self.descriptor().inventory;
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
        let payload = match self {
            Self::Production(p) => p.snapshot(),
            Self::Process(p) => p.snapshot(),
            Self::Assembly(a) => a.snapshot(),
            Self::Routing(a) => a.snapshot(),
            Self::Assay(a) => a.snapshot(),
        };
        json!({(self.descriptor().inventory):payload})
    }

    pub(super) fn descriptor(&self) -> &'static Profile {
        match self {
            Self::Production(_) => &PRODUCTION,
            Self::Process(_) => &PROCESS,
            Self::Assembly(_) => &ASSEMBLY,
            Self::Routing(_) => &ROUTING,
            Self::Assay(_) => &ASSAY,
        }
    }

    pub(super) fn verify(&self, state: &Value, running: bool, has_tail: bool) -> Result<(), Error> {
        let mut replay = self.snapshot();
        let key = self.descriptor().inventory;
        match self {
            Self::Routing(_) => {
                super::receipts::match_legacy(&mut replay[key]["stock"], &state[key]["stock"])
            }
            Self::Process(_) => crate::factory::inventory::match_legacy_claims(
                &mut replay[key]["ledger"],
                &state[key]["ledger"],
            ),
            _ => crate::factory::inventory::match_legacy_claims(&mut replay[key], &state[key]),
        }
        // Before input_ids, assembly stored the kit in lineage. The mill
        // already stored full pallet ancestry. Compare the original fields
        // against reconstructed values without changing the live sequence.
        match self {
            Self::Assembly(_) if state[key].get("input_ids").is_none() => {
                let fields = replay[key].as_object_mut().unwrap();
                let inputs = fields.remove("input_ids").unwrap();
                fields.insert("lineage".into(), inputs);
            }
            Self::Process(_) if state[key]["ledger"].get("input_ids").is_none() => {
                replay[key]["ledger"]
                    .as_object_mut()
                    .unwrap()
                    .remove("input_ids");
            }
            _ => {}
        }
        super::stage::match_legacy_trace(&mut replay, state, key);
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
