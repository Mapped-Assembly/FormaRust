//! Standalone HTML targets for pinned live machine tasks and committed recordings.
mod replay;
use crate::{
    execution::{Execution, Feedback},
    Error,
};
pub use replay::{export_replay_html, MAX_RECORDING};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Produce a deterministic live manifest from a verified package and runtime.
/// Host I/O must hash the actual files and check engine compatibility first.
pub fn live_manifest(
    files: &BTreeMap<String, Vec<u8>>,
    runtime: &Value,
    observation_names: &[String],
) -> Result<Value, Error> {
    let invalid =
        |path: &str| Error::new("HTML_INPUT", path, "Missing or invalid live target input");
    let read = |path: &str| files.get(path).ok_or_else(|| invalid(path));
    let parse =
        |path: &str| serde_json::from_slice::<Value>(read(path)?).map_err(|_| invalid(path));
    let cfg = parse("configuration.json")?;
    let pkg = parse("machine-package.json")?;
    let task = parse("task.json")?;
    for key in [
        "forma_revision",
        "native_mujoco",
        "wasm_mujoco_package",
        "wasm_sha256",
    ] {
        if runtime[key].as_str().is_none_or(str::is_empty) {
            return Err(invalid(key));
        }
    }
    for asset in cfg["artifacts"]
        .as_array()
        .ok_or_else(|| invalid("artifacts"))?
    {
        let path = asset["path"]
            .as_str()
            .ok_or_else(|| invalid("artifacts.path"))?;
        crate::physics::verify_asset(
            path,
            read(path)?,
            asset["sha256"].as_str().ok_or_else(|| invalid(path))?,
        )?;
    }
    let model = cfg["model"].as_str().ok_or_else(|| invalid("model"))?;
    let xml = xmltree::Element::parse(read(model)?.as_slice()).map_err(|_| invalid(model))?;
    let dt = xml
        .get_child("option")
        .and_then(|e| e.attributes.get("timestep"))
        .ok_or_else(|| invalid("option.timestep"))?
        .parse::<f64>()
        .map_err(|_| invalid("option.timestep"))?;
    let axes = cfg["definition"]["axes"]
        .as_array()
        .ok_or_else(|| invalid("axes"))?;
    let mut positions = BTreeMap::new();
    let mut units = BTreeMap::new();
    for axis in axes {
        let id = axis["axis_id"]
            .as_str()
            .ok_or_else(|| invalid("axis_id"))?
            .to_owned();
        positions.insert(
            id.clone(),
            axis["neutral"].as_f64().ok_or_else(|| invalid("neutral"))?,
        );
        units.insert(id, axis["unit"].as_str().ok_or_else(|| invalid("unit"))?);
    }
    Execution::new(
        &pkg,
        &task,
        &cfg,
        dt,
        Feedback {
            time_s: 0.,
            positions: positions.clone(),
            // This disposable instance checks the observation schema only.
            // A sparse pair may be absent at the end of native preflight
            // (e.g. a carton has left its bed). Enable sparse lookup only
            // for advertised collections. Execution also checks both names.
            // No samples or receipts are carried into the live instance.
            observations: observation_names
                .iter()
                .map(|key| {
                    let pairs = matches!(
                        key.as_str(),
                        "contact_pairs_complete" | "body_contact_pairs_complete"
                    );
                    (key.clone(), if pairs { 1. } else { 0. })
                })
                .collect(),
            fault: None,
            joints: vec![],
        },
    )?;
    let hashes: BTreeMap<_, _> = files
        .iter()
        .map(|(k, v)| (k, format!("{:x}", Sha256::digest(v))))
        .collect();
    let digest = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&hashes).map_err(|_| invalid("files"))?)
    );
    let mut manifest = json!({"format":"forma.html.experimental","version":1,"mode":"live","machine":task["machine_id"],"source_sha256":digest,"files":hashes,"runtime":runtime,"initial_axes":positions,"units":units,"timestep_s":dt,"seed":null,"requires":["WebAssembly","ES modules","blob URLs"],"recording":null});
    if let Some(source) = cfg.get("cad_source_sha256") {
        manifest["cad_source_sha256"] = source.clone();
    }
    Ok(manifest)
}

/// Describe a data-only interactive checkpoint for the standalone live viewer.
/// The host must verify native solver replay before publication.
pub fn checkpoint_manifest(bytes: &[u8]) -> Result<Value, Error> {
    let (files, cursor) = crate::execution::live::Cursor::read_html(bytes)?;
    let invalid = |path: &str| {
        Error::new(
            "HTML_INPUT",
            path,
            "Use an in-flight position or transfer checkpoint with one active goal",
        )
    };
    let run = serde_json::to_value(&cursor).map_err(|_| invalid("run"))?;
    if !matches!(
        run["profile"].as_str(),
        Some("interactive-position/1" | "interactive-transfer/1")
    ) || !cursor.remaining().is_empty()
    {
        return Err(invalid("run.profile"));
    }
    let config: Value = serde_json::from_slice(&files["configuration.json"])
        .map_err(|_| invalid("configuration"))?;
    let goal = run["moves"]
        .as_array()
        .and_then(|m| m.last())
        .filter(|m| m["status"] == "accepted" && m["instance"] == run["target"]["instance_id"])
        .ok_or_else(|| invalid("run.moves"))?;
    let hashes: BTreeMap<_, _> = files
        .iter()
        .map(|(k, v)| (k, format!("{:x}", Sha256::digest(v))))
        .collect();
    let units: BTreeMap<_, _> = config["definition"]["axes"]
        .as_array()
        .ok_or_else(|| invalid("axes"))?
        .iter()
        .map(|axis| {
            Ok((
                axis["axis_id"].as_str().ok_or_else(|| invalid("axis_id"))?,
                &axis["unit"],
            ))
        })
        .collect::<Result<_, Error>>()?;
    Ok(json!({
        "format":"forma.html.experimental","version":1,"mode":"live",
        "checkpoint":"forma.scene-package/2","profile":run["profile"],
        "engine":run["engine"],"tick":cursor.tick(),"timestep_s":run["timestep"],
        "source_sha256":format!("{:x}",Sha256::digest(bytes)),"files":hashes,
        "target":run["target"],"goal":goal,"units":units,"transfer":config.get("live_transfer"),
        "requires":["WebAssembly","Worker","WebGL2","DecompressionStream","SubtleCrypto"],
        "seed":null,"recording":null,"provenance":"simulated"
    }))
}

/// Assemble verified native or Studio captures using the same trusted runtime kit.
/// A sequence has a nominal first transfer, alternative first transfer and ordered tail.
pub fn export_live_html(
    runtime: &Value,
    kit: &BTreeMap<String, Vec<u8>>,
    inputs: &[Vec<u8>],
    sequence: bool,
) -> Result<(String, Value), String> {
    if !(if sequence { 3..=33 } else { 1..=2 }).contains(&inputs.len()) {
        return Err(
            "Expected one checkpoint, optional variant, or sequence with variant and tail".into(),
        );
    }
    let mut assets = embedded_kit(runtime, kit, "forma.live-kit/1")?;
    let mut worlds = Vec::new();
    let mut lots = std::collections::BTreeSet::new();
    let mut transfers = std::collections::BTreeSet::new();
    for (index, bytes) in inputs.iter().enumerate() {
        let world = checkpoint_manifest(bytes).map_err(|e| e.to_string())?;
        if sequence && (world["tick"] != 0 || !world["transfer"].is_object()) {
            return Err("Sequence requires initial physical transfer checkpoints".into());
        }
        if sequence && (index != 1) {
            for (field, seen) in [("lot", &mut lots), ("id", &mut transfers)] {
                let id = world["transfer"][field]
                    .as_str()
                    .ok_or("Sequence requires physical transfers")?;
                if !seen.insert(id.to_owned()) {
                    return Err(format!("Duplicate transfer {field}"));
                }
            }
        }
        if index > 0 {
            let base: &Value = &worlds[0];
            for key in ["world_id", "scene_id", "instance_id"] {
                if world["target"][key] != base["target"][key] {
                    return Err(format!(
                        "variant.{key}: choose the same workcell and machine"
                    ));
                }
            }
        }
        embed(&mut assets, &format!("world-{index}"), bytes);
        worlds.push(world);
    }
    let manifest = json!({"format":"forma.live-html/1","runtime":runtime,"worlds":worlds,"sequence":sequence,"modes":{"live":1,"agent":1,"recorded_replay":1}});
    embed(&mut assets, "manifest", manifest.to_string().as_bytes());
    let html = include_str!("live_viewer.html").replace("<!--payloads-->", &assets);
    Ok((html, manifest))
}

/// Check the trusted install kit before embedding any executable bytes.
pub fn embedded_kit(
    runtime: &Value,
    kit: &BTreeMap<String, Vec<u8>>,
    schema: &str,
) -> Result<String, String> {
    crate::execution::live::check_html_metadata(runtime.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    if runtime["schema"] != schema
        || runtime["mujoco"] != "4.1.0"
        || runtime["version"] != env!("CARGO_PKG_VERSION")
        || runtime["revision"].as_str().is_none_or(str::is_empty)
    {
        return Err("runtime.json: install a matching FormaRust live kit with MuJoCo 4.1.0".into());
    }
    let mut assets = String::new();
    for name in ["viewer", "worker", "forma", "mujoco", "notices"] {
        let bytes = kit
            .get(name)
            .ok_or_else(|| format!("Missing runtime.{name}"))?;
        if runtime["hashes"][name] != format!("{:x}", Sha256::digest(bytes)) {
            return Err(format!(
                "runtime.{name}: digest mismatch, reinstall the live kit"
            ));
        }
        embed(&mut assets, name, bytes);
    }
    Ok(assets)
}

/// Encode binary input as inert base64 under a host-owned element ID.
pub fn embed(assets: &mut String, id: &str, bytes: &[u8]) {
    use base64::{engine::general_purpose::STANDARD, Engine};
    assets.push_str(&format!(
        "<script type=\"application/octet-stream\" id=\"{id}\">{}</script>\n",
        STANDARD.encode(bytes)
    ));
}
