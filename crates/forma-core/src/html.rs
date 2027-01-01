//! Standalone HTML targets for pinned live machine tasks and committed recordings.
mod capabilities;
pub mod geometry;
mod replay;
use crate::{
    execution::{Execution, Feedback},
    Error,
};
pub use capabilities::delivery_capabilities;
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
    let invalid = |path: &str| {
        Error::new("HTML_INPUT", path, "Missing or invalid live target input. Restore the declared project files and matching runtime pins.")
    };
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
    manifest["capabilities"] = capabilities::task();
    if let Some(source) = cfg.get("cad_source_sha256") {
        manifest["cad_source_sha256"] = source.clone();
    }
    Ok(manifest)
}

/// Describe a data-only interactive checkpoint for the standalone live viewer.
/// The host must verify native solver replay before publication.
pub fn checkpoint_manifest(bytes: &[u8]) -> Result<Value, Error> {
    use crate::live_checkpoint::LiveCheckpoint;
    let (files, state) = LiveCheckpoint::read(bytes, true)?;
    let invalid = |path: &str| {
        Error::new(
            "HTML_INPUT",
            path,
            "Use a running live project without pending external commands",
        )
    };
    let hashes: BTreeMap<_, _> = files
        .iter()
        .map(|(k, v)| (k, format!("{:x}", Sha256::digest(v))))
        .collect();
    let (run, config, tick) = match state {
        LiveCheckpoint::Study(study) => {
            let mut run = study.snapshot();
            if run["status"] != "running" {
                return Err(invalid("run.status"));
            }
            run["timestep"] = json!(86400);
            let tick = run["tick"].as_u64().ok_or_else(|| invalid("run.tick"))?;
            (run, Value::Null, tick)
        }
        LiveCheckpoint::Machine(cursor) => {
            let mut run = serde_json::to_value(&cursor).map_err(|_| invalid("run"))?;
            if !(matches!(
                run["profile"].as_str(),
                Some(
                    "interactive-position/1"
                        | "interactive-transfer/1"
                        | "interactive-batch/1"
                        | "interactive-program/1"
                )
            ) || crate::execution::sequence::PROFILES
                .iter()
                .any(|p| run["profile"] == p.profile))
                || !cursor.remaining().is_empty()
            {
                return Err(invalid("run.profile"));
            }
            let config: Value = serde_json::from_slice(&files["configuration.json"])
                .map_err(|_| invalid("configuration"))?;
            if run["profile"] == "interactive-program/1" {
                if run["program"]["status"] != "running" {
                    return Err(invalid("run.program"));
                }
                // A Cartesian program has no agent target. Describe the
                // machine and scene without inventing a scoped agent receipt.
                let observation: Value = serde_json::from_slice(&files["observation.json"])
                    .map_err(|_| invalid("observation"))?;
                run["target"] = json!({"scene_id":observation["scene"]["id"],
                    "scene_revision":observation["scene"]["revision"],"machine_id":config["definition"]["machine_id"],
                    "configuration_sha256":observation["identity"]["configuration_sha256"],
                    "world_sha256":cursor.world_sha256()});
            }
            (run, config, cursor.tick())
        }
    };
    let autonomous =
        run["profile"] == "interactive-program/1" || run["profile"] == "eco-retention/1";
    let goal = if autonomous {
        None
    } else {
        Some(
            run["moves"]
                .as_array()
                .and_then(|m| m.last())
                .filter(|m| {
                    m["status"] == "accepted" && m["instance"] == run["target"]["instance_id"]
                })
                .ok_or_else(|| invalid("run.moves"))?,
        )
    };
    let units = if autonomous {
        BTreeMap::new()
    } else {
        config["definition"]["axes"]
            .as_array()
            .ok_or_else(|| invalid("axes"))?
            .iter()
            .map(|axis| {
                Ok((
                    axis["axis_id"].as_str().ok_or_else(|| invalid("axis_id"))?,
                    &axis["unit"],
                ))
            })
            .collect::<Result<_, Error>>()?
    };
    let lineage = run["lineage"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let agent_eligible = !autonomous
        && config.get("live_batch").is_none()
        && !crate::execution::sequence::pinned(&config)
        && tick == 0
        && lineage.is_empty()
        && run["moves"]
            .as_array()
            .is_some_and(|moves| moves.len() == 1);
    Ok(json!({
        "format":"forma.html.experimental","version":1,"mode":"live",
        "checkpoint":"forma.scene-package/2","profile":run["profile"],
        "engine":run["engine"],"tick":tick,"timestep_s":run["timestep"],
        "source_sha256":format!("{:x}",Sha256::digest(bytes)),"files":hashes,
        "target":run["target"],"goal":goal,"units":units,"transfer":config.get("live_transfer"),
        "requires":capabilities::WORKCELL,"lineage":lineage,"agent_eligible":agent_eligible,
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
    assemble(runtime, kit, inputs, sequence, |_| Ok(()))
}

/// Studio packages a single worker capture. Require its compiled geometry
/// before embedding the world. Measurement-only studies have no model.
pub fn export_studio_html(
    runtime: &Value,
    kit: &BTreeMap<String, Vec<u8>>,
    bytes: Vec<u8>,
    compiled: Option<geometry::StudioGeometry>,
) -> Result<String, String> {
    let mut compiled = compiled;
    assemble(runtime, kit, &[bytes], false, |world| {
        if world["profile"] == "eco-retention/1" {
            return Ok(());
        }
        compiled
            .take()
            .ok_or("model: missing compiled geometry. Reopen the workcell.")?
            .check(world, runtime)
    })
    .map(|(html, _)| html)
}

fn assemble(
    runtime: &Value,
    kit: &BTreeMap<String, Vec<u8>>,
    inputs: &[Vec<u8>],
    sequence: bool,
    mut check: impl FnMut(&Value) -> Result<(), String>,
) -> Result<(String, Value), String> {
    if !(if sequence { 3..=33 } else { 1..=2 }).contains(&inputs.len()) {
        return Err(
            "worlds: invalid checkpoint count. Supply one checkpoint, an optional variant, or a sequence of 3 to 33 checkpoints.".into(),
        );
    }
    let mut assets = embedded_kit(runtime, kit, "forma.live-kit/1")?;
    let mut worlds = Vec::new();
    let mut lots = std::collections::BTreeSet::new();
    let mut transfers = std::collections::BTreeSet::new();
    for (index, bytes) in inputs.iter().enumerate() {
        let world = checkpoint_manifest(bytes).map_err(|e| format!("worlds[{index}]: {e}"))?;
        check(&world)?;
        if sequence && (world["agent_eligible"] != true || !world["transfer"].is_object()) {
            return Err(format!("worlds[{index}]: sequence requires an initial transfer. Supply an unforked tick-zero transfer with one goal."));
        }
        if sequence && (index != 1) {
            for (field, seen) in [("lot", &mut lots), ("id", &mut transfers)] {
                let id = world["transfer"][field]
                    .as_str()
                    .ok_or_else(|| format!("worlds[{index}].transfer.{field}: missing value. Supply a complete transfer."))?;
                if !seen.insert(id.to_owned()) {
                    return Err(format!("worlds[{index}].transfer.{field}: duplicate value. Use a distinct transfer {field} for each handoff."));
                }
            }
        }
        if index > 0 {
            let base: &Value = &worlds[0];
            if world["engine"] != base["engine"] {
                return Err("variant.engine: choose the same simulation engine".into());
            }
            for key in ["world_id", "scene_id", "instance_id", "machine_id"] {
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
    let capabilities = capabilities::workcell(&worlds, sequence);
    let manifest = json!({"format":"forma.live-html/1","runtime":runtime,"worlds":worlds,
        "sequence":sequence,"modes":capabilities["modes"],"capabilities":capabilities});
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
    for (field, expected) in [
        ("schema", schema),
        ("mujoco", "4.1.0"),
        ("version", env!("CARGO_PKG_VERSION")),
    ] {
        if runtime[field] != expected {
            return Err(format!("runtime.{field}: incompatible kit. Install the matching kit with {field} {expected}."));
        }
    }
    if runtime["revision"]
        .as_str()
        .is_none_or(|s| s.trim().is_empty())
    {
        return Err(
            "runtime.revision: missing build revision. Reinstall the pinned runtime kit.".into(),
        );
    }
    let mut assets = String::new();
    for name in ["viewer", "worker", "forma", "mujoco", "notices"] {
        let bytes = kit.get(name).ok_or_else(|| {
            format!("runtime.{name}: missing asset. Reinstall the pinned runtime kit.")
        })?;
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
