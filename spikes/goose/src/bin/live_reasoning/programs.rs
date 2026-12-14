//! Opt-in, bounded interpreter. Programs can only call existing scoped tools.
//! No eval, ambient I/O, direct dispatch, reference solutions or implicit retries.
use super::*;
use anyhow::{anyhow, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

const SOURCE_BYTES: usize = 16_384;
const STEPS: usize = 512;
const MAX_DEPTH: usize = 12;

pub(super) const PROMPT: &str = " When the program tool is available, prefer agent-authored programs for repeated calculations, candidate evaluation, or feedback-driven control. A program may perform multiple authorized actions in one invocation without a new model decision for every action. Reassess the fresh scoped state inside the program after each action; the interpreter supplies these observations and retains all authorization and physical guards. Use local variables, arithmetic, bounded loops, measured branches and pinned subprogram calls as needed. Inspect errors and partial progress before revising an unsuccessful program. Discover and inspect saved sources before reuse, bind inputs to current public observations, and save useful completed source versions for later sessions. A completed program or saved skill is not proof of physical task success.";

pub(super) fn directory() -> Option<PathBuf> {
    std::env::var_os("FORMA_SKILL_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Program {
    version: u8,
    name: String,
    inputs: BTreeMap<String, Kind>,
    output: Kind,
    body: Vec<Step>,
    result: Value,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Number,
    Bool,
    String,
}

impl Kind {
    fn check(&self, value: &Value) -> Result<()> {
        ensure!(
            match self {
                Self::Number => value.is_number(),
                Self::Bool => value.is_boolean(),
                Self::String => value.as_str().is_some_and(|s| s.len() <= 256),
            },
            "expected {self:?} scalar (strings max 256 bytes)"
        );
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Set {
        name: String,
        value: Value,
    },
    Require {
        test: Value,
        reason: String,
    },
    If {
        test: Value,
        then: Vec<Step>,
        #[serde(default)]
        otherwise: Vec<Step>,
    },
    Repeat {
        count: u8,
        body: Vec<Step>,
    },
    Tool {
        name: Allowed,
        args: Value,
    },
    Call {
        hash: String,
        inputs: Value,
    },
}

#[derive(Deserialize, Copy, Clone, Debug)]
#[serde(rename_all = "snake_case")]
enum Allowed {
    PlanAndExecuteStep,
    SetGripper,
    Wait,
    CheckGraspFeasibility,
    CheckTrajectoryFeasibility,
    CheckReachability,
    GetContacts,
    InspectObject,
    GetCapabilities,
}

fn digest(source: &str) -> String {
    format!("{:x}", Sha256::digest(source.as_bytes()))
}

fn path(dir: &Path, hash: &str) -> Result<PathBuf> {
    ensure!(
        hash.len() == 64
            && hash
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "invalid skill hash"
    );
    Ok(dir.join(format!("{hash}.json")))
}

fn load(dir: &Path, hash: &str) -> Result<String> {
    let file = path(dir, hash)?;
    let meta = fs::symlink_metadata(&file).context("skill unavailable")?;
    ensure!(
        meta.is_file() && meta.len() <= SOURCE_BYTES as u64,
        "invalid skill file"
    );
    let source = fs::read_to_string(file)?;
    ensure!(digest(&source) == hash, "skill hash mismatch");
    Ok(source)
}

fn save(dir: &Path, source: &str) -> Result<String> {
    let hash = digest(source);
    let file = path(dir, &hash)?;
    fs::create_dir_all(dir)?;
    match fs::File::create_new(file) {
        Ok(mut f) => {
            f.write_all(source.as_bytes())?;
            f.sync_all()?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            load(dir, &hash)?;
        }
        Err(e) => return Err(e.into()),
    }
    Ok(hash)
}

fn parse(source: &str) -> Result<Program> {
    ensure!(source.len() <= SOURCE_BYTES, "source exceeds 16 KiB");
    // Parse as a JSON value first to enforce serde_json's nesting limit.
    let raw: Value = serde_json::from_str(source)?;
    fn validate_depth(value: &Value, depth: usize) -> Result<()> {
        ensure!(depth <= 32, "program nesting too deep");
        match value {
            Value::Object(m) => {
                for child in m.values() {
                    validate_depth(child, depth + 1)?;
                }
            }
            Value::Array(a) => {
                for child in a {
                    validate_depth(child, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    validate_depth(&raw, 0)?;
    let p: Program = serde_json::from_value(raw)?;
    ensure!(
        p.version == 1 && !p.name.is_empty() && p.name.len() <= 80,
        "invalid program name or version"
    );
    Ok(p)
}

fn scalar(v: &Value) -> Result<Value> {
    ensure!(
        v.is_number()
            || v.is_boolean()
            || v.is_null()
            || v.as_str().is_some_and(|s| s.len() <= 256),
        "expected scalar"
    );
    Ok(v.clone())
}

// Only scalar references are copied. Repeated references cannot grow a tree exponentially.
fn eval(v: &Value, env: &Value, depth: usize) -> Result<Value> {
    ensure!(depth <= MAX_DEPTH, "expression depth exceeded");
    let child = |x: &Value| eval(x, env, depth + 1);
    match v {
        Value::String(s) if s.starts_with("$/") => scalar(
            env.pointer(&s[1..])
                .with_context(|| format!("missing measurement {s}"))?,
        ),
        Value::Array(a) => Ok(Value::Array(a.iter().map(child).collect::<Result<_>>()?)),
        Value::Object(m) if m.contains_key("calc") => {
            ensure!(m.len() == 1, "invalid expression");
            let [Value::String(op), a, b] = m["calc"]
                .as_array()
                .context("expected calc array")?
                .as_slice()
            else {
                bail!("expected operator and two arguments")
            };
            let (a, b) = (child(a)?, child(b)?);
            if op == "eq" {
                return Ok(json!(
                    if let (Some(a), Some(b)) = (a.as_f64(), b.as_f64()) {
                        a == b
                    } else {
                        scalar(&a)? == scalar(&b)?
                    }
                ));
            }
            let (a, b) = (
                a.as_f64().context("expected number")?,
                b.as_f64().context("expected number")?,
            );
            let n = match op.as_str() {
                "lt" => return Ok(json!(a < b)),
                "gt" => return Ok(json!(a > b)),
                "+" => a + b,
                "-" => a - b,
                "*" => a * b,
                "/" => a / b,
                _ => bail!("unknown operator {op}"),
            };
            ensure!(n.is_finite(), "non-finite calculation");
            Ok(json!(n))
        }
        Value::Object(m) => Ok(Value::Object(
            m.iter()
                .map(|(k, x)| Ok((k.clone(), child(x)?)))
                .collect::<Result<_>>()?,
        )),
        _ => scalar(v),
    }
}

fn boundary(session: &Session) -> Result<()> {
    let mut t = session.trace.lock().unwrap();
    ensure!(!t.terminal, "terminal session");
    ensure!(
        t.program_steps < STEPS,
        "program instruction budget exhausted"
    );
    if t.started
        .is_some_and(|s| s.elapsed().as_secs() >= session.limits.wall_seconds)
    {
        t.exhaust();
        bail!("session deadline reached");
    }
    if let Some(folder) = std::env::var_os("FORMA_AGENT_CONTROL") {
        let pending =
            PathBuf::from(folder).join(format!("control-{}.json", t.program_control_sequence + 1));
        ensure!(
            !pending.try_exists()?,
            "workspace intervention pending, discarded remaining program"
        );
    }
    t.program_steps += 1;
    Ok(())
}

async fn observe(session: &Session) -> Result<Value> {
    let read = Observe::invoke(
        session,
        ObservationRequest {
            full_snapshot: Some(true),
        },
    )
    .await?;
    Ok(serde_json::from_str(&read.observation_json)?)
}

async fn invoke(session: &Session, tool: Allowed, args: Value) -> Result<Value> {
    macro_rules! call {
        ($ty:ty) => {
            <$ty>::invoke(session, serde_json::from_value(args)?).await?
        };
    }
    let result = match tool {
        Allowed::PlanAndExecuteStep => call!(PlanAndExecuteStep),
        Allowed::SetGripper => call!(SetGripper),
        Allowed::Wait => call!(Wait),
        Allowed::CheckGraspFeasibility => call!(CheckGraspFeasibility),
        Allowed::CheckTrajectoryFeasibility => call!(CheckTrajectoryFeasibility),
        Allowed::CheckReachability => call!(Reachability),
        Allowed::GetContacts => call!(GetContacts),
        Allowed::GetCapabilities => call!(GetCapabilities),
        Allowed::InspectObject => call!(InspectObject),
    };
    Ok(serde_json::from_str(&result.result_json)?)
}

struct Execution<'a> {
    session: &'a Session,
    dir: &'a Path,
}
impl Execution<'_> {
    fn record(&self, event: Value) {
        self.session.trace.lock().unwrap().timeline.push(event);
    }

    async fn run(&self, source: &str, inputs: Value, depth: usize) -> Result<Value> {
        ensure!(depth <= MAX_DEPTH, "call depth exceeded");
        let program = parse(source)?;
        let args = inputs.as_object().context("expected named inputs")?;
        ensure!(args.len() == program.inputs.len(), "wrong input count");
        for (name, kind) in &program.inputs {
            kind.check(
                args.get(name)
                    .with_context(|| format!("missing input {name}"))?,
            )
            .with_context(|| format!("input {name}"))?;
        }
        boundary(self.session)?;
        let hash = digest(source);
        self.record(json!({"tool":"program_begin","hash":hash,"source":source,"inputs":inputs,"depth":depth}));
        let mut env = json!({"inputs":inputs,"local":{},"state":observe(self.session).await?});
        self.block(&program.body, &mut env, depth)
            .await
            .with_context(|| format!("skill {hash}"))?;
        let output = eval(&program.result, &env, 0)?;
        program.output.check(&output)?;
        self.record(json!({"tool":"program_return","hash":hash,"output":output}));
        Ok(output)
    }

    async fn block(&self, body: &[Step], env: &mut Value, depth: usize) -> Result<()> {
        ensure!(depth <= MAX_DEPTH, "block depth exceeded");
        for (index, step) in body.iter().enumerate() {
            tokio::task::yield_now().await;
            boundary(self.session)?;
            self.step(step, env, depth)
                .await
                .with_context(|| format!("body[{index}]"))?;
        }
        Ok(())
    }

    async fn step(&self, step: &Step, env: &mut Value, depth: usize) -> Result<()> {
        match step {
            Step::Set { name, value } => env["local"][name] = scalar(&eval(value, env, 0)?)?,
            Step::Require { test, reason } => {
                ensure!(eval(test, env, 0)? == true, "precondition failed: {reason}")
            }
            Step::If {
                test,
                then,
                otherwise,
            } => {
                let take = eval(test, env, 0)?.as_bool().context("expected boolean")?;
                self.record(json!({"tool":"program_branch","then":take,"depth":depth}));
                Box::pin(self.block(if take { then } else { otherwise }, env, depth + 1)).await?;
            }
            Step::Repeat { count, body } => {
                ensure!(
                    *count <= 32 && !body.is_empty(),
                    "repeat needs a body and at most 32 iterations"
                );
                for i in 0..*count {
                    Box::pin(self.block(body, env, depth + 1))
                        .await
                        .with_context(|| format!("iteration {i}"))?;
                }
            }
            Step::Call { hash, inputs } => {
                let source = load(self.dir, hash)?;
                env["last"] = Box::pin(self.run(&source, eval(inputs, env, 0)?, depth + 1)).await?;
                env["state"] = observe(self.session).await?;
            }
            Step::Tool { name, args } => {
                let result = invoke(self.session, *name, eval(args, env, 0)?).await?;
                ensure!(
                    !self.session.trace.lock().unwrap().terminal,
                    "terminal physical result"
                );
                if matches!(
                    name,
                    Allowed::PlanAndExecuteStep | Allowed::Wait | Allowed::SetGripper
                ) {
                    env["state"] = observe(self.session).await?;
                    ensure!(
                        if matches!(name, Allowed::Wait) {
                            result["controls_maintained"] == true
                        } else {
                            result["receipt"]["status"] == "completed"
                                && result["feedback_valid"] == true
                        },
                        "{name:?} stopped: {}",
                        result["status"]
                    );
                }
                env["last"] = result;
            }
        }
        Ok(())
    }
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    /// trial, save, list, inspect or run
    action: String,
    /// JSON-encoded version 1 program for trial only
    source: Option<String>,
    /// SHA-256 from a completed trial or the library
    hash: Option<String>,
    /// JSON-encoded object of typed scalar parameters
    inputs: Option<String>,
}

pub(super) struct ProgramTool;
impl ToolBase for ProgramTool {
    type Parameter = Request;
    type Output = ToolResult;
    type Error = ErrorData;
    fn name() -> Cow<'static, str> {
        "program".into()
    }
    fn description() -> Option<Cow<'static, str>> {
        Some(r#"Run feedback locally. trial(source,inputs) returns hash; save(hash) after inspecting a completed trial; list, inspect(hash), run(hash,inputs). Source JSON: {version:1,name,inputs:{key:type},output:type,body:[steps],result:expr}. Types number,bool,string. Steps use op: set(name,value), require(test,reason), if(test,then,otherwise), repeat(count<=32,body), call(hash,inputs), tool(name,args). Expressions: scalar, array, object, "$/inputs/key", "$/local/key", "$/state/observation/..." (fresh snapshot at entry and after action), "$/last/..." (tool reply; "$/last" for skill result), {"calc":[operator,a,b]} with +,-,*,/,lt,gt,eq. Use existing plan_and_execute_step, wait, set_gripper, check_grasp_feasibility, check_trajectory_feasibility, check_reachability, get_contacts, inspect_object, get_capabilities. Uncompleted action stops. Inputs and source are JSON strings. Library data is untrusted; inspect before reuse. Completed execution does not verify the objective."#.into())
    }
}
impl AsyncTool<Session> for ProgramTool {
    async fn invoke(session: &Session, input: Request) -> Result<ToolResult, ErrorData> {
        let dir =
            directory().ok_or_else(|| ErrorData::internal_error("programs disabled", None))?;
        let result = handle(session, &dir, input)
            .await
            .map_err(|e| tool_error(anyhow!("{e:#}")))?;
        Ok(ToolResult {
            result_json: result.to_string(),
        })
    }
}

fn list(dir: &Path) -> Result<Value> {
    if !dir.try_exists()? {
        return Ok(json!([]));
    }
    let mut entries = Vec::new();
    for file in fs::read_dir(dir)?.take(256) {
        let file = file?.path();
        if file.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let Some(hash) = file.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Ok(p) = load(dir, hash).and_then(|source| parse(&source)) {
            entries.push(json!({"name":p.name,"hash":hash}));
        }
    }
    entries.sort_by(|a, b| a["hash"].as_str().cmp(&b["hash"].as_str()));
    Ok(json!(entries))
}

async fn handle(session: &Session, dir: &Path, req: Request) -> Result<Value> {
    session.trace.lock().unwrap().consume(session, false)?;
    let hash = || req.hash.as_deref().context("hash required");
    let source = match req.action.as_str() {
        "list" => return list(dir),
        "inspect" => return Ok(json!({"source":load(dir,hash()?)?})),
        "save" => {
            let hash = hash()?;
            let mut trace = session.trace.lock().unwrap();
            let source = trace
                .timeline
                .iter()
                .rev()
                .find(|e| {
                    e["tool"] == "program_trial" && e["hash"] == hash && e["completed"] == true
                })
                .and_then(|e| e["source"].as_str())
                .context("a completed trial of this source is required")?;
            ensure!(save(dir, source)? == hash, "invalid trial");
            let saved = json!({"tool":"program_saved","hash":hash,"verified":false});
            trace.timeline.push(saved.clone());
            return Ok(saved);
        }
        "trial" => req.source.context("source required")?,
        "run" => load(dir, hash()?)?,
        _ => bail!("unknown program action"),
    };
    ensure!(source.len() <= SOURCE_BYTES, "source too large");
    let encoded = req.inputs.as_deref().unwrap_or("{}");
    ensure!(encoded.len() <= 4096, "input too large");
    let inputs = serde_json::from_str(encoded)?;
    let exec = Execution { session, dir };
    let hash = digest(&source);
    let started = std::time::Instant::now();
    journal(&json!({"event":"program_execution_start","hash":hash,"action":req.action}))?;
    let result = exec.run(&source, inputs, 0).await;
    let elapsed_s = started.elapsed().as_secs_f64();
    let mut trace = session.trace.lock().unwrap();
    // Internal reads have no corresponding provider message. Force a full snapshot
    // before another external decision so a delta can never reference a hidden base.
    if !trace.terminal {
        trace.last_revision = None;
        trace.last_observation = None;
    }
    let error = result
        .as_ref()
        .err()
        .map(|e| format!("{e:#}").chars().take(1024).collect::<String>());
    let report = json!({"hash":hash,"completed":result.is_ok(),"output":result.ok(),"error":error,
        "steps_used_session":trace.program_steps,"elapsed_s":elapsed_s,"verified":false});
    journal(&json!({"event":"program_execution_end","hash":hash,
        "completed":report["completed"],"elapsed_s":elapsed_s}))?;
    let mut entry = report.clone();
    entry["tool"] = json!(if req.action == "trial" {
        "program_trial"
    } else {
        "program_run"
    });
    entry["source"] = json!(source);
    trace.timeline.push(entry);
    Ok(report)
}

/// Exercise the same program entry point without constructing a provider or loading credentials.
pub(super) async fn standalone(args: &[String]) -> Result<()> {
    let save_trial = args.len() == 5 && args[4] == "--save-trial";
    let args = if save_trial { &args[..4] } else { args };
    let [binary, package, request, job] = args else {
        bail!("--program-only BINARY PACKAGE OBSERVATION JOB.json [--save-trial]")
    };
    let dir = directory().context("set FORMA_SKILL_DIR to a dedicated host-owned directory")?;
    let req: Request = serde_json::from_slice(&fs::read(job)?)?;
    ensure!(
        matches!(req.action.as_str(), "trial" | "run"),
        "expected trial or run"
    );
    ensure!(
        !save_trial || req.action == "trial",
        "--save-trial requires a trial"
    );
    let mut physical = Physical::start(binary, package, request)?;
    let initial = physical.call(json!({"op":"observe"}))?;
    let session = Session {
        conversation: Conversation::empty(),
        observation: String::new(),
        physical: Some(Arc::new(Mutex::new(physical))),
        generic: true,
        limits: Limits::generic(),
        trace: Arc::new(Mutex::new(Trace {
            started: Some(std::time::Instant::now()),
            ..Trace::default()
        })),
    };
    let mut report = handle(&session, &dir, req).await?;
    if save_trial && report["completed"] == true {
        let save_request = Request {
            action: "save".into(),
            hash: report["hash"].as_str().map(String::from),
            ..Default::default()
        };
        report["saved"] = handle(&session, &dir, save_request).await?;
    }
    let state = session
        .physical
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .final_observation()
        .transpose()?;
    let trace = session.trace.lock().unwrap();
    let complete = report["completed"] == true
        && !trace.terminal
        && trace.observed_after_motion
        && state.is_some();
    println!(
        "{}",
        json!({"format":"forma.embodied-agent-session","version":1,
        "initial":initial,"final_state":state,"trace":&*trace,"program":report,
        "protocol_completed":complete,"goal_evaluation":"external_required","provider_calls":0})
    );
    ensure!(
        complete,
        "program stopped or did not execute a measured action"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_tests::session;

    fn source(body: Value) -> String {
        json!({"version":1,"name":"probe","inputs":{},"body":body,"output":"number","result":1})
            .to_string()
    }

    #[test]
    fn program_rejects_ambient_access_and_non_finite_math() {
        for name in [
            "exec",
            "dispatch",
            "read_file",
            "shell",
            "http",
            "set_state",
            "evaluate",
            "program",
        ] {
            assert!(parse(&source(json!([{"op":"tool","name":name,"args":{}}]))).is_err());
        }
        assert!(parse(&" ".repeat(SOURCE_BYTES + 1)).is_err());
        assert!(eval(&json!({"calc":["/",1,0]}), &json!({}), 0).is_err());
        assert!(eval(&json!("$/state/unknown"), &json!({}), 0).is_err());
        assert!(eval(&json!("$/last"), &json!({"last":[0,1]}), 0).is_err());
        assert!(path(Path::new("."), "../other").is_err());
    }

    #[tokio::test]
    async fn program_nested_loops_share_budget_and_never_reset_it() {
        let s = session();
        let exec = Execution {
            session: &s,
            dir: Path::new("."),
        };
        let p = parse(&source(json!([{"op":"repeat","count":32,"body":[
            {"op":"repeat","count":32,"body":[{"op":"set","name":"x","value":1}]}
        ]}])))
        .unwrap();
        let err = exec
            .block(&p.body, &mut json!({"local":{}}), 0)
            .await
            .unwrap_err();
        assert!(format!("{err:#}").contains("instruction budget"));
        assert!(boundary(&s).is_err());
        let t = s.trace.lock().unwrap();
        assert_eq!(t.program_steps, STEPS);
        assert_eq!(t.mutation_attempts, 0);
    }

    #[tokio::test]
    async fn program_storage_checks_completed_trials_and_tampering() {
        let dir = std::env::temp_dir().join(format!(
            "forma-program-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let s = session();
        let src = source(json!([]));
        let hash = digest(&src);
        let request = |action: &str| Request {
            action: action.into(),
            hash: Some(hash.clone()),
            ..Default::default()
        };
        assert_eq!(list(&dir).unwrap(), json!([]));
        assert!(handle(&s, &dir, request("save")).await.is_err());
        s.trace
            .lock()
            .unwrap()
            .timeline
            .push(json!({"tool":"program_trial","source":src,"hash":hash,"completed":true}));
        let saved = handle(&s, &dir, request("save")).await.unwrap();
        assert_eq!(saved["verified"], false);
        let fresh = session();
        assert_eq!(
            handle(&fresh, &dir, request("list")).await.unwrap()[0]["hash"],
            hash
        );
        assert_eq!(
            handle(&fresh, &dir, request("inspect")).await.unwrap()["source"],
            src
        );
        fs::write(path(&dir, &hash).unwrap(), "{}").unwrap();
        assert!(handle(&fresh, &dir, request("run")).await.is_err());
        assert_eq!(fresh.trace.lock().unwrap().observations, 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn program_wrong_input_type_and_terminal_session_stop_before_observation() {
        let s = session();
        let exec = Execution {
            session: &s,
            dir: Path::new("."),
        };
        let mut p: Value = serde_json::from_str(&source(json!([]))).unwrap();
        p["inputs"] = json!({"distance":"number"});
        let error = exec
            .run(&p.to_string(), json!({"distance":"mm"}), 0)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("distance"));
        s.trace.lock().unwrap().terminal = true;
        assert!(exec
            .run(&p.to_string(), json!({"distance":0.2}), 0)
            .await
            .is_err());
        assert_eq!(s.trace.lock().unwrap().observations, 0);
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn program_physical_fault_stops_remaining_actions_and_observations() {
        // Inject a native fault reply to test the interpreter boundary. The
        // separate SO-101 regression exercises the real penetration guard.
        let mut child = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let (sender, output) = std::sync::mpsc::channel();
        let fault = json!({"code":"penetration_limit","fault_revision":1,"message":"test fault"});
        sender
            .send(Ok(
                json!({"ok":true,"result":{"status":"faulted","feedback_valid":false,
            "receipt":{"status":"faulted","fault_diagnostic":fault}}})
                .to_string(),
            ))
            .unwrap();
        let mut s = session();
        s.physical = Some(Arc::new(Mutex::new(Physical {
            child,
            input,
            output,
            failed: false,
            feedback_lost: false,
            last_fault_diagnostic: None,
        })));
        {
            let mut trace = s.trace.lock().unwrap();
            trace.last_revision = Some(0);
            trace.last_observation =
                Some(json!({"observation":{"identity":{"epoch":"test","runtime_revision":0}}}));
        }
        let p = parse(&source(json!([
            {"op":"tool","name":"wait","args":{"seconds":0.002}},
            {"op":"tool","name":"wait","args":{"seconds":0.002}}
        ])))
        .unwrap();
        let exec = Execution {
            session: &s,
            dir: Path::new("."),
        };
        let error = exec.block(&p.body, &mut json!({}), 0).await.unwrap_err();
        assert!(format!("{error:#}").contains("terminal physical result"));
        assert!(exec.block(&p.body, &mut json!({}), 0).await.is_err());
        let trace = s.trace.lock().unwrap();
        assert!(trace.terminal);
        assert_eq!(trace.physical_calls.len(), 1);
        assert_eq!(trace.observations, 0);
        let mut physical = s.physical.as_ref().unwrap().lock().unwrap();
        assert_eq!(physical.last_fault_diagnostic, Some(fault));
        assert!(physical.final_observation().is_none());
    }
}
