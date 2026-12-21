//! Generate a standalone machine from a completed, verified CAD journal.
use super::{digest, read_file, Assembly, Planner, Result, Run, Session};
use forma_core::guided::cad::constraints::Motion;
use serde_json::{json, Value};
use std::{fs, path::Path};

pub(in crate::guided) fn export(args: &[String]) -> Result<()> {
    let [source, cad, output] = args else {
        return Err("Expected guided physics SOURCE.json CAD_DIR NEW_MACHINE_DIR".into());
    };
    let report = compile(
        Path::new(source),
        Path::new(cad),
        Path::new(output),
        Motion::Inspection,
    )?;
    println!("{report}");
    Ok(())
}

pub(in crate::guided) fn compile(
    source: &Path,
    dir: &Path,
    dest: &Path,
    motion: Motion,
) -> Result<Value> {
    let path = dir.join("frame.json");
    let turn: Value = serde_json::from_slice(&fs::read(source)?)?;
    let run = Run::restore(&turn)?;
    if run.turn() != turn || !path.is_file() {
        return Err("Require a verified guided source and frame.json".into());
    }
    let session = Session::open(&run, &path, Planner::Constraints(Assembly::new(&run)?))?;
    let Planner::Constraints(assembly) = session.frame else {
        unreachable!()
    };
    let journal = session.journal;
    if journal.files.len() != session.accepted.len() || journal.assembly_sha256.is_none() {
        return Err("Incomplete STEP export".into());
    }
    // Regenerate from replayed feature decisions. Matching only the hashes in
    // the input journal would allow unrelated STEP geometry to be substituted.
    let mut solids = vec![];
    for (i, hash) in journal.files.iter().enumerate() {
        let id = session.accepted[i]["component"]["id"]
            .as_str()
            .ok_or("Missing part ID")?;
        let step = assembly.step(i)?;
        let file = dir.join(format!("{:03}-{id}.step", i + 1));
        if read_file(&file)?.as_ref() != Some(&step) || &digest(step.as_bytes()) != hash {
            return Err(format!("STEP mismatch for {id}").into());
        }
        solids.push(step);
    }
    let bundle = assembly.assemble(&solids)?;
    if read_file(&dir.join("assembly.step"))?.as_ref() != Some(&bundle)
        || Some(digest(bundle.as_bytes())) != journal.assembly_sha256
    {
        return Err("Assembly STEP mismatch".into());
    }
    let (xml, mut report) = assembly.motion_model(motion)?;
    report["assembly_sha256"] = json!(journal.assembly_sha256);
    report["source_sha256"] = json!(journal.source_sha256);
    report["features_and_mates"] = json!(session.accepted);
    report["component_sha256"] = json!(journal.files);

    if dest.try_exists()? {
        return Err("Use a new machine output directory".into());
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let tmp = tempfile::tempdir_in(parent)?;
    let mut artifacts = vec![];
    for (path, bytes) in [
        ("model.xml", xml.into_bytes()),
        ("assembly.step", bundle.into_bytes()),
        ("cad.json", serde_json::to_vec_pretty(&report)?),
    ] {
        fs::write(tmp.path().join(path), &bytes)?;
        artifacts.push(json!({"path":path,"sha256":digest(&bytes)}));
    }
    let machine = match motion {
        Motion::Inspection => "cad-rotary",
        Motion::Index => "cad-index",
        Motion::Linear => "cad-linear",
    };
    let slide = motion == Motion::Linear;
    let (axis, label, unit, joint) = if slide {
        ("x", "Carriage", "mm", "guide")
    } else {
        ("yaw", "Spindle", "degree", "spindle")
    };
    let limit = if slide {
        report["travel_limit"].as_f64().unwrap() as i32
    } else {
        100
    };
    let rate = if slide { limit } else { 60 };
    let definition = json!({"machine_id":machine,"axes":[{"axis_id":axis,"label":label,"unit":unit,
        "minimum":-limit,"maximum":limit,"neutral":0,"max_rate":rate}]});
    let cfg = json!({"format":"forma.mujoco-joints","version":1,"definition":definition,
        "model":"model.xml","artifacts":artifacts,"cad_source_sha256":journal.source_sha256,
        "bindings":{(axis):{"joint":joint,"actuator":"drive","control":"position"}},"physical_limits":null});
    let pin = digest(&serde_json::to_vec(&cfg)?);
    let mut moves = vec![];
    let mut calls = vec![];
    let stroke = limit * 9 / 10;
    let sequence = if slide {
        [
            ("extend", stroke),
            ("center", 0),
            ("retract", -stroke),
            ("return", 0),
        ]
    } else {
        [
            ("index_left", -60),
            ("inspect", 0),
            ("index_right", 75),
            ("return", 0),
        ]
    };
    for (id, angle) in sequence {
        moves.push(
            json!({"action_id":id,"handler":"move","parameters":{},"parameter_axes":{},
            "targets":{(axis):angle},"rates":{(axis):rate},"tool_parameters":[],
            "completion":{"source":"simulated","positions":true,"tolerance":0.15,"conditions":[],
                          "dwell_s":0.2,"timeout_s":4}}),
        );
        calls.push(json!({"action_id":id,"parameters":{}}));
    }
    let pkg = json!({"format":"forma.machine-package","version":1,"definition":definition,
        "adapter":{"configuration_sha256":pin},"actions":moves});
    let task = json!({"format":"forma.native-runtime-task","version":1,"machine_id":machine,
        "configuration_sha256":pin,"actions":calls});
    for (name, value) in [
        ("configuration.json", cfg),
        ("machine-package.json", pkg),
        ("task.json", task),
    ] {
        fs::write(tmp.path().join(name), serde_json::to_vec_pretty(&value)?)?;
    }
    fs::rename(tmp.path(), dest)?;
    Ok(report)
}
