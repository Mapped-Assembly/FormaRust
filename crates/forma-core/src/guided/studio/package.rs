use super::{digest, Motion, Planner, Session};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Build the pinned machine package from replayed CAD and verified STEP bytes.
pub fn package(
    session: &Session,
    bundle: String,
    motion: Motion,
) -> Result<(Value, BTreeMap<String, String>), Box<dyn std::error::Error>> {
    let journal = &session.journal;
    if journal.assembly_sha256.as_ref() != Some(&digest(bundle.as_bytes())) {
        return Err("Assembly STEP mismatch".into());
    }

    let (xml, mut report) = match &session.frame {
        Planner::Constraints(a) if motion != Motion::Carousel => a.motion_model(motion)?,
        Planner::Part(p) if motion == Motion::Part => p.model()?,
        Planner::Carousel(a) if motion == Motion::Carousel => a.model()?,
        _ => return Err("Wrong CAD profile for this motion".into()),
    };
    report["assembly_sha256"] = json!(journal.assembly_sha256);
    report["source_sha256"] = json!(journal.source_sha256);
    report["features_and_mates"] = json!(session.accepted);
    report["component_sha256"] = json!(journal.files);

    compile_bundle(xml, report, bundle, motion)
}

/// Both accepted guided designs and subsequent workbench revisions enter the
/// same configuration pinning, action planning and task generation code.
pub(crate) fn compile_bundle(
    xml: String,
    report: Value,
    bundle: String,
    motion: Motion,
) -> Result<(Value, BTreeMap<String, String>), Box<dyn std::error::Error>> {
    let mut files = BTreeMap::new();
    let mut artifacts = vec![];
    for (path, bytes) in [
        ("model.xml", xml),
        ("assembly.step", bundle),
        ("cad.json", serde_json::to_string_pretty(&report)?),
    ] {
        artifacts.push(json!({"path":path,"sha256":digest(bytes.as_bytes())}));
        files.insert(path.to_string(), bytes);
    }
    let (machine, axes, bindings, rates, sequence) = if motion == Motion::Carousel {
        carousel(&report)?
    } else if matches!(motion, Motion::Xy | Motion::Xyc) {
        coordinated(&report, motion == Motion::Xyc)?
    } else {
        let machine = match motion {
            Motion::Part => "cad-part",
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
        "model":"model.xml","artifacts":artifacts,"cad_source_sha256":report["source_sha256"],
        "bindings":bindings,"physical_limits":null});
    let pin = digest(&serde_json::to_vec(&cfg)?);
    let mut moves = vec![];
    let mut calls = vec![];
    for (id, targets) in sequence {
        let mut conditions = vec![];
        if report["pin_interface"].is_object() {
            let angle = targets["yaw"].as_f64().ok_or("Missing inspection angle")?;
            let (s, c) = angle.to_radians().sin_cos();
            for (field, expected) in [("rotation_3", s), ("rotation_0", c)] {
                for (op, bound) in [("gte", expected - 0.009), ("lte", expected + 0.009)] {
                    conditions.push(json!({"observation":format!("body:follower:{field}"),"operator":op,"value":bound}));
                }
            }
            conditions.push(json!({"observation":"body:follower:angular_speed_rad_s","operator":"lte","value":0.01}));
            conditions
                .push(json!({"observation":"max_penetration_mm","operator":"lte","value":0.02}));
            if angle != 0. {
                let stop = if angle > 0. { "stop_neg" } else { "stop_pos" };
                let pair = serde_json::to_string(&["load_pin", stop])?;
                conditions.push(
                    json!({"observation":format!("contact:{pair}"),"operator":"gte","value":0.01}),
                );
            }
        }
        moves.push(
            json!({"action_id":id,"handler":"move","parameters":{},"parameter_axes":{},
            "targets":targets,"rates":rates,"tool_parameters":[],
            "completion":{"source":"simulated","positions":true,"tolerance":0.15,"conditions":conditions,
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

// Advance one socket at a time in winding order, then unwind to the home pose.
fn carousel(report: &Value) -> Result<Program, String> {
    let tools = report["parts"].as_array().ok_or("Missing tool locations")?;
    let mut sequence = vec![];
    for part in tools.iter().filter(|p| p["role"] == "holder") {
        let xy = &part["center_mm"];
        let angle = xy[1]
            .as_f64()
            .ok_or("No Y")?
            .atan2(xy[0].as_f64().ok_or("No X")?)
            .to_degrees()
            .rem_euclid(360.);
        // Native and WASM atan2 may differ by one ULP. Canonicalize at
        // nanodegree precision before serializing the machine package.
        let angle = (angle * 1e9).round() / 1e9;
        sequence.push((
            format!("socket_{:02}", sequence.len() + 1),
            json!({"yaw":-angle}),
        ));
    }
    sequence.push(("home".into(), json!({"yaw":0})));
    Ok((
        "cad-carousel",
        json!([{"axis_id":"yaw","label":"C","unit":"degree","minimum":-360,"maximum":360,"neutral":0,"max_rate":150}]),
        json!({"yaw":{"joint":"spindle","actuator":"drive","control":"position"}}),
        json!({"yaw":150}),
        sequence,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalize_carousel_targets_across_math_libraries() {
        let report = json!({"parts":[{"role":"holder","center_mm":[-87.11555544218267,-87.11555544218262,210.]}]});
        let (_, _, _, _, moves) = carousel(&report).unwrap();
        assert_eq!(moves[0].1["yaw"], -225.);
        assert_eq!(moves[1].0, "home");
    }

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
