//! Local-only guided CLI. Never send inference to a host named by an imported file.
mod cad;
mod frame;
pub(crate) mod studio;
use forma_core::guided::{Outcome, Run};
use fs2::FileExt;
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
use tempfile::NamedTempFile;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn save(path: &Path, run: &Run) -> Result<()> {
    atomic_write(path, &serde_json::to_vec_pretty(&run.turn())?)
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

// curl provides HTTP framing and deadlines without a shell, config file, proxy or redirects.
fn infer(port: u16, model: &str, timeout: u64, action: &Value) -> Result<Outcome> {
    let prompt = forma_core::guided::studio::Prompt::new(action, model);
    let request = &prompt.request;
    let mut child = Command::new("curl")
        .args([
            "-q",
            "--silent",
            "--show-error",
            "--noproxy",
            "*",
            "--max-time",
            &timeout.to_string(),
            "--max-filesize",
            "1048576",
            "--header",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
            "--write-out",
            "\n%{http_code}",
        ])
        .arg(format!("http://127.0.0.1:{port}/v1/chat/completions"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let write = child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes());
    let reply = child.wait_with_output()?;
    if matches!(reply.status.code(), Some(7 | 18 | 28 | 52 | 55 | 56)) {
        return Ok(Outcome::Unavailable);
    }
    write?;
    if !reply.status.success() {
        return Err(format!("Local transport failed: {}", reply.status).into());
    }
    let text = std::str::from_utf8(&reply.stdout)?;
    let (body, status) = text.rsplit_once('\n').ok_or("Missing HTTP status")?;
    match status.parse::<u16>()? {
        408 | 429 | 500..=599 => return Ok(Outcome::Unavailable),
        200 => (),
        code => {
            return Err(format!(
                "Local model returned HTTP {code}. Check the model and JSON schema support."
            )
            .into())
        }
    }
    let response: Value = serde_json::from_str(body)?;
    let content = response["choices"][0]["message"]["content"]
        .as_str()
        .ok_or("Missing chat message")?;
    Ok(prompt.decode(content))
}

pub(crate) fn drive(
    run: &mut Run,
    args: &[String],
    persist: impl FnMut(&Run) -> Result<()>,
) -> Result<()> {
    drive_with(run, args, persist, |_| {})
}

fn drive_with(
    run: &mut Run,
    args: &[String],
    mut persist: impl FnMut(&Run) -> Result<()>,
    prepare: impl Fn(&mut Value),
) -> Result<()> {
    if !(2..=4).contains(&args.len()) {
        return Err("run needs PORT MODEL [TIMEOUT_SECONDS [CALLS]]".into());
    }
    let port = args[0].parse::<u16>()?;
    let model = &args[1];
    let timeout = args
        .get(2)
        .map(|s| s.parse::<u64>())
        .transpose()?
        .unwrap_or(60);
    let calls = args
        .get(3)
        .map(|s| s.parse::<usize>())
        .transpose()?
        .unwrap_or(usize::MAX);
    if timeout == 0 || port == 0 || calls == 0 {
        return Err("Port, timeout and calls must be positive".into());
    }
    if let Some(id) = run.inflight().map(str::to_owned) {
        run.finish(&id, Outcome::Interrupted)?;
        persist(run)?;
    }
    for _ in 0..calls {
        if run.completed() {
            break;
        }
        let turn = run.turn();
        if turn["status"] == "exhausted" {
            break;
        }
        let mut action = turn["next_action"].clone();
        prepare(&mut action);
        let failures = action["findings"].as_array().unwrap().len();
        if failures > 0 {
            std::thread::sleep(Duration::from_millis(250 << (failures - 1).min(4)));
        }
        action["findings"] = json!(run.model_feedback());
        let id = run.begin(model)?;
        persist(run)?;
        eprintln!(
            "{}",
            json!({"dispatch":action["kind"],"task":action["task_id"],"submission":id,"model":model})
        );
        let reply = infer(port, model, timeout, &action);
        match reply {
            Ok(outcome) => run.finish(&id, outcome)?,
            Err(error) => {
                run.finish(&id, Outcome::Unavailable)?;
                persist(run)?;
                return Err(error);
            }
        }
        persist(run)?;
    }
    if run.turn()["status"] == "exhausted" {
        return Err("Current action exhausted its attempt budget. Progress retained.".into());
    }
    Ok(())
}

/// Execute one standalone guided command outside the HTTP server.
pub fn cli(args: &[String]) -> Result<()> {
    if let [op, rest @ ..] = args {
        if op == "resize" {
            return frame::physics::resize(rest);
        }
        if op == "physics" {
            return frame::physics::export(rest);
        }
    }
    if let [op, source, rest @ ..] = args {
        if op == "assemble" {
            return frame::export(source, rest);
        }
        if op == "cad" {
            return cad::export(Path::new(source), rest);
        }
    }
    if let [op] = args {
        let registry = forma_core::guided::registry::Registry::native();
        let result = match op.as_str() {
            "catalog" => registry.catalog().clone(),
            "plan" => {
                let input: Value = serde_json::from_reader(std::io::stdin().lock())?;
                if let Some(decision) = input.get("decision") {
                    registry.apply(&input["project"], decision)?
                } else {
                    registry.prepare(&input["project"])?
                }
            }
            _ => {
                return Err(
                    "Expected guided catalog or guided plan with project JSON on stdin".into(),
                )
            }
        };
        println!("{}", serde_json::to_string_pretty(&result)?);
        return Ok(());
    }
    let [op, file, rest @ ..] = args else {
        return Err("guided start|run|show|cad FILE ...".into());
    };
    let path = Path::new(file);
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(format!("{file}.lock"))?;
    lock.try_lock_exclusive()
        .map_err(|_| "Guided run already in use")?;
    const USAGE: &str = "guided start FILE BRIEF [ATTEMPTS] | plan-only FILE BRIEF [ATTEMPTS] | refine NEW_FILE V3_FILE | run FILE PORT MODEL [TIMEOUT_SECONDS [CALLS]] | show FILE | cad FILE OUTPUT_DIR [COMPONENTS] | assemble constraints|window-stack FILE OUTPUT_DIR PORT MODEL [CALLS]";
    let run = match op.as_str() {
        "refine" if rest.len() == 1 => {
            if path.try_exists()? {
                return Err("Destination exists. Use run to resume.".into());
            }
            let run = Run::refine_concept(&serde_json::from_slice(&fs::read(&rest[0])?)?)?;
            save(path, &run)?;
            run
        }
        "start" | "start-v1" | "plan-only" if (1..=2).contains(&rest.len()) => {
            if path.try_exists()? {
                return Err("Checkpoint already exists. Use run to resume.".into());
            }
            let limit = rest.get(1).map(|s| s.parse()).transpose()?.unwrap_or(4);
            let start = if op == "start-v1" {
                Run::legacy
            } else if op == "plan-only" {
                Run::plan_only
            } else {
                Run::new
            };
            let run = start(&uuid::Uuid::new_v4().to_string(), &rest[0], limit)?;
            save(path, &run)?;
            run
        }
        "run" | "show" => {
            let mut run = Run::restore(&serde_json::from_slice(&fs::read(path)?)?)?;
            if op == "run" {
                drive(&mut run, rest, |r| save(path, r))?;
            }
            run
        }
        _ => return Err(USAGE.into()),
    };
    println!("{}", serde_json::to_string_pretty(&run.turn())?);
    Ok(())
}
