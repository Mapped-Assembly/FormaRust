//! Portable checkpoints for the interactive position profile. An archive is
//! never deserialized into an Execution or a live agent binding.
use super::*;
use crate::archive;

const SCHEMA: &str = "forma.scene-package/2";
const MAX_TICKS: u64 = 100_000;
/// Files accepted by the self-contained, single MJCF profile.
pub const INPUTS: [&str; 4] = [
    "machine-package.json",
    "configuration.json",
    "observation.json",
    "model.xml",
];
/// Validated relative names and original bytes.
pub type Files = BTreeMap<String, Vec<u8>>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    instance: String,
    request: ActionRequest,
    status: String,
    time_s: f64,
    positions: Option<Map>,
}

/// Simulation-only checkpoint. The scheduler is rebuilt from checked moves
/// in a private engine before the solver vector may be installed.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    profile: String,
    engine: String,
    spec: u32,
    target: Value,
    tick: u64,
    revision: u64,
    timestep: f64,
    remainder: f64,
    elapsed: f64,
    satisfied: Option<f64>,
    controls: Map,
    moves: Vec<Move>,
    remaining: Vec<instance::Position>,
    integration: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    factory: Option<Value>,
}

fn check_inputs(files: &Files) -> Result<(), Error> {
    if files.len() != INPUTS.len()
        || INPUTS.iter().any(|k| !files.contains_key(*k))
        || files.values().any(|b| b.len() > archive::MAX_FILE)
    {
        return Err(fail(
            "Live checkpoints require one self-contained model.xml and three workcell JSON files",
        ));
    }
    let config: Value = serde_json::from_slice(&files["configuration.json"])
        .map_err(|_| fail("Invalid configuration"))?;
    if config["model"] != "model.xml"
        || config["artifacts"].as_array().map(Vec::len) != Some(1)
        || config["artifacts"][0]["path"] != "model.xml"
        || config["artifacts"][0]["sha256"] != format!("{:x}", Sha256::digest(&files["model.xml"]))
    {
        return Err(fail(
            "Live checkpoint requires a pinned standalone model.xml",
        ));
    }
    Ok(())
}

impl Cursor {
    /// Validate inventory, solver compatibility and bounds before loading a model.
    pub fn read(bytes: &[u8]) -> Result<(Files, Self), Error> {
        let mut files = archive::decode(bytes, SCHEMA).map_err(|s| fail(&s))?;
        let run = files
            .remove("run.json")
            .ok_or_else(|| fail("Missing live checkpoint"))?;
        check_inputs(&files)?;
        let cursor: Self =
            serde_json::from_slice(&run).map_err(|_| fail("Malformed live checkpoint"))?;
        cursor.check()?;
        Ok((files, cursor))
    }

    fn check(&self) -> Result<(), Error> {
        let factory_profile = self.factory.is_some();
        if self.profile
            != (if factory_profile {
                "interactive-factory/1"
            } else {
                "interactive-position/1"
            })
            || self
                .factory
                .as_ref()
                .is_some_and(|f| f["tick"] != self.tick)
            || self.engine != "4.1.0"
            || self.spec != 32767
            || self.moves.len() > 256
            || self.tick > MAX_TICKS
            || self.revision != self.tick + self.moves.len() as u64
            || self.remainder < 0.
            || self.remainder >= self.timestep
            || self.integration.is_empty()
            || self.integration.iter().any(|v| !v.is_finite())
            || (self.integration[0] - self.tick as f64 * self.timestep).abs() > 1e-8
        {
            return Err(fail("Incompatible solver, clock or checkpoint limits"));
        }
        Ok(())
    }
    /// Inert waypoints for the last machine. Never dispatch these during load.
    pub fn remaining(&self) -> &[instance::Position] {
        &self.remaining
    }

    /// The last machine is the only possible owner of a saved program tail.
    pub fn last_instance(&self) -> Option<&str> {
        self.moves.last().map(|m| m.instance.as_str())
    }

    fn check_tail(&self, run: &Execution) -> Result<(), Error> {
        if self.remaining.is_empty() {
            return Ok(());
        }
        if self.remaining.len() > 31 || self.remaining.len() + self.moves.len() > 256 {
            return Err(fail("Invalid outstanding program size"));
        }
        let last = self
            .moves
            .last()
            .ok_or_else(|| fail("Unbound remaining steps"))?;
        let session = run
            .interactive
            .as_ref()
            .ok_or_else(|| fail("Missing workcell"))?;
        let binding = session
            .agents
            .binding(&last.instance, &last.request.action_id)?;
        for step in &self.remaining {
            validate_invocation(
                &session.definitions,
                &run.axes,
                &run.feedback,
                binding.invocation(step.clone())?,
            )?;
        }
        Ok(())
    }
    /// Exact number of integrated steps, excluding command revisions.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Check the complete vector against an independently reconstructed state.
    /// Never install arbitrary values from a ZIP into the solver.
    pub fn verified_state(&self, actual: &[f64]) -> Result<&[f64], Error> {
        if actual != self.integration {
            return Err(fail("Solver state differs from verified checkpoint"));
        }
        Ok(&self.integration)
    }
}

impl Execution {
    /// Capture between ticks. This leaves the owner's clocks and leases unchanged.
    pub fn save_live(
        &self,
        mut files: Files,
        integration: Vec<f64>,
        remaining: Vec<instance::Position>,
    ) -> Result<Vec<u8>, Error> {
        check_inputs(&files)?;
        let session = self
            .interactive
            .as_ref()
            .ok_or_else(|| fail("Expected interactive execution"))?;
        let target = session
            .target
            .clone()
            .ok_or_else(|| fail("Expected pinned workcell"))?;
        if !matches!(self.status.as_str(), "running" | "waiting_for_action")
            || self.held_grasp.is_some()
        {
            return Err(fail("Only active or idle position workcells can be saved"));
        }
        let mut moves = Vec::new();
        for (request, receipt) in session.requests.values() {
            let mut request = request.clone();
            let instance = receipt["target"]["instance_id"]
                .as_str()
                .ok_or_else(|| fail("Missing instance"))?;
            session.agents.binding(instance, &request.action_id)?;
            // Session nonces occur in both the original target and its request ID.
            if receipt["target"]["session_id"].is_string() {
                request.request_id = format!("history-{}", request.expected_revision);
            }
            let positions = if receipt["status"] == "completed" {
                Some(
                    serde_json::from_value(receipt["feedback"]["positions"].clone())
                        .map_err(|_| fail("Missing measurements"))?,
                )
            } else {
                None
            };
            moves.push(Move {
                instance: instance.into(),
                request,
                status: receipt["status"].as_str().unwrap_or_default().into(),
                time_s: receipt["time_s"]
                    .as_f64()
                    .ok_or_else(|| fail("Missing receipt time"))?,
                positions,
            });
        }
        moves.sort_by_key(|m| m.request.expected_revision);
        let tick = session
            .revision
            .checked_sub(moves.len() as u64)
            .ok_or_else(|| fail("Invalid revision"))?;
        let cursor = Cursor {
            profile: if session.production.is_some() {
                "interactive-factory/1"
            } else {
                "interactive-position/1"
            }
            .into(),
            factory: session.production.as_ref().map(|f| f.snapshot()),
            engine: "4.1.0".into(),
            spec: 32767,
            target,
            tick,
            revision: session.revision,
            timestep: self.timestep,
            remainder: if self.is_running() {
                self.remainder
            } else {
                0.0
            },
            elapsed: self.elapsed,
            satisfied: self.satisfied,
            controls: self.controls.clone(),
            moves,
            remaining,
            integration,
        };
        cursor.check()?;
        cursor.check_tail(self)?;
        let run = serde_json::to_vec(&cursor).map_err(|_| fail("Cannot encode checkpoint"))?;
        archive::add(&mut files, "run.json".into(), run).map_err(|s| fail(&s))?;
        archive::encode(files, SCHEMA).map_err(|s| fail(&s))
    }

    /// Reconstruct the command ledger and scheduler on a disposable new host.
    /// Hosts must discard both objects on any failure and verify the full
    /// integration vector before publishing this execution in a frozen state.
    pub fn reconstruct_live<P: Physics>(
        &mut self,
        cursor: &Cursor,
        engine: &mut P,
    ) -> Result<(), Error> {
        let session = self
            .interactive
            .as_ref()
            .ok_or_else(|| fail("Expected interactive execution"))?;
        if self.timestep != cursor.timestep
            || session.revision != 0
            || session.agents.active.is_some()
            || session.target.as_ref() != Some(&cursor.target)
            || self.status != "waiting_for_action"
        {
            return Err(fail("Checkpoint requires a fresh matching workcell"));
        }
        cursor.check_tail(self)?;
        let mut tick = 0;
        for m in &cursor.moves {
            let session = self.interactive.as_ref().unwrap();
            if session.revision != m.request.expected_revision
                || session.requests.contains_key(&m.request.request_id)
                || self.status != "waiting_for_action"
            {
                return Err(fail("Invalid checkpoint event order"));
            }
            let binding = session.agents.binding(&m.instance, &m.request.action_id)?;
            self.interactive.as_mut().unwrap().agents.active = Some(binding.clone());
            self.dispatch_bound(m.request.clone(), Some(&binding))?;
            self.interactive.as_mut().unwrap().agents.active = None;
            while tick < cursor.tick && self.is_running() {
                self.tick(engine)?;
                tick += 1;
            }
            let session = self.interactive.as_ref().unwrap();
            let receipt = &session.requests[&m.request.request_id].1;
            if receipt["status"] != m.status
                || receipt["time_s"] != m.time_s
                || receipt["feedback"]["positions"] != json!(m.positions)
            {
                return Err(fail("Checkpoint receipt differs from measured execution"));
            }
        }
        if tick != cursor.tick
            || self.runtime_revision() != Some(cursor.revision)
            || self.controls != cursor.controls
            || self.elapsed != cursor.elapsed
            || self.satisfied != cursor.satisfied
        {
            return Err(fail("Checkpoint scheduler mismatch"));
        }
        let restored = self
            .interactive
            .as_ref()
            .and_then(|s| s.production.as_ref())
            .map(|f| f.snapshot());
        if restored != cursor.factory {
            return Err(fail("Factory state differs from verified workcell history"));
        }
        self.remainder = cursor.remainder;
        Ok(())
    }

    /// Explicit, bounded continuation, stopping at the next measured action boundary.
    pub fn advance_live<P: Physics>(&mut self, steps: u64, engine: &mut P) -> Result<(), Error> {
        if steps > MAX_TICKS || self.interactive.is_none() {
            return Err(fail("Invalid step count"));
        }
        for _ in 0..steps {
            if !self.is_running() {
                break;
            }
            self.tick(engine)?;
        }
        Ok(())
    }
}
