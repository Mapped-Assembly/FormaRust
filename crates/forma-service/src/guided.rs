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

// Present optional domains as explicit switches. Small models otherwise tend
// to enumerate every optional key, even when explaining an exclusion.
fn local_selection(action: &mut Value) -> Vec<String> {
    let mapping = action["inputs"]["domains_by_scope"].clone();
    let prose = action["inputs"]["brief"]
        .as_str()
        .is_some_and(|brief| !brief.lines().any(|s| s.trim().starts_with("Component ")));
    let schema = &mut action["response_schema"];
    let scope = &mut schema["properties"]["scope"];
    let fields = scope["properties"].as_object_mut().unwrap();
    let advertised = fields.remove("domains").unwrap();
    // Align optional switches with the order of the advertised input map.
    // Older declared assemblies retain their original model request.
    let names = if prose {
        json!(mapping.as_object().unwrap().keys().collect::<Vec<_>>())
    } else {
        advertised["items"]["enum"].clone()
    };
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
    if prose {
        action["instructions"]=json!(format!("{} Select domains once for the entire project. Do not list components. All parts of one mechanical assembly share a single mechanical reason.",action["instructions"].as_str().unwrap()));
    }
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
    // A local model may give one reason per flag or part. Preserve each
    // explanation under its domain. Registry::apply still checks exact coverage.
    let mut reasons = std::collections::BTreeMap::<&str, Vec<&str>>::new();
    for item in answer["reasons"].as_array()? {
        let domain = item["domain"].as_str()?;
        let reason = item["reason"].as_str()?.trim();
        if item.as_object()?.len() != 2 || reason.is_empty() {
            return None;
        }
        reasons.entry(domain).or_default().push(reason);
    }
    let combined = reasons
        .into_iter()
        .map(|(key, lines)| (key.to_owned(), json!(lines.join(" "))))
        .collect();
    answer["reasons"] = Value::Object(combined);
    Some(answer)
}

// A retry can request capabilities and their reasons together. This prevents
// a small model from independently predicting conflicting flags and domains.
fn repair_schema(action: &mut Value) -> std::collections::BTreeMap<String, String> {
    let mut capabilities = std::collections::BTreeMap::new();
    for (domain, flags) in action["inputs"]["domains_by_scope"].as_object().unwrap() {
        if flags == &json!([]) {
            capabilities.insert(domain.clone(), domain.clone());
        }
        for flag in flags.as_array().unwrap() {
            capabilities.insert(flag.as_str().unwrap().to_string(), domain.clone());
        }
    }
    action["instructions"]=json!("List only explicitly requested capabilities. Omitted capabilities are false. A passive physical object needs only physical_structure. Include a short reason for each choice. Correct your previous scope using the brief.");
    action["response_schema"] = json!({"type":"object","required":["requested"],"additionalProperties":false,"properties":{
        "requested":{"type":"array","maxItems":capabilities.len(),"items":{"type":"object","additionalProperties":false,
            "required":["capability","reason"],"properties":{"capability":{"type":"string","enum":capabilities.keys().collect::<Vec<_>>()},"reason":{"type":"string"}}}}}});
    capabilities
}

fn repair_answer(
    value: Value,
    flags: &std::collections::BTreeMap<String, String>,
) -> Option<Value> {
    if value.as_object()?.len() != 1 {
        return None;
    }
    let mut scope: Value = Value::Object(
        flags
            .keys()
            .map(|key| (key.clone(), json!(false)))
            .collect(),
    );
    let mut reasons = vec![];
    for choice in value["requested"].as_array()? {
        let capability = choice["capability"].as_str()?;
        let domain = flags.get(capability)?;
        if choice.as_object()?.len() != 2 || scope[capability] == true {
            return None;
        }
        scope[capability] = json!(true);
        reasons.push(json!({"domain":domain,"reason":choice["reason"]}));
    }
    Some(json!({"scope":scope,"reasons":reasons}))
}

// Local models can emit multi-word component names. Normalize references
// identically. The core still rejects collisions and unresolved supports.
fn normalize_names(graph: &mut Value) {
    for (list, keys) in [
        ("components", &["id"][..]),
        ("mounts", &["parent_id", "supported_id"][..]),
    ] {
        if let Some(items) = graph.get_mut(list).and_then(Value::as_array_mut) {
            for item in items {
                for key in keys {
                    if let Some(id) = item[*key].as_str() {
                        item[*key] = json!(id.split_whitespace().collect::<Vec<_>>().join("_"));
                    }
                }
            }
        }
    }
}

// curl provides HTTP framing and deadlines without a shell, config file, proxy or redirects.
fn infer(port: u16, model: &str, timeout: u64, action: &Value) -> Result<Outcome> {
    let mut action = action.clone();
    if action["kind"] == "decompose"
        && action["inputs"]["brief"].as_str().is_some_and(|s| {
            let lower = s.to_lowercase();
            ["through-cut", "through window", "through-window"]
                .iter()
                .any(|term| lower.contains(term))
        })
    {
        let instructions = action["instructions"]
            .as_str()
            .unwrap()
            .replace(", including any necessary inferred parts", "");
        action["instructions"]=json!(format!(
            "List physical pieces only. Through-cuts and openings are features removed from those pieces. Use one part per dimensioned plate. {instructions}"
        ));
    }
    // A common small-model failure is claiming the introductory sentence
    // instead of the measured part. Restrict one repair to dimensioned lines.
    if action["kind"] == "decompose" && action["findings"].as_array().is_some_and(|v| v.len() == 1)
    {
        let node =
            &mut action["response_schema"]["properties"]["components"]["items"]["properties"];
        if let Some(lines) = node
            .get_mut("source")
            .and_then(|v| v["enum"].as_array_mut())
        {
            let measured: Vec<_> = lines
                .iter()
                .filter(|s| {
                    s.as_str()
                        .is_some_and(|s| s.to_lowercase().matches("mm").count() >= 3)
                })
                .cloned()
                .collect();
            if measured.len() >= 2 && measured.len() < lines.len() {
                *lines = measured;
                action["instructions"]=json!("List one component per measured sentence in order. Copy that exact sentence and the material stated there. Use the mounting directions in the brief. Only list physical parts, never openings.");
            }
        }
    }
    let extra = (action["task_id"] == "select_domains").then(|| local_selection(&mut action));
    let repair = (extra.is_some() && action["findings"].as_array().is_some_and(|f| !f.is_empty()))
        .then(|| repair_schema(&mut action));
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
    let Ok(mut value) = serde_json::from_str(content) else {
        return Ok(Outcome::Malformed);
    };
    if action["kind"] == "decompose" {
        normalize_names(&mut value);
    }
    let value = if let Some(flags) = repair {
        let Some(answer) = repair_answer(value, &flags) else {
            return Ok(Outcome::Malformed);
        };
        answer
    } else {
        value
    };
    Ok(match extra {
        Some(domains) => normalize_selection(value, &domains)
            .map(Outcome::Answer)
            .unwrap_or(Outcome::Malformed),
        None => Outcome::Answer(value),
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_names_and_edges_share_the_same_normalization() {
        let mut graph = json!({"components":[{"id":" left  post "},{"id":"top plate"}],
            "mounts":[{"parent_id":"left post","supported_id":"top plate"}]});
        normalize_names(&mut graph);
        assert_eq!(graph["components"][0]["id"], "left_post");
        assert_eq!(graph["components"][1]["id"], "top_plate");
        assert_eq!(
            graph["mounts"][0],
            json!({"parent_id":"left_post","supported_id":"top_plate"})
        );
    }

    #[test]
    fn selection_repair_preserves_domain_coverage_and_rejects_duplicate_flags() {
        let run = Run::new("scope", "Design a passive structure", 2).unwrap();
        let mut action = run.turn()["next_action"].clone();
        let extras = local_selection(&mut action);
        let flags = repair_schema(&mut action);
        let choice = json!({"capability":"physical_structure","reason":"mount"});
        let reply = json!({"requested":[choice,{"capability":"mechanical_motion","reason":"hinge"},
            {"capability":"thermal","reason":"heat"}]});
        let decision = normalize_selection(repair_answer(reply, &flags).unwrap(), &extras).unwrap();
        assert_eq!(decision["scope"]["physical_structure"], true);
        assert_eq!(decision["scope"]["wiring"], false);
        assert_eq!(decision["scope"]["domains"], json!(["thermal"]));
        assert_eq!(
            decision["reasons"],
            json!({"mechanical":"mount hinge","thermal":"heat"})
        );
        assert!(repair_answer(json!({"requested":[choice,choice]}), &flags).is_none());
        assert!(repair_answer(
            json!({"requested":[{"capability":"fake","reason":"test"}]}),
            &flags
        )
        .is_none());
    }
}
