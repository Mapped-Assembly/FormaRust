//! A free body before the wheel separates qpos and qvel addresses. The hinge
//! reference is intentionally nonzero so initialization cannot mask an error.
use super::*;

const MODEL: &str = r#"<mujoco>
  <compiler angle="radian"/>
  <worldbody>
    <geom name="floor" type="plane" pos="0 0 -.117" size="2 2 .01"/>
    <body name="cargo" pos="1 0 0"><freejoint/><geom size=".01"/></body>
    <body name="truck">
      <joint type="slide" axis="0 1 0"/><joint type="slide" axis="0 0 1"/>
      <geom name="platform" type="box" pos="0 0 -.006" size=".1 .6 .006"/>
      <body name="hub" pos="0 0 -.076">
        <joint name="axle" type="hinge" axis="-1 0 0" ref=".5" armature=".001"/>
        <geom name="tire" type="cylinder" size=".041 .013" zaxis="1 0 0"/>
      </body>
    </body>
  </worldbody>
  <actuator>
    <velocity name="motor" joint="axle" kv=".055" ctrlrange="-22 22" forcerange="-.092 .092"/>
  </actuator>
</mujoco>"#;

fn config() -> Value {
    json!({
        "model": "model.xml", "artifacts": [],
        "definition": {"axes": [{"axis_id":"drive", "minimum":-22, "maximum":22,
            "neutral":0, "max_rate":40, "unit":"rad/s"}]},
        "bindings": {"drive":{"joint":"axle","actuator":"motor","control":"velocity"}},
        "truck_dispatch": {
            "truck":"truck", "deck":"platform", "road":"floor", "wheels":["drive"],
            "tires":["tire"], "rear_mm":600, "deck_half_width_mm":100, "wheel_radius_mm":41,
            "lanes":{}
        }
    })
}

fn load(xml: &str, config: &Value) -> Result<Engine, Error> {
    Engine::from_inputs(
        &BTreeMap::from([("model.xml".into(), xml.as_bytes().to_vec())]),
        config,
    )
}

#[test]
fn wheel_feedback_measures_speed_and_keeps_hinge_reference() {
    let mut engine = load(MODEL, &config()).unwrap();
    let b = engine.bindings[0].clone();
    assert_ne!(b.q, b.d);
    assert_eq!(engine.feedback().positions["drive"], 0.);
    // SAFETY: the binding was resolved from these live model and data arrays.
    assert_eq!(unsafe { *(*engine.data).qpos.add(b.q) }, 0.5);
    let actual = engine
        .step(&BTreeMap::from([("drive".into(), 10.)]))
        .unwrap();
    let speed = actual.positions["drive"];
    assert!(speed > 0. && speed < 10.);
    assert_eq!(speed, unsafe { *(*engine.data).qvel.add(b.d) });
}

#[test]
fn wheel_bindings_reject_wrong_drive_or_geometry() {
    let mut other = config();
    other.as_object_mut().unwrap().remove("truck_dispatch");
    assert!(load(MODEL, &other).is_err());
    for (before, after) in [
        ("velocity", "position"),
        ("kv=\".055\"", "kv=\".055\" gear=\"2\""),
        ("ctrlrange=\"-22 22\"", "ctrlrange=\"-20 20\""),
        ("forcerange=\"-.092 .092\"", ""),
        ("axis=\"-1 0 0\"", "axis=\"0 1 0\""),
        ("size=\".041 .013\"", "size=\".04 .013\""),
        ("size=\".1 .6 .006\"", "size=\".1 .5 .006\""),
    ] {
        let invalid = MODEL.replace(before, after);
        let Err(error) = load(&invalid, &config()) else {
            panic!("accepted {invalid}");
        };
        assert_eq!(error.code, "PHYSICS_CONTRACT", "{invalid}");
    }
}

#[test]
fn every_declared_truck_lane_needs_contact_bindings() {
    let mut line = config();
    line["truck_dispatch"]["lanes"]["load"] = json!({});
    for contacts in [Value::Null, json!({}), json!({"other": {}})] {
        if !contacts.is_null() {
            line["transfer_contacts"] = contacts;
        }
        let Err(error) = load(MODEL, &line) else {
            panic!("accepted a lane without matching contact bindings");
        };
        assert!(error.to_string().contains("transfer contacts"), "{error}");
    }
}
