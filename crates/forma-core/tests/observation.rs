use forma_core::{
    execution::Feedback,
    observation::{project, FrameMapping, ObservationIdentity, ObservationScope},
    oi, Scene,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

fn fixture() -> (
    Scene,
    Value,
    Feedback,
    ObservationIdentity,
    FrameMapping,
    ObservationScope,
) {
    let scene = oi::import(include_str!("../../../fixtures/room-table.oi.json"), "room").unwrap();
    let config = json!({"format":"forma.mujoco-joints","version":1,"definition":{"axes":[
        {"axis_id":"arm","unit":"degree","minimum":-90,"maximum":90,"max_rate":30},
        {"axis_id":"hidden","unit":"mm","minimum":0,"maximum":10,"max_rate":5}
    ]}});
    let feedback = Feedback {
        time_s: 1.0,
        positions: BTreeMap::from([("arm".into(), 12.0), ("hidden".into(), 8.0)]),
        observations: BTreeMap::from([
            ("body:table:x_mm".into(), 100.0),
            ("body:table:y_mm".into(), 200.0),
            ("body:table:z_mm".into(), 300.0),
            ("geom:finger:normal_force_n".into(), 0.0),
            ("geom:hidden:normal_force_n".into(), 5.0),
        ]),
        fault: None,
        joints: vec![],
    };
    let identity = ObservationIdentity {
        epoch: "epoch".into(),
        runtime_revision: 12,
        scene_revision: scene.revision,
        configuration_sha256: format!("{:x}", Sha256::digest(serde_json::to_vec(&config).unwrap())),
    };
    let frame = FrameMapping {
        model_frame: "model".into(),
        scene_frame: "scene".into(),
        rotation: [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
        translation_m: [1.0, 0.0, 0.0],
    };
    let scope = ObservationScope {
        bodies: BTreeMap::from([(scene.instances[0].id.clone(), "table".into())]),
        axes: BTreeSet::from(["arm".into()]),
        geoms: BTreeSet::from(["finger".into(), "unknown".into()]),
        ..ObservationScope::default()
    };
    (scene, config, feedback, identity, frame, scope)
}

#[test]
fn scope_and_frame_conversion_preserve_measurement_semantics() {
    let (s, c, f, i, m, scope) = fixture();
    let before = serde_json::to_value(&f).unwrap();
    let obs = project(&s, &c, &f, i, m, &scope).unwrap();
    let point = obs.objects[&s.instances[0].id].body_origin_scene_m.unwrap();
    for (actual, expected) in point.iter().zip([1.1, 0.3, -0.2]) {
        assert!((*actual - expected).abs() < 1e-12);
    }
    assert_eq!(obs.axes["arm"].position, Some(12.0));
    assert_eq!(obs.axes["arm"].unit, "degree");
    assert!(!obs.axes.contains_key("hidden"));
    assert_eq!(obs.normal_force_n["finger"], Some(0.0));
    assert_eq!(obs.normal_force_n["unknown"], None);
    assert!(!obs.normal_force_n.contains_key("hidden"));
    assert_eq!(obs.objects.len(), 1);
    assert_eq!(obs.tcp_scene_m, None);
    assert_eq!(obs.grasped_object, None);
    assert_eq!(obs.contact_pairs, None);
    assert!(obs.capabilities.motion_tools.is_empty());
    assert_eq!(serde_json::to_value(&f).unwrap(), before);
}

#[test]
fn missing_measurement_never_falls_back_to_scene_placement() {
    let (s, c, mut f, i, m, scope) = fixture();
    f.observations.remove("body:table:z_mm");
    f.positions.remove("arm");
    let obs = project(&s, &c, &f, i, m, &scope).unwrap();
    assert_eq!(obs.objects[&s.instances[0].id].body_origin_scene_m, None);
    assert_eq!(obs.axes["arm"].position, None);
    let encoded = serde_json::to_value(obs).unwrap();
    assert!(encoded["tcp_scene_m"].is_null());
}

#[test]
fn invalid_frame_pin_scope_and_fault_are_rejected() {
    let (s, c, mut f, mut i, mut m, mut scope) = fixture();
    m.rotation[2][1] = 1.0;
    assert!(project(&s, &c, &f, i.clone(), m.clone(), &scope).is_err());
    m.rotation[2][1] = -1.0;
    i.scene_revision += 1;
    assert!(project(&s, &c, &f, i.clone(), m.clone(), &scope).is_err());
    i.scene_revision = s.revision;
    let mut wrong = i.clone();
    wrong.configuration_sha256 = "bad".into();
    assert!(project(&s, &c, &f, wrong, m.clone(), &scope).is_err());
    scope.axes.insert("not-defined".into());
    assert!(project(&s, &c, &f, i.clone(), m.clone(), &scope).is_err());
    scope.axes.remove("not-defined");
    f.fault = Some("solver warning".into());
    assert!(project(&s, &c, &f, i, m, &scope).is_err());
}

#[test]
fn rich_measurements_are_scoped_and_not_grasp_claims() {
    use forma_core::observation::contact_key;
    let (s, c, mut f, i, m, mut scope) = fixture();
    scope.tcp_site = Some("tcp".into());
    scope.gripper_axes.insert("arm".into());
    for (k, value) in [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
        .into_iter()
        .enumerate()
    {
        f.observations
            .insert(format!("body:table:rotation_{k}"), value);
        f.observations
            .insert(format!("site:tcp:rotation_{k}"), value);
    }
    for axis in ["x", "y", "z"] {
        f.observations.insert(format!("site:tcp:{axis}_mm"), 100.0);
    }
    f.observations.insert("contact_pairs_complete".into(), 1.0);
    f.observations.insert(contact_key("finger", "unknown"), 2.0);
    f.observations.insert(contact_key("finger", "hidden"), 7.0);
    let obs = project(&s, &c, &f, i.clone(), m.clone(), &scope).unwrap();
    assert!(obs.tcp_scene_m.is_some());
    let q = obs.tcp_rotation_scene_xyzw.unwrap();
    assert!((q[0] + 0.5_f64.sqrt()).abs() < 1e-12);
    assert_eq!(obs.objects[&s.instances[0].id].rotation_scene_xyzw, Some(q));
    assert_eq!(obs.gripper["arm"].position, Some(12.0));
    assert_eq!(
        obs.contact_pairs.unwrap(),
        vec![["finger".to_string(), "unknown".to_string()]]
    );
    assert_eq!(obs.contact_pair_force_n, Some(vec![2.0]));
    assert_eq!(obs.grasped_object, None);
    f.observations.remove(&contact_key("finger", "unknown"));
    let obs = project(&s, &c, &f, i, m, &scope).unwrap();
    assert_eq!(obs.contact_pairs, Some(vec![]));
}
