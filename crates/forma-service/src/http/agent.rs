//! One opt-in simulated machine. Lock order is scenes, then agent.
pub(super) mod history;
mod providers;
use super::*;
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader},
    path::PathBuf,
    process::{Command as Process, Stdio},
    time::{Duration, Instant},
};

pub(super) type Slot = Arc<Mutex<Option<Run>>>;
pub(super) struct Run {
    id: String,
    choice: providers::Choice,
    history: Option<history::History>,
    history_error: bool,
    scene: String,
    revision: u64,
    status: &'static str,
    events: Vec<Value>,
    evaluation: Value,
    folder: PathBuf,
    sequence: u64,
    pending: Option<String>,
    revised: bool,
    budget: Value,
    failure: Value,
    fault: Option<Value>,
    started: Instant,
    _trace: Option<tempfile::TempDir>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Run {
    fn active(&self) -> bool {
        matches!(self.status, "running" | "paused" | "stopping")
    }
    fn snapshot(&self, after: usize) -> Value {
        let events = self.events.get(after..).unwrap_or_default();
        json!({"version":1,"session_id":self.id,"scene_id":self.scene,"revision":self.revision,
            "archived":false,"choice":self.choice,"history_error":self.history_error,"status":self.status,"pending":self.pending,"sequence":self.sequence,
            "budget":self.budget,"failure":self.failure,"fault":self.fault,"elapsed":self.started.elapsed().as_secs(),
            "events":events,"cursor":self.events.len(),"evaluation":self.evaluation})
    }
}

/// Stop the inference process before the service relinquishes the workspace.
pub(super) fn shutdown(slot: Slot) {
    let worker = slot.lock().ok().and_then(|mut guard| {
        let run = guard.as_mut()?;
        if run.active() {
            run.status = "stopping";
        }
        run.worker.take()
    });
    if let Some(handle) = worker {
        let _ = handle.join();
    }
}

fn conflict(message: &str) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "AGENT_SESSION", "agent", message)
}
pub(super) fn allow_write(state: &AppState, id: &str) -> Result<(), ApiError> {
    if state
        .agent
        .lock()
        .map_err(|_| poisoned())?
        .as_ref()
        .is_some_and(|run| run.active() && run.scene == id)
    {
        return Err(conflict("Stop the active agent before editing this scene"));
    }
    Ok(())
}

struct Machine {
    root: PathBuf,
    scene: Scene,
    objective: String,
}
fn machine() -> Result<Machine, ApiError> {
    let root = std::env::var_os("FORMA_AGENT_TRIAL")
        .map(PathBuf::from)
        .ok_or_else(|| {
            conflict("Set FORMA_AGENT_TRIAL on the simulation host to enable the SO-101 example")
        })?;
    let invalid = || conflict("Invalid SO-101 package, observation scope or objective");
    let scope: Value = serde_json::from_reader(
        File::open(root.join("fixture/observation.json")).map_err(|_| invalid())?,
    )
    .map_err(|_| invalid())?;
    let scene: Scene = serde_json::from_value(scope["scene"].clone()).map_err(|_| invalid())?;
    if scene.id != "so101-manipulation"
        || !root.join("fixture/machine-package.json").is_file()
        || !root.join("goal.json").is_file()
    {
        return Err(invalid());
    }
    let objective = fs::read_to_string(root.join("objective.txt")).map_err(|_| invalid())?;
    Ok(Machine {
        root,
        scene,
        objective,
    })
}

pub(super) async fn open(State(state): State<AppState>) -> ApiResult {
    let m = machine()?;
    let exists = {
        let scenes = state.scenes.lock().map_err(|_| poisoned())?;
        if let Some(s) = scenes.get(&m.scene.id) {
            if s.editor.scene() != &m.scene {
                return Err(conflict("Scene differs from the configured machine"));
            }
            true
        } else {
            false
        }
    };
    if !exists {
        let _ = load(
            State(state.clone()),
            Ok(Json(LoadScene::Native {
                document: Box::new(m.scene.clone()),
            })),
        )
        .await?;
    }
    let slot = state.agent.lock().map_err(|_| poisoned())?;
    Ok(Json(
        json!({"version":1,"scene_id":m.scene.id,"revision":m.scene.revision,
        "choices":providers::available(),"objective":m.objective.trim(),"session_id":slot.as_ref().map(|r|&r.id)}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Start {
    provider: Option<String>,
    model: Option<String>,
    scene_id: String,
    revision: u64,
    objective: String,
}

pub(super) async fn start(
    State(state): State<AppState>,
    body: Result<Json<Start>, JsonRejection>,
) -> ApiResult {
    let request = decode(body)?;
    let objective = request.objective.trim();
    if objective.is_empty() || objective.len() > 16384 {
        return Err(conflict("Enter an objective up to 16384 bytes"));
    }
    let m = machine()?;
    let scenes = state.scenes.lock().map_err(|_| poisoned())?;
    ensure_recovered(&state)?;
    let scene = scenes
        .get(&request.scene_id)
        .ok_or_else(missing)?
        .editor
        .scene();
    if scene.revision != request.revision || scene != &m.scene {
        return Err(conflict("Stale scene or unsupported machine"));
    }
    let mut slot = state.agent.lock().map_err(|_| poisoned())?;
    if slot.as_ref().is_some_and(Run::active) {
        return Err(conflict("Agent already active"));
    }
    let runner = std::env::var_os("FORMA_AGENT_RUNNER")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
        .ok_or_else(|| {
            conflict("Configure the absolute path to live_reasoning in FORMA_AGENT_RUNNER")
        })?;
    let choice = providers::select(&request)?;
    if !std::env::var_os("FORMA_AGENT_EVALUATOR")
        .map(PathBuf::from)
        .is_some_and(|p| p.is_absolute() && p.is_file())
    {
        return Err(conflict(
            "Configure the absolute path to evaluate-embodied-session.py in FORMA_AGENT_EVALUATOR",
        ));
    }
    let failure = |_| conflict("Cannot prepare local agent session");
    let archive = std::env::var_os("FORMA_AGENT_TRACES");
    let dir = match &archive {
        Some(base) => tempfile::Builder::new().prefix("agent-").tempdir_in(base),
        None => tempfile::tempdir(),
    }
    .map_err(failure)?;
    let path = dir.path().to_owned();
    fs::write(path.join("objective.txt"), objective).map_err(failure)?;
    let check = objective == m.objective.trim();
    let id = uuid::Uuid::new_v4().to_string();
    fs::write(path.join("session-id.txt"), &id).map_err(failure)?;
    let mut run = Run {
        choice,
        history: history::History::create(&id).map_err(failure)?,
        history_error: false,
        id,
        scene: request.scene_id,
        revision: request.revision,
        status: "running",
        events: vec![json!({"objective":objective})],
        evaluation: Value::Null,
        folder: path.clone(),
        sequence: 0,
        pending: None,
        revised: false,
        budget: Value::Null,
        failure: Value::Null,
        fault: None,
        started: Instant::now(),
        _trace: if archive.is_some() {
            let _ = dir.keep();
            None
        } else {
            Some(dir)
        },
        worker: None,
    };
    run.checkpoint().map_err(failure)?;
    let response = run.snapshot(0);
    *slot = Some(run);
    let shared = state.agent.clone();
    let worker = std::thread::Builder::new()
        .spawn(move || {
            let result = execute(&shared, runner, m.root, path, check);
            if let Ok(mut lock) = shared.lock() {
                if let Some(run) = lock.as_mut() {
                    if let Some(action) = run.pending.take() {
                        run.events.push(json!({"interrupted":action}));
                    }
                    run.status = if run.status == "stopping" && run.fault.is_none() {
                        run.failure = Value::Null;
                        "cancelled"
                    } else {
                        match result {
                            Ok((status, report)) => {
                                run.evaluation = report;
                                if run.fault.is_some() {
                                    "failed"
                                } else {
                                    status
                                }
                            }
                            Err(_) => "failed",
                        }
                    };
                    run.history_error = run.checkpoint().is_err();
                }
            }
        })
        .map_err(|_| {
            *slot = None;
            conflict("Agent worker unavailable")
        })?;
    slot.as_mut().unwrap().worker = Some(worker);
    Ok(Json(response))
}

#[derive(Deserialize)]
pub(super) struct Cursor {
    #[serde(default)]
    after: usize,
}
pub(super) async fn status(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::extract::Query(cursor): axum::extract::Query<Cursor>,
) -> ApiResult {
    let slot = state.agent.lock().map_err(|_| poisoned())?;
    let run = slot.as_ref().filter(|r| r.id == id).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "SESSION_NOT_FOUND",
            "id",
            "Agent session no longer available",
        )
    })?;
    Ok(Json(run.snapshot(cursor.after)))
}
pub(super) async fn cancel(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult {
    let mut slot = state.agent.lock().map_err(|_| poisoned())?;
    let run = slot.as_mut().filter(|r| r.id == id).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "SESSION_NOT_FOUND",
            "id",
            "Agent session no longer available",
        )
    })?;
    if run.active() {
        run.status = "stopping"
    }
    Ok(Json(json!({"status":run.status})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Control {
    sequence: u64,
    action: String,
    #[serde(default)]
    text: String,
}

/// Publish one immutable command at a time. Acknowledgements come exclusively
/// from the runner's journal after completing the current step.
pub(super) async fn control(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Result<Json<Control>, JsonRejection>,
) -> ApiResult {
    let request = decode(body)?;
    let mut slot = state.agent.lock().map_err(|_| poisoned())?;
    let run = slot
        .as_mut()
        .filter(|r| r.id == id)
        .ok_or_else(|| conflict("Unknown session"))?;
    let action = request.action.as_str();
    let text = request.text.trim();
    if run.pending.is_some() || request.sequence != run.sequence + 1 || request.sequence > 128 {
        return Err(conflict(
            "Command pending, stale sequence or session control limit reached",
        ));
    }
    match (run.status, action) {
        ("running", "pause") | ("paused", "resume") if text.is_empty() => {}
        ("paused", "revise") | ("running" | "paused", "ask")
            if !text.is_empty() && text.len() <= 4096 => {}
        _ => {
            return Err(conflict(
                "Invalid action or text for the current session state",
            ))
        }
    }
    let event = json!({"sequence":request.sequence,"action":action,"text":text});
    let failure = |_| conflict("Cannot queue control");
    let temp = run.folder.join("pending.tmp");
    fs::write(&temp, event.to_string()).map_err(failure)?;
    fs::rename(
        &temp,
        run.folder
            .join(format!("control-{}.json", request.sequence)),
    )
    .map_err(failure)?;
    run.sequence = request.sequence;
    run.pending = Some(request.action);
    run.events.push(json!({"user":event}));
    Ok(Json(json!({"pending":run.pending,"sequence":run.sequence})))
}

impl Run {
    fn receive(&mut self, entry: &Value) {
        match entry["event"].as_str() {
            Some("budget") => self.budget = entry.clone(),
            Some("outcome") if self.fault.is_none() => self.failure = entry["failure"].clone(),
            Some("control")
                if self.pending.is_some()
                    && entry["sequence"] == self.sequence
                    && entry["action"].as_str() == self.pending.as_deref() =>
            {
                if self.status != "stopping" {
                    self.status = if entry["paused"] == true {
                        "paused"
                    } else {
                        "running"
                    };
                }
                self.revised |= self.pending.as_deref() == Some("revise");
                self.pending = None;
                self.events.push(json!({"ack":entry["action"],"answer":entry["answer"],"objective":entry["objective"]}));
            }
            _ => {
                // Older runners may still issue a final observe. Its rejection
                // belongs in the raw journal and cannot supersede this fault.
                if self.fault.is_some()
                    && matches!(
                        entry["event"].as_str(),
                        Some("native_request" | "native_response")
                    )
                {
                    return;
                }
                if let Some(event) = project(entry) {
                    if self.fault.is_none() && event["fault"].is_object() {
                        self.fault = Some(event["fault"].clone());
                        self.failure = json!("physical_fault");
                    }
                    self.events.push(event)
                }
            }
        }
    }
}

// Never promote a hypothetical closure_preview fault to a live failure.
// Only copy allowlisted fields from the native, already scope-filtered diagnostic.
fn public_fault(reply: &Value) -> Option<Value> {
    let result = &reply["result"];
    let d = if reply["ok"] == false {
        &reply["fault_diagnostic"]
    } else if result["receipt"]["status"] == "faulted" || result["feedback_valid"] == false {
        &result["receipt"]["fault_diagnostic"]
    } else {
        return None;
    };
    if !d.is_object() {
        return None;
    }
    let p = &d["penetration"];
    let pair = &p["violating_pairs"][0];
    Some(json!({"code":d["code"], "action_id":d["action_id"],
        "fault_revision":d["fault_revision"], "sample_time_s":d["sample_time_s"],
        "last_valid_revision":d["last_valid_revision"], "last_valid_time_s":d["last_valid_time_s"],
        "limit_mm":p["limit_mm"], "maximum_mm":p["measured_max_mm"],
        "geometry_pair":pair["geometry_pair"],"scoped_body_pair":pair["scoped_body_pair"],
        "pair_mm":pair["penetration_mm"], "normal_force_n":pair["normal_force_n"]}))
}

// Only expose native measurements and action names. Provider messages stay private.
fn project(entry: &Value) -> Option<Value> {
    match entry["event"].as_str()? {
        "native_request" => Some(
            json!({"tool":entry["command"]["op"],"action":entry["command"]["action"]["action_id"]}),
        ),
        "native_response" => {
            let reply = &entry["reply"];
            let result = &reply["result"];
            let obs = (result["feedback_valid"] != false)
                .then(|| result.get("observation"))
                .flatten()
                .filter(|o| o.is_object())
                .or_else(|| result["recorded_observations"].as_array()?.last());
            let mut event =
                json!({"ok":reply["ok"],"receipt":result["receipt"]["status"],"observation":obs});
            if let Some(fault) = public_fault(reply) {
                event["fault"] = fault;
            }
            if result["status"] == "closure_declined" {
                event["declined"] = result["closure_preview"]["status"].clone();
            }
            Some(event)
        }
        _ => None,
    }
}

fn execute(
    slot: &Slot,
    runner: PathBuf,
    root: PathBuf,
    path: PathBuf,
    check: bool,
) -> io::Result<(&'static str, Value)> {
    let journal = path.join("events.jsonl");
    let trace = path.join("session.json");
    File::create(&journal)?;
    let mut reader = BufReader::new(File::open(&journal)?);
    let mut command = Process::new(runner);
    slot.lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .choice
        .configure(&mut command);
    command
        .arg(
            if std::env::var("FORMA_AGENT_SETTLED_START").as_deref() == Ok("1") {
                "--settled-session"
            } else {
                "--session"
            },
        )
        .arg(std::env::current_exe()?)
        .arg(root.join("fixture/machine-package.json"))
        .arg(root.join("fixture/observation.json"))
        .arg(path.join("objective.txt"))
        .env("FORMA_SESSION_JOURNAL", &journal)
        .env("FORMA_AGENT_CONTROL", &path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(File::create(&trace)?);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    if slot.lock().unwrap().as_ref().unwrap().status == "stopping" {
        return Ok(("cancelled", Value::Null));
    }
    let mut child = command.spawn()?;
    let started = Instant::now();
    let mut line = Vec::new();
    let result = loop {
        let done = child.try_wait()?;
        while let Ok(n) = reader.read_until(b'\n', &mut line) {
            if n == 0 || !line.ends_with(b"\n") {
                break;
            }
            if let Ok(value) = serde_json::from_slice(&line) {
                slot.lock().unwrap().as_mut().unwrap().receive(&value);
            }
            line.clear();
        }
        {
            let mut lock = slot.lock().unwrap();
            let run = lock.as_mut().unwrap();
            run.history_error = run.checkpoint().is_err();
        }
        if let Some(status) = done {
            break status;
        }
        if slot.lock().unwrap().as_ref().unwrap().status == "stopping"
            || started.elapsed() > Duration::from_secs(300)
        {
            #[cfg(unix)]
            let _ = Process::new("/bin/kill")
                .args(["-KILL", "--", &format!("-{}", child.id())])
                .status();
            let _ = child.kill();
            child.wait()?;
            return Ok(("failed", Value::Null));
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    let check = check && !slot.lock().unwrap().as_ref().unwrap().revised;
    if !result.success() && (!check || trace.metadata()?.len() == 0) {
        return Ok(("failed", Value::Null));
    }
    if !check {
        return Ok(("unverified", Value::Null));
    }
    let report = path.join("evaluation.json");
    let evaluator = std::env::var_os("FORMA_AGENT_EVALUATOR").ok_or(io::ErrorKind::NotFound)?;
    Process::new(std::env::var_os("FORMA_AGENT_PYTHON").unwrap_or_else(|| "python3".into()))
        .env_remove("OPENAI_API_KEY")
        .env_remove("OPENROUTER_API_KEY")
        .arg("-I")
        .arg(evaluator)
        .arg(trace)
        .arg(root.join("goal.json"))
        .arg(&report)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    let evaluation: Value = serde_json::from_reader(File::open(report)?)?;
    Ok((
        if result.success() && evaluation["passed"] == true {
            "passed"
        } else {
            "failed"
        },
        evaluation,
    ))
}
