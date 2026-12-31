//! Portable checkpoints for the interactive position and Cartesian profiles. An archive is
//! never deserialized into an Execution or a live agent binding.
use super::*;
use crate::archive;

mod fork;
pub use super::live_credentials::check_html as check_html_metadata;
pub use fork::fork_checkpoint;
pub(super) use fork::Fork;

const SCHEMA: &str = "forma.scene-package/2";
const CARTESIAN: &str = "interactive-cartesian/1";
const PROGRAM: &str = "interactive-program/1";
/// Inclusive solver budget for a supported live checkpoint.
pub const MAX_TICKS: u64 = 100_000;
/// Legacy standalone input order, retained for the four-buffer WASM API.
pub const INPUTS: [&str; 4] = [
    "machine-package.json",
    "configuration.json",
    "observation.json",
    "model.xml",
];
const DOCUMENTS: [&str; 3] = [INPUTS[0], INPUTS[1], INPUTS[2]];
/// Validated relative names and original bytes.
pub type Files = BTreeMap<String, Vec<u8>>;

#[derive(PartialEq, Serialize, Deserialize)]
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lineage: Vec<Fork>,
    tick: u64,
    revision: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pause_revisions: Vec<u64>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inventory: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stock: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    program: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    world_sha256: Option<String>,
}

/// Read exactly the declared workcell inputs through a host's bounded reader.
pub fn read_inputs(mut read: impl FnMut(&str) -> Result<Vec<u8>, String>) -> Result<Files, String> {
    let mut files = Files::new();
    for name in &DOCUMENTS {
        archive::add(&mut files, name.to_string(), read(name)?)?;
    }
    let config: Value =
        serde_json::from_slice(&files["configuration.json"]).map_err(|e| e.to_string())?;
    for artifact in config["artifacts"].as_array().ok_or("Missing artifacts")? {
        let path = artifact["path"].as_str().ok_or("Missing artifact path")?;
        archive::safe_path(path)?;
        archive::add(&mut files, path.into(), read(path)?)?;
    }
    check_inputs(&files).map_err(|e| e.to_string())?;
    Ok(files)
}

/// Validate the closed inventory and bind the original scene, transforms and
/// authoring bytes to the cursor. Standalone legacy inputs omit this digest.
pub fn check_inputs(files: &Files) -> Result<Option<String>, Error> {
    if DOCUMENTS.iter().any(|k| !files.contains_key(*k))
        || files.values().any(|b| b.len() > archive::MAX_FILE)
    {
        return Err(fail("Missing or oversized workcell input"));
    }
    for name in DOCUMENTS {
        live_credentials::check(&files[name])?;
    }
    let config: Value = serde_json::from_slice(&files["configuration.json"])
        .map_err(|_| fail("Invalid configuration"))?;
    let observation: Value = serde_json::from_slice(&files["observation.json"])
        .map_err(|_| fail("Invalid observation"))?;
    let artifacts = config["artifacts"]
        .as_array()
        .ok_or_else(|| fail("Missing artifacts"))?;
    let mut paths = std::collections::BTreeSet::new();
    let mut sources = std::collections::BTreeSet::new();
    let mut total = 0;
    for entry in artifacts {
        let path = entry["path"]
            .as_str()
            .ok_or_else(|| fail("Missing artifact path"))?;
        archive::safe_path(path).map_err(|e| fail(&e))?;
        if DOCUMENTS.contains(&path)
            || ["package.json", "run.json"]
                .iter()
                .any(|name| name.eq_ignore_ascii_case(path))
            || !paths.insert(path)
        {
            return Err(fail("Duplicate artifact"));
        }
        let data = files
            .get(path)
            .ok_or_else(|| fail("Missing pinned artifact"))?;
        total += data.len();
        if total > 128 * 1024 * 1024 {
            return Err(fail("Artifacts exceed 128 MiB"));
        }
        let hash = entry["sha256"]
            .as_str()
            .ok_or_else(|| fail("Missing artifact pin"))?;
        crate::physics::verify_asset(path, data, hash)?;
        if entry.get("editable_for").is_some() || path.to_ascii_lowercase().ends_with(".json") {
            live_credentials::check(data)?;
        }
        if let Some(pin) = entry.get("editable_for") {
            let id = pin["asset_id"]
                .as_str()
                .ok_or_else(|| fail("Missing CAD asset ID"))?;
            let version = pin["asset_version"]
                .as_u64()
                .ok_or_else(|| fail("Missing CAD version"))?;
            if !sources.insert((id, version))
                || !observation["scene"]["assets"]
                    .as_array()
                    .is_some_and(|assets| {
                        assets.iter().any(|a| {
                            a["id"] == id
                                && a["filesystem_version"] == version
                                && a["source_digest"]
                                    .as_str()
                                    .is_some_and(|d| d.strip_prefix("sha256:").unwrap_or(d) == hash)
                        })
                    })
            {
                return Err(fail("Conflicting editable asset pin"));
            }
        }
        if entry.get("editable_for").is_some() || path.ends_with(".forma.json") {
            validate_design(data)?;
        }
    }
    let model = config["model"]
        .as_str()
        .ok_or_else(|| fail("Missing model"))?;
    if files.len() != paths.len() + 3 || !paths.contains(model) {
        return Err(fail("Unlisted input or unpinned model"));
    }
    if paths.len() == 1
        && config.get("live_inventory").is_none()
        && !super::sequence::pinned(&config)
        && model == "model.xml"
        && (config.get("cartesian").is_none() || config.get("instance_controls").is_some())
    {
        return Ok(None);
    }
    Ok(Some(inputs_digest(files)))
}

fn inputs_digest(files: &Files) -> String {
    let mut digest = Sha256::new();
    for (path, bytes) in files {
        digest.update((path.len() as u64).to_le_bytes());
        digest.update(path.as_bytes());
        digest.update(Sha256::digest(bytes));
    }
    format!("{:x}", digest.finalize())
}

fn validate_design(data: &[u8]) -> Result<(), Error> {
    if data.len() > 1_000_000 {
        return Err(fail("Design too large"));
    }
    let design: Value =
        serde_json::from_slice(data).map_err(|_| fail("Invalid Workbench document"))?;
    if design["version"] != 1 || design["nodes"].as_array().is_none_or(Vec::is_empty) {
        return Err(fail("Expected Workbench v1 feature tree"));
    }
    let load = json!({"op":"load","nodes":design["nodes"]});
    crate::workbench::Design::default()
        .edit(0, &load.to_string(), true)
        .map_err(|e| fail(&e))?;
    Ok(())
}

// MuJoCo 4.1 integration layout starts with time, qpos, qvel. Activation
// and history precede warm starts. Never apply a relative tolerance to a
// large force, a clock, an actuator or any other user-controlled channel.
fn free_body_roundoff(
    saved: &[f64],
    actual: &[f64],
    model: &Value,
    velocity: usize,
    warmstart: usize,
) -> bool {
    let Some(types) = model["jnt_type"].as_array() else {
        return false;
    };
    if saved.len() != actual.len()
        || velocity < 1
        || warmstart < velocity
        || warmstart > actual.len()
    {
        return false;
    }
    let mut limits = vec![0.0; actual.len()];
    for (j, kind) in types.iter().enumerate() {
        if kind != 0 {
            continue;
        } // mjJNT_FREE
        let address = |field: &str| {
            model[field][j]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
        };
        let (Some(q), Some(v)) = (address("jnt_qposadr"), address("jnt_dofadr")) else {
            return false;
        };
        if q.saturating_add(7) > velocity - 1
            || v.saturating_add(6) > warmstart - velocity
            || v.saturating_add(6) > actual.len() - warmstart
        {
            return false;
        }
        limits[1 + q..1 + q + 7].fill(1e-13);
        limits[velocity + v..velocity + v + 6].fill(1e-12);
        limits[warmstart + v..warmstart + v + 6].fill(1e-10);
    }
    saved
        .iter()
        .zip(actual)
        .zip(limits)
        .all(|((&a, &b), limit)| (a - b).abs() <= limit)
}

impl Cursor {
    /// Validate inventory, solver compatibility and bounds before loading a model.
    pub fn read(bytes: &[u8]) -> Result<(Files, Self), Error> {
        Self::decode(bytes, false)
    }

    /// Check both the live profile and the additional disclosure boundary for HTML.
    pub fn read_html(bytes: &[u8]) -> Result<(Files, Self), Error> {
        Self::decode(bytes, true)
    }

    fn decode(bytes: &[u8], html: bool) -> Result<(Files, Self), Error> {
        let files = archive::decode(bytes, SCHEMA).map_err(|s| fail(&s))?;
        Self::from_files(files, html)
    }

    pub(crate) fn from_files(mut files: Files, html: bool) -> Result<(Files, Self), Error> {
        let run = files
            .remove("run.json")
            .ok_or_else(|| fail("Missing live checkpoint"))?;
        let world_sha256 = check_inputs(&files)?;
        let config: Value = serde_json::from_slice(&files["configuration.json"])
            .map_err(|_| fail("Invalid configuration"))?;
        if html {
            for (name, data) in &files {
                if config["model"].as_str() == Some(name.as_str()) {
                    live_credentials::check_model(data)?;
                } else if name.to_ascii_lowercase().ends_with(".json") {
                    live_credentials::check_html(data)?;
                }
            }
            live_credentials::check_html(&run)?;
        } else {
            live_credentials::check(&run)?;
        }
        let cursor: Self =
            serde_json::from_slice(&run).map_err(|_| fail("Malformed live checkpoint"))?;
        if cursor.inventory.is_some()
            && (world_sha256.is_none()
                || cursor.target.is_null()
                || cursor.factory.is_some()
                || cursor.stock.is_some())
        {
            return Err(fail(
                "Inventory requires an exclusive pinned instance workcell",
            ));
        }
        for p in super::sequence::PROFILES {
            if config.get(p.input).is_some() != (cursor.profile == p.profile) {
                return Err(fail(&format!("Invalid {} profile", p.inventory)));
            }
        }
        let program = config.get("live_program").is_some();
        if program != (cursor.profile == PROGRAM)
            || program != cursor.program.is_some()
            || program
                && (world_sha256.is_none()
                    || !cursor.target.is_null()
                    || cursor.factory.is_some()
                    || cursor.stock.is_some()
                    || !cursor.remaining.is_empty()
                    || !cursor.lineage.is_empty()
                    || cursor.moves.iter().any(|m| !m.instance.is_empty()))
        {
            return Err(fail("Invalid gantry program checkpoint"));
        }
        if cursor.profile == CARTESIAN
            && (cursor.remainder != 0.
                || world_sha256.is_none()
                || !cursor.target.is_null()
                || cursor.factory.is_some()
                || !cursor.remaining.is_empty()
                || cursor
                    .moves
                    .iter()
                    .any(|m| !m.instance.is_empty() || m.status != "completed")
                || config["cartesian"]["site"].as_str().is_none())
        {
            return Err(fail("Invalid Cartesian checkpoint"));
        }
        if cursor.world_sha256 != world_sha256 {
            return Err(fail("World input digest mismatch"));
        }
        cursor.check()?;
        cursor.check_lineage(&files)?;
        Ok((files, cursor))
    }

    fn encode(&self, mut files: Files) -> Result<Vec<u8>, Error> {
        self.check_lineage(&files)?;
        let run = serde_json::to_vec(self).map_err(|_| fail("Cannot encode checkpoint"))?;
        live_credentials::check(&run)?;
        archive::add(&mut files, "run.json".into(), run).map_err(|s| fail(&s))?;
        archive::encode(files, SCHEMA).map_err(|s| fail(&s))
    }

    fn check(&self) -> Result<(), Error> {
        // Validate even the pending key before a fork can replace it.
        let mut requests = std::collections::BTreeSet::new();
        if self.moves.iter().any(|m| {
            let id = &m.request.request_id;
            id.trim().is_empty() || id.len() > 128 || !requests.insert(id)
        }) {
            return Err(fail("Invalid or duplicate checkpoint request"));
        }
        let factory_profile = self.factory.is_some();
        if self.profile
            != (if self.program.is_some() {
                PROGRAM
            } else if self.target.is_null() {
                CARTESIAN
            } else if self
                .inventory
                .as_ref()
                .is_some_and(|v| v.get("transfer").is_some())
            {
                "interactive-transfer/1"
            } else if self
                .inventory
                .as_ref()
                .is_some_and(|v| v.get("batch").is_some())
            {
                "interactive-batch/1"
            } else if let Some(inv) = &self.inventory {
                super::sequence::PROFILES
                    .iter()
                    .find(|p| inv.get(p.inventory).is_some())
                    .map_or("interactive-inventory/1", |p| p.profile)
            } else if factory_profile {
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
            || self.pause_revisions.len() > MAX_TICKS as usize
            || self.revision
                != self.tick + self.moves.len() as u64 + 2 * self.pause_revisions.len() as u64
            || self
                .pause_revisions
                .iter()
                .any(|&r| r >= self.revision.saturating_sub(1))
            || self.pause_revisions.windows(2).any(|w| w[1] < w[0] + 2)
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
        self.moves
            .last()
            .filter(|m| !m.instance.is_empty())
            .map(|m| m.instance.as_str())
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
    /// Digest of all original project inputs for profiles that pin a world.
    pub fn world_sha256(&self) -> Option<&str> {
        self.world_sha256.as_deref()
    }

    /// Exact number of integrated steps, excluding command revisions.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Compare an independent replay before installation. Only stock-bearing
    /// Cartesian runs can admit free-body roundoff. Layout comes from the
    /// newly compiled engine, never the archive. Return the original values.
    pub fn verified_replay(
        &self,
        actual: &[f64],
        model: &Value,
        velocity: usize,
        warmstart: usize,
    ) -> Result<&[f64], Error> {
        if actual == self.integration {
            return Ok(&self.integration);
        }
        if self.profile == CARTESIAN
            && self.stock.is_some()
            && free_body_roundoff(&self.integration, actual, model, velocity, warmstart)
        {
            return Ok(&self.integration);
        }
        Err(fail("Solver state differs from verified checkpoint"))
    }

    /// Require exact full-vector readback after installing a verified state.
    /// Never install arbitrary values from a ZIP into the solver.
    pub fn verified_state(&self, actual: &[f64]) -> Result<&[f64], Error> {
        if actual != self.integration {
            return Err(fail("Solver state differs from verified checkpoint"));
        }
        Ok(&self.integration)
    }
}

impl Execution {
    fn recorded_moves(session: &Interactive) -> Result<Vec<Move>, Error> {
        let mut moves = Vec::new();
        for (request, receipt) in session.requests.values() {
            let mut request = request.clone();
            let instance = if session.target.is_none() {
                ""
            } else {
                let instance = receipt["target"]["instance_id"]
                    .as_str()
                    .ok_or_else(|| fail("Missing instance"))?;
                session.agents.binding(instance, &request.action_id)?;
                instance
            };
            // Session nonces occur in both the original target and its request ID.
            if session.lineage.is_empty() && receipt["target"]["session_id"].is_string() {
                request.request_id = format!("history-{}", request.expected_revision);
            }
            let positions = if receipt["feedback"]["positions"].is_object() {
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
        Ok(moves)
    }

    /// Capture between ticks. This leaves the owner's clocks and leases unchanged.
    pub fn save_live(
        &self,
        files: Files,
        integration: Vec<f64>,
        remaining: Vec<instance::Position>,
    ) -> Result<Vec<u8>, Error> {
        let world_sha256 = check_inputs(&files)?;
        let session = self
            .interactive
            .as_ref()
            .ok_or_else(|| fail("Expected interactive execution"))?;
        if session.program.as_ref().is_some_and(|p| !p.started())
            || (session.sequence.is_some() && session.requests.is_empty())
        {
            return Err(fail("Start the pinned program before capture"));
        }
        if (session.batch.is_some() || session.sequence.is_some()) && !remaining.is_empty() {
            return Err(fail("Batch commands must come from the pinned program"));
        }
        let target = session.target.clone().unwrap_or(Value::Null);
        if target.is_null()
            && ((session.program.is_none() && self.status != "waiting_for_action")
                || session.production.is_some()
                || !remaining.is_empty()
                || serde_json::from_slice::<Value>(&files["configuration.json"])
                    .map_err(|_| fail("Invalid configuration"))?["cartesian"]["site"]
                    .as_str()
                    .is_none())
        {
            return Err(fail("Expected idle Cartesian workcell or pinned instance"));
        }
        if !matches!(self.status.as_str(), "running" | "waiting_for_action")
            || (self.held_grasp.is_some() && session.program.is_none())
        {
            return Err(fail("Only active or idle position workcells can be saved"));
        }
        let moves = Self::recorded_moves(session)?;
        let tick = self.live_tick()?;
        let cursor = Cursor {
            world_sha256,
            lineage: session.lineage.clone(),
            program: session.program.as_ref().map(|p| p.snapshot()),
            profile: if session.program.is_some() {
                PROGRAM
            } else if target.is_null() {
                CARTESIAN
            } else if session.transfer.is_some() {
                "interactive-transfer/1"
            } else if session.batch.is_some() {
                "interactive-batch/1"
            } else if let Some(sequence) = &session.sequence {
                sequence.profile()
            } else if session.inventory.is_some() {
                "interactive-inventory/1"
            } else if session.production.is_some() {
                "interactive-factory/1"
            } else {
                "interactive-position/1"
            }
            .into(),
            stock: session.stock.as_ref().map(|s| s.snapshot()),
            inventory: session.inventory_snapshot(),
            factory: session.production.as_ref().map(|f| f.snapshot()),
            engine: "4.1.0".into(),
            spec: 32767,
            target,
            tick,
            revision: session.revision,
            pause_revisions: session.pause_revisions.clone(),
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
        cursor.encode(files)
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
            || session.target.as_ref().unwrap_or(&Value::Null) != &cursor.original_target()
            || self.status != "waiting_for_action"
        {
            return Err(fail("Checkpoint requires a fresh matching workcell"));
        }
        cursor.check_tail(self)?;
        if let Some(expected) = &cursor.program {
            // Reissue only the pinned instructions, never archived commands,
            // and rebuild the entire observation window even mid-grasp.
            self.start_program()?;
            self.replay_active(cursor, engine, Self::tick)?;
            let s = self.interactive.as_ref().unwrap();
            if s.program.as_ref().unwrap().snapshot() != *expected
                || Self::recorded_moves(s)? != cursor.moves
                || (!self.is_running() && cursor.remainder != 0.)
            {
                return Err(fail("Program evidence or commands differ from replay"));
            }
        } else {
            self.replay_moves(cursor, engine)?;
        }
        if self.live_tick()? != cursor.tick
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
        if self
            .interactive
            .as_ref()
            .and_then(|s| s.stock.as_ref())
            .map(|s| s.snapshot())
            != cursor.stock
        {
            return Err(fail("Stock differs from verified pull history"));
        }
        if restored != cursor.factory {
            return Err(fail("Factory state differs from verified workcell history"));
        }
        let session = self
            .interactive
            .as_mut()
            .ok_or_else(|| fail("Missing interactive workcell"))?;
        match (session.inventory.as_mut(), &cursor.inventory) {
            (Some(inventory), Some(state)) => {
                if let Some(transfer) = &mut session.transfer {
                    transfer.restore(
                        inventory,
                        state,
                        cursor.tick,
                        self.status == "waiting_for_action",
                    )?;
                } else if let Some(batch) = &session.batch {
                    if batch.snapshot(inventory) != *state
                        || !cursor.remaining.is_empty()
                        || batch.running() != (self.status == "running")
                    {
                        return Err(fail(
                            "Batch evidence or command history differs from replay",
                        ));
                    }
                } else {
                    inventory.restore(state, cursor.tick)?
                }
            }
            (None, Some(state)) if session.sequence.is_some() => {
                session.sequence.as_ref().unwrap().verify(
                    state,
                    self.status == "running",
                    !cursor.remaining.is_empty(),
                )?;
            }
            (None, None) if session.sequence.is_none() => {}
            _ => return Err(fail("Live inventory configuration and checkpoint differ")),
        }
        if let Some(edge) = cursor.lineage.last() {
            session.agents.select_run(&edge.run_id);
            session.target = Some(cursor.target.clone());
            session.lineage = cursor.lineage.clone();
        }
        self.remainder = cursor.remainder;
        Ok(())
    }

    // Re-apply clock controls only at a running boundary, including immediately
    // after dispatch and after the last saved step. They never call the engine.
    fn replay_active<P: Physics>(
        &mut self,
        cursor: &Cursor,
        engine: &mut P,
        step: fn(&mut Self, &mut P) -> Result<(), Error>,
    ) -> Result<(), Error> {
        while self.is_running() {
            let session = self.interactive.as_ref().unwrap();
            if cursor.pause_revisions.get(session.pause_revisions.len()) == Some(&session.revision)
            {
                self.pause();
                self.start()?;
            } else if session.integrated_steps < cursor.tick {
                step(self, engine)?;
            } else {
                break;
            }
        }
        Ok(())
    }

    fn replay_moves(&mut self, cursor: &Cursor, engine: &mut impl Physics) -> Result<(), Error> {
        let cartesian = cursor.profile == CARTESIAN;
        for (index, m) in cursor.moves.iter().enumerate() {
            if cartesian {
                // Only idle samples may bridge a gap before the next request.
                while self.runtime_revision().unwrap() < m.request.expected_revision {
                    if self.live_tick()? >= cursor.tick {
                        return Err(fail("Invalid idle interval"));
                    }
                    self.wait(self.timestep, engine)?;
                }
            }
            let session = self.interactive.as_ref().unwrap();
            if session.revision != m.request.expected_revision
                || session.requests.contains_key(&m.request.request_id)
                || self.status != "waiting_for_action"
            {
                return Err(fail("Invalid checkpoint event order"));
            }
            if cartesian {
                self.dispatch(m.request.clone())?;
            } else {
                let mut binding = session.agents.binding(&m.instance, &m.request.action_id)?;
                if let Some(edge) = cursor.owner(index) {
                    binding.target["run_id"] = json!(edge.run_id);
                }
                self.interactive.as_mut().unwrap().agents.active = Some(binding.clone());
                self.dispatch_bound(m.request.clone(), Some(&binding))?;
                self.interactive.as_mut().unwrap().agents.active = None;
            }
            self.replay_active(cursor, engine, Self::integrate_tick)?;
            let session = self.interactive.as_ref().unwrap();
            let receipt = &session.requests[&m.request.request_id].1;
            if receipt["status"] != m.status
                || receipt["time_s"] != m.time_s
                || receipt["feedback"]["positions"] != json!(m.positions)
            {
                return Err(fail("Checkpoint receipt differs from measured execution"));
            }
        }
        if cartesian {
            if self.is_running() || self.held_grasp.is_some() {
                return Err(fail("Expected idle Cartesian checkpoint"));
            }
            while self.live_tick()? < cursor.tick {
                self.wait(self.timestep, engine)?;
            }
        }
        Ok(())
    }

    /// Count accepted physics samples independently of control and command revisions.
    pub fn live_tick(&self) -> Result<u64, Error> {
        self.interactive
            .as_ref()
            .map(|s| s.integrated_steps)
            .ok_or_else(|| fail("Expected interactive workcell"))
    }

    /// Inventory revisions are independent of motion requests. The solver clock
    /// supplies the only valid timestamp for a new transaction.
    pub fn live_inventory(&mut self, input: &str) -> Result<Value, Error> {
        live_credentials::check(input.as_bytes())?;
        let tick = self.live_tick()?;
        let session = self
            .interactive
            .as_mut()
            .ok_or_else(|| fail("Expected interactive workcell"))?;
        if session.sequence.is_some() || session.batch.is_some() {
            if serde_json::from_str::<String>(input).ok().as_deref() != Some("inspect") {
                return Ok(serde_json::json!({"ok":false,"error":{"code":"EVIDENCE_REQUIRED"}}));
            }
            return Ok(serde_json::json!({"ok":true,"state":session.inventory_snapshot()}));
        }
        let inventory = session
            .inventory
            .as_mut()
            .ok_or_else(|| fail("No live inventory"))?;
        let result = match &mut session.transfer {
            Some(t) => t.request(inventory, input, tick, self.status == "waiting_for_action"),
            None => inventory.request(input, tick),
        };
        let mut reply = result.unwrap_or_else(|e| serde_json::json!({"ok":false,"error":e}));
        if let Some(edge) = session.lineage.last() {
            reply["run_id"] = json!(edge.run_id);
        }
        Ok(reply)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_free_body_replay_words_may_differ() {
        // One slide, one free body, two history words and a control.
        let model = json!({"jnt_type":[2,0],"jnt_qposadr":[0,1],"jnt_dofadr":[0,1]});
        let saved = [0.0; 26];
        let check = |state: &[f64]| free_body_roundoff(&saved, state, &model, 9, 18);
        for (index, limit) in [(2, 1e-13), (10, 1e-12), (19, 1e-10)] {
            let mut actual = saved;
            actual[index] = limit;
            assert!(check(&actual));
            actual[index] = 2. * limit;
            assert!(!check(&actual));
            actual[index] = f64::NAN;
            assert!(!check(&actual));
        }
        for index in [0, 1, 9, 16, 17, 18, 25] {
            let mut actual = saved;
            actual[index] = 1e-16;
            assert!(!check(&actual));
        }
        assert!(!check(&saved[..25]));
        assert!(!free_body_roundoff(&saved, &saved, &model, 8, 18));
    }
}
