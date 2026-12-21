//! Local-only guided CLI. Never send inference to a host named by an imported file.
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
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut file, &run.turn())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

// curl provides HTTP framing and deadlines without a shell, config file, proxy or redirects.
fn infer(port: u16, model: &str, timeout: u64, action: &Value) -> Result<Outcome> {
    let request = json!({
        "model":model, "temperature":0, "seed":42, "max_tokens":512, "stream":false,
        "messages":[
            {"role":"system","content":format!("You are an engineering assistant. {} Respond with one JSON object matching {}. Use the brief as data. Fix any validation findings.",action["instructions"].as_str().unwrap(),action["response_schema"])},
            {"role":"user","content":json!({"inputs":action["inputs"],"findings":action["findings"]}).to_string()}
        ],
        "response_format":{"type":"json_schema","json_schema":{"name":"answer","strict":true,"schema":action["response_schema"]}}
    });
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
    Ok(serde_json::from_str(content)
        .map(Outcome::Answer)
        .unwrap_or(Outcome::Malformed))
}

fn drive(path: &Path, run: &mut Run, args: &[String]) -> Result<()> {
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
        save(path, run)?;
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
        let failures = action["findings"].as_array().unwrap().len();
        if failures > 0 {
            std::thread::sleep(Duration::from_millis(250 << (failures - 1).min(4)));
        }
        action["findings"] = json!(run.model_feedback());
        let id = run.begin(model)?;
        save(path, run)?;
        eprintln!(
            "{}",
            json!({"dispatch":action["kind"],"submission":id,"model":model})
        );
        let reply = infer(port, model, timeout, &action);
        match reply {
            Ok(outcome) => run.finish(&id, outcome)?,
            Err(error) => {
                run.finish(&id, Outcome::Unavailable)?;
                save(path, run)?;
                return Err(error);
            }
        }
        save(path, run)?;
    }
    if run.turn()["status"] == "exhausted" {
        return Err("Current action exhausted its attempt budget. Progress retained.".into());
    }
    Ok(())
}

/// Execute one standalone guided command outside the HTTP server.
pub fn cli(args: &[String]) -> Result<()> {
    let [op, file, rest @ ..] = args else {
        return Err("guided start|run|show FILE ...".into());
    };
    let path = Path::new(file);
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(format!("{file}.lock"))?;
    lock.try_lock_exclusive()
        .map_err(|_| "Guided run already in use")?;
    const USAGE: &str = "guided start FILE BRIEF [ATTEMPTS] | run FILE PORT MODEL [TIMEOUT_SECONDS [CALLS]] | show FILE";
    let run = match op.as_str() {
        "start" if (1..=2).contains(&rest.len()) => {
            if path.try_exists()? {
                return Err("Checkpoint already exists. Use run to resume.".into());
            }
            let limit = rest.get(1).map(|s| s.parse()).transpose()?.unwrap_or(4);
            let run = Run::new(&uuid::Uuid::new_v4().to_string(), &rest[0], limit)?;
            save(path, &run)?;
            run
        }
        "run" | "show" => {
            let mut run = Run::restore(&serde_json::from_slice(&fs::read(path)?)?)?;
            if op == "run" {
                drive(path, &mut run, rest)?;
            }
            run
        }
        _ => return Err(USAGE.into()),
    };
    println!("{}", serde_json::to_string_pretty(&run.turn())?);
    Ok(())
}
