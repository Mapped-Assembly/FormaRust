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
    let (machine, axes, bindings, rates, sequence) = if matches!(motion, Motion::Xy | Motion::Xyc) {
        coordinated(&report, motion == Motion::Xyc)?
    } else {
        let machine = match motion {
            Motion::Inspection => "cad-rotary",
            Motion::Index => "cad-index",
            Motion::Linear => "cad-linear",
            _ => unreachable!(),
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
        let axes = json!([{"axis_id":axis,"label":label,"unit":unit,
        "minimum":-limit,"maximum":limit,"neutral":0,"max_rate":rate}]);
        let bindings = json!({(axis):{"joint":joint,"actuator":"drive","control":"position"}});
        let rates = json!({(axis):rate});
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
        (
            machine,
            axes,
            bindings,
            rates,
            sequence
                .into_iter()
                .map(|(id, v)| (id.to_string(), json!({(axis):v})))
                .collect(),
        )
    };
    let definition = json!({"machine_id":machine,"axes":axes});
    let cfg = json!({"format":"forma.mujoco-joints","version":1,"definition":definition,
        "model":"model.xml","artifacts":artifacts,"cad_source_sha256":journal.source_sha256,
        "bindings":bindings,"physical_limits":null});
    let pin = digest(&serde_json::to_vec(&cfg)?);
    let mut moves = vec![];
    let mut calls = vec![];
    for (id, targets) in sequence {
        moves.push(
            json!({"action_id":id,"handler":"move","parameters":{},"parameter_axes":{},
            "targets":targets,"rates":rates,"tool_parameters":[],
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

type Program = (&'static str, Value, Value, Value, Vec<(String, Value)>);

// Inverse planar kinematics for a fixed inspection point directly over bed centre.
// Read feature offsets from the accepted CAD, never from the project description.
fn coordinated(report: &Value, rotary: bool) -> Result<Program, String> {
    let mut axes = vec![];
    let mut rates = json!({});
    let mut bindings = json!({});
    let mut limits = vec![];
    for a in report["axes"].as_array().ok_or("Missing drive report")? {
        let id = a["axis_id"].as_str().ok_or("Missing axis")?;
        let limit = a["limit"].as_f64().ok_or("Missing stroke")?;
        limits.push(limit);
        let rate = if id == "yaw" { 90. } else { limit };
        rates[id] = json!(rate);
        bindings[id] = json!({"joint":format!("joint_{id}"),"actuator":format!("drive_{id}"),"control":"position"});
        axes.push(
            json!({"axis_id":id,"label":if id=="yaw"{"C".into()}else{id.to_uppercase()},
            "unit":a["unit"],"minimum":-limit,"maximum":limit,"neutral":0,"max_rate":rate}),
        );
    }
    if limits.len() != if rotary { 3 } else { 2 } {
        return Err("Drive count mismatch".into());
    }
    let mut sequence = vec![];
    let mut push = |name: String, x: f64, y: f64, angle: f64| -> Result<(), String> {
        if x.abs() > limits[0] || y.abs() > limits[1] {
            return Err(format!(
                "{name} exceeds travel. Increase bed or cross-slide clearance"
            ));
        }
        let mut target = json!({"x":x,"y":y});
        if rotary {
            target["yaw"] = json!(angle)
        }
        sequence.push((name, target));
        Ok(())
    };
    let cuts = report["features_and_mates"]
        .as_array()
        .and_then(|v| v.last())
        .and_then(|v| v["features"].as_array())
        .ok_or("Missing fixture")?;
    if cuts.len() >= 2 {
        for (i, cut) in cuts.iter().enumerate() {
            let offset = |j: usize| cut["offset_mm"][j].as_f64().ok_or("Missing feature centre");
            let (u, v) = (offset(0)?, offset(1)?);
            let angle: f64 = if rotary {
                if i % 2 == 0 {
                    30.
                } else {
                    -30.
                }
            } else {
                0.
            };
            let (s, c) = angle.to_radians().sin_cos();
            push(
                format!("align_{:02}", i + 1),
                v * s - u * c,
                -u * s - v * c,
                angle,
            )?;
        }
    } else {
        let (x, y) = (0.8 * limits[0], 0.8 * limits[1]);
        push("cross_feed".into(), x, -y, 45.)?;
        push("traverse".into(), -x, y, -45.)?;
        push("corner".into(), x, y, 0.)?;
    }
    push("home".into(), 0., 0., 0.)?;
    Ok((
        if rotary { "cad-xyc" } else { "cad-xy" },
        json!(axes),
        bindings,
        rates,
        sequence,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_follow_cad_offsets_and_reject_out_of_reach_points() {
        let mut report = json!({"axes":[{"axis_id":"x","limit":30.},{"axis_id":"y","limit":20.}],
            "features_and_mates":[{"features":[{"offset_mm":[-20.,10.]},{"offset_mm":[12.,4.]}]}]});
        let (_, axes, _, _, moves) = coordinated(&report, false).unwrap();
        assert_eq!(axes.as_array().unwrap().len(), 2);
        assert_eq!(moves[0].1, json!({"x":20.,"y":-10.}));
        assert_eq!(moves[1].1, json!({"x":-12.,"y":-4.}));
        assert_eq!(moves[2].1, json!({"x":0.,"y":0.}));
        report["axes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"axis_id":"yaw","limit":100.}));
        let (_, _, _, _, rotated) = coordinated(&report, true).unwrap();
        assert_eq!(rotated[1].1["yaw"], -30.);
        assert!((rotated[0].1["x"].as_f64().unwrap() - (5. + 10. * 3f64.sqrt())).abs() < 1e-9);
        report["axes"][0]["limit"] = json!(21.);
        assert!(coordinated(&report, true).unwrap_err().contains("align_01"));
    }
}
