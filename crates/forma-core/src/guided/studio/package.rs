use super::{digest, Motion, Planner, Session};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Build the pinned machine package from replayed CAD and verified STEP bytes.
pub fn package(
    session: &Session,
    bundle: String,
    motion: Motion,
) -> Result<(Value, BTreeMap<String, String>), Box<dyn std::error::Error>> {
    let Planner::Constraints(assembly) = &session.frame else {
        return Err("Expected constrained CAD".into());
    };
    let journal = &session.journal;
    if journal.assembly_sha256.as_ref() != Some(&digest(bundle.as_bytes())) {
        return Err("Assembly STEP mismatch".into());
    }
    let mut files = BTreeMap::new();
    let (xml, mut report) = assembly.motion_model(motion)?;
    report["assembly_sha256"] = json!(journal.assembly_sha256);
    report["source_sha256"] = json!(journal.source_sha256);
    report["features_and_mates"] = json!(session.accepted);
    report["component_sha256"] = json!(journal.files);

    let mut artifacts = vec![];
    for (path, bytes) in [
        ("model.xml", xml),
        ("assembly.step", bundle),
        ("cad.json", serde_json::to_string_pretty(&report)?),
    ] {
        artifacts.push(json!({"path":path,"sha256":digest(bytes.as_bytes())}));
        files.insert(path.to_string(), bytes);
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
        files.insert(name.to_string(), serde_json::to_string_pretty(&value)?);
    }

    Ok((report, files))
}
