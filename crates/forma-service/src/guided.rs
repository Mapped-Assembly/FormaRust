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

// Present optional domains as explicit switches. Small models otherwise tend
// to enumerate every optional key, even when explaining an exclusion.
fn local_selection(action: &mut Value) -> Vec<String> {
    let mapping = action["inputs"]["domains_by_scope"].clone();
    let schema = &mut action["response_schema"];
    let scope = &mut schema["properties"]["scope"];
    let fields = scope["properties"].as_object_mut().unwrap();
    let names = fields.remove("domains").unwrap()["items"]["enum"].clone();
    let mut required = fields.keys().cloned().collect::<Vec<_>>();
    let extras = names
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d.as_str())
        .filter(|d| mapping[*d] == json!([]))
        .map(String::from)
        .collect::<Vec<_>>();
    for name in &extras {
        fields.insert(name.clone(), json!({"type":"boolean"}));
        required.push(name.clone());
    }
    scope["required"] = json!(required);
    schema["properties"]["reasons"] = json!({"type":"array","items":{"type":"object",
        "properties":{"domain":{"type":"string","enum":names},"reason":{"type":"string"}},
        "required":["domain","reason"],"additionalProperties":false}});
    action["instructions"]=json!("Select only requested engineering work. Set each flag false unless explicitly required. Geometry and assembly use physical_structure. Negated capabilities must be false. Wiring is true only for requested electrical connections. Include only one reason per selected domain. Never list excluded domains.");
    extras
}

fn normalize_selection(mut answer: Value, extras: &[String]) -> Option<Value> {
    let scope = answer.get_mut("scope")?.as_object_mut()?;
    if scope.contains_key("domains") {
        return None;
    }
    let mut domains = Vec::new();
    for name in extras {
        if scope.remove(name)?.as_bool()? {
            domains.push(name);
        }
    }
    scope.insert("domains".into(), json!(domains));
    let mut reasons = serde_json::Map::new();
    for item in answer["reasons"].as_array()? {
        let key = item["domain"].as_str()?.to_owned();
        if item.as_object()?.len() != 2 || reasons.insert(key, item["reason"].clone()).is_some() {
            return None;
        }
    }
    answer["reasons"] = Value::Object(reasons);
    Some(answer)
}

// curl provides HTTP framing and deadlines without a shell, config file, proxy or redirects.
fn infer(port: u16, model: &str, timeout: u64, action: &Value) -> Result<Outcome> {
    let mut action = action.clone();
    let extra = (action["task_id"] == "select_domains").then(|| local_selection(&mut action));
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
    let Ok(value) = serde_json::from_str(content) else {
        return Ok(Outcome::Malformed);
    };
    Ok(match extra {
        Some(domains) => normalize_selection(value, &domains)
            .map(Outcome::Answer)
            .unwrap_or(Outcome::Malformed),
        None => Outcome::Answer(value),
    })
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
            json!({"dispatch":action["kind"],"task":action["task_id"],"submission":id,"model":model})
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
        "start" | "start-v1" if (1..=2).contains(&rest.len()) => {
            if path.try_exists()? {
                return Err("Checkpoint already exists. Use run to resume.".into());
            }
            let limit = rest.get(1).map(|s| s.parse()).transpose()?.unwrap_or(4);
            let start = if op == "start-v1" {
                Run::legacy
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
                drive(path, &mut run, rest)?;
            }
            run
        }
        _ => return Err(USAGE.into()),
    };
    println!("{}", serde_json::to_string_pretty(&run.turn())?);
    Ok(())
}
