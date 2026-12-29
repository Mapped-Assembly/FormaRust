//! Public contract and edit lifecycle for #363.
#[path = "non_penetration/publication.rs"]
mod publication;
#[path = "non_penetration/workbench.rs"]
mod workbench;

use forma_core::{
    edit::{Command, Editor},
    non_penetration::{Frame, Geometry, MotionModel, Policy, Triangle, Units},
    Error, Scene, Transform,
};
use serde_json::{json, Value};

const SAMPLE: &str = include_str!("../../../fixtures/non-penetration/mount.json");

fn mount() -> Scene {
    Scene::from_json(SAMPLE).unwrap()
}

fn rebind(scene: &mut Scene) {
    let p = scene.non_penetration.as_mut().unwrap();
    p.rules[0].a.revision = p.surfaces[0].revision();
    p.rules[0].b.revision = p.surfaces[1].revision();
}

fn rejected(scene: &Scene, code: &str) -> Error {
    let error = scene.validate().expect_err("invalid candidate");
    assert_eq!(error.code, code, "{error:?}");
    error
}

fn edit(editor: &mut Editor, action: Value) -> Result<(), Error> {
    let revision = editor.scene().revision;
    let command=Command::from_json(&json!({
        "schema_version":"0.1.0","scene_id":"mount-check",
        "command_id":format!("edit-{revision}"),"expected_scene_revision":revision,"action":action
    }).to_string())?;
    editor.apply(command).map(|_| ())
}

#[test]
fn authored_fit_has_live_world_witnesses_and_no_path_approval() {
    let mut scene = mount();
    let report = scene.compile_non_penetration().unwrap().unwrap();
    let witness = report.pairs[0].closest.as_ref().unwrap();
    assert_eq!(witness.gap_mm, Some(2.));
    assert_eq!(witness.required_gap_mm, 2.);
    assert_eq!(witness.point_b_mm[2], 3.);
    assert!(!report.path_verified);
    scene.instances.reverse();
    scene.instances[0].name = "New label".into();
    scene.instances[0].visible = false;
    scene.non_penetration.as_mut().unwrap().surfaces.reverse();
    let reloaded = Scene::reopen(&scene.to_json().unwrap(), &scene.id).unwrap();
    assert_eq!(reloaded.compile_non_penetration().unwrap().unwrap(), report);
    scene.instances[0].transform.translation_m[2] = 0.00299;
    let failure = rejected(&scene, "NON_PENETRATION");
    assert_eq!(
        failure.details.as_ref().unwrap()["reason"],
        "insufficient_gap"
    );
    assert_eq!(
        Scene::from_json(&serde_json::to_string(&scene).unwrap()).unwrap_err(),
        failure
    );
    assert!(Editor::new(scene).is_err());
}

#[test]
fn missing_unknown_and_incompatible_declarations_fail_closed() {
    let source: Value = serde_json::from_str(SAMPLE).unwrap();
    for path in [
        "/non_penetration",
        "/non_penetration/surfaces/0/units",
        "/non_penetration/surfaces/0/frame",
        "/non_penetration/surfaces/0/geometry/thickness_mm",
        "/non_penetration/rules/0/a/revision",
        "/non_penetration/rules/0/contacts",
        "/non_penetration/rules/0/response",
        "/non_penetration/rules/0/motion_model",
    ] {
        let mut doc = source.clone();
        *doc.pointer_mut(path).unwrap() = Value::Null;
        assert_eq!(
            Scene::from_json(&doc.to_string()).unwrap_err().code,
            "DECODE",
            "{path}"
        );
    }
    for (path, bad) in [
        ("/surfaces/0/units", json!("inch")),
        ("/surfaces/0/frame", json!("world")),
        (
            "/surfaces/0/geometry",
            json!({"kind":"solid","thickness_mm":1}),
        ),
        ("/rules/0/response", json!("ignore")),
        ("/rules/0/motion_model", json!("unknown")),
    ] {
        let mut policy = source["non_penetration"].clone();
        *policy.pointer_mut(path).unwrap() = bad;
        assert!(serde_json::from_value::<Policy>(policy).is_err(), "{path}");
    }
    let mut scene = mount();
    scene.schema_version = "0.2.0".into();
    rejected(&scene, "SCHEMA");
    scene.non_penetration = None;
    assert!(scene.compile_non_penetration().unwrap().is_none());
    assert!(!scene.to_json().unwrap().contains("non_penetration"));
}

#[test]
fn invalid_or_conflicting_bindings_are_rejected_even_when_inactive() {
    let wrong = |mutate: fn(&mut Policy)| {
        let mut scene = mount();
        let p = scene.non_penetration.as_mut().unwrap();
        p.phase = "removed".into();
        mutate(p);
        rejected(&scene, "NON_PENETRATION_BINDING");
    };
    wrong(|p| p.surfaces[1].instance_id = "missing".into());
    wrong(|p| p.rules[0].a.surface_id = "missing".into());
    wrong(|p| p.rules[0].a = p.rules[0].b.clone());
    wrong(|p| p.rules[0].required_gap_mm = -1.);
    wrong(|p| p.rules[0].required_gap_mm = f64::NAN);
    wrong(|p| p.rules[0].active_phases.clear());
    wrong(|p| p.phase = "misprint".into());
    wrong(|p| p.rules[0].contacts[0].phase = "removed".into());
    wrong(|p| p.rules[0].contacts[0].b_feature = "other".into());
    wrong(|p| p.rules[0].active_phases.push("other".into()));
    wrong(|p| p.surfaces[0].geometry = Geometry::Shell { thickness_mm: 0. });
    wrong(|p| p.surfaces.push(p.surfaces[0].clone()));
    wrong(|p| {
        let mut reversed = p.rules[0].clone();
        reversed.id = "other".into();
        reversed.contacts.clear();
        std::mem::swap(&mut reversed.a, &mut reversed.b);
        p.rules.push(reversed)
    });
    let mut scene = mount();
    scene.non_penetration.as_mut().unwrap().phase = "removed".into();
    let fit = scene.compile_non_penetration().unwrap().unwrap();
    assert!(!fit.pairs[0].active && fit.pairs[0].closest.is_none());
    scene.instances[1].cloud_version_id = Some("changed".into());
    rejected(&scene, "NON_PENETRATION_STALE");
}

#[test]
fn named_contact_is_local_to_both_features_and_phase_and_never_permits_overlap() {
    let mut scene = mount();
    scene.instances[1].transform.translation_m[2] = 0.001;
    scene.non_penetration.as_mut().unwrap().rules[0].required_gap_mm = 0.;
    rejected(&scene, "NON_PENETRATION");
    scene.non_penetration.as_mut().unwrap().phase = "locked".into();
    let report = scene.compile_non_penetration().unwrap().unwrap();
    let witness = report.pairs[0].closest.as_ref().unwrap();
    assert!(witness.contact_allowed);
    assert_eq!(witness.gap_mm, Some(0.));
    scene.instances[1].transform.translation_m[2] = 0.0009;
    rejected(&scene, "NON_PENETRATION");
    scene.instances[1].transform.translation_m[2] = 0.001;
    let p = scene.non_penetration.as_mut().unwrap();
    p.rules[0].required_gap_mm = 2.;
    let features = &mut p.surfaces[1].features;
    let mut neighbor = features[0].clone();
    neighbor.id = "adjacent".into();
    for v in &mut neighbor.triangles[0] {
        v[2] += 1.5;
    }
    features.push(neighbor);
    rebind(&mut scene);
    let details = rejected(&scene, "NON_PENETRATION").details.unwrap();
    assert_eq!(details["b_feature"], "adjacent");
    assert_eq!(details["required_gap_mm"], 2.);
}

#[test]
fn phase_change_and_refit_are_atomic_and_participate_in_history() {
    let mut initial = mount();
    let policy = initial.non_penetration.take().unwrap();
    initial.schema_version = "0.1.0".into();
    let mut editor = Editor::new(initial).unwrap();
    edit(
        &mut editor,
        json!({"operation":"set_non_penetration","policy":policy}),
    )
    .unwrap();
    edit(&mut editor, json!({"operation":"undo"})).unwrap();
    assert!(editor.scene().non_penetration.is_none());
    edit(&mut editor, json!({"operation":"redo"})).unwrap();
    assert_eq!(editor.scene().non_penetration.as_ref(), Some(&policy));
    let phase = |name: &str| json!({"operation":"set_non_penetration_phase","phase":name});
    let move_plate = |z: f64| {
        json!({"operation":"set_instance_transform","instance_id":"plate",
        "transform":{"translation_m":[0,0,z],"rotation_xyz_deg":[0,0,0]}})
    };
    edit(&mut editor, phase("locked")).unwrap();
    edit(&mut editor, move_plate(0.001)).unwrap();
    let saved = editor.scene().clone();
    for action in [phase("free"), move_plate(0.00099)] {
        assert_eq!(
            edit(&mut editor, action).unwrap_err().code,
            "NON_PENETRATION"
        );
        assert_eq!(editor.scene(), &saved);
    }
    let oi = json!({"operation":"replace_oi","document":{}});
    assert_eq!(edit(&mut editor, oi).unwrap_err().code, "NON_PORTABLE");
    edit(&mut editor, json!({"operation":"undo"})).unwrap();
    assert_eq!(
        editor.scene().instances[1].transform.translation_m[2],
        0.003
    );
    edit(&mut editor, json!({"operation":"undo"})).unwrap();
    assert_eq!(
        editor.scene().non_penetration.as_ref().unwrap().phase,
        "free"
    );
    edit(&mut editor, json!({"operation":"redo"})).unwrap();
    assert_eq!(
        editor.scene().non_penetration.as_ref().unwrap().phase,
        "locked"
    );
}

#[test]
fn skin_and_local_attachments_require_new_geometry_revisions() {
    let mut scene = mount();
    let policy = scene.non_penetration.as_mut().unwrap();
    policy.rules[0].motion_model = MotionModel::Deforming;
    let surface = &mut policy.surfaces[1];
    surface.features[0].triangles[0][0][2] = -3.;
    rejected(&scene, "NON_PENETRATION_STALE");
    rebind(&mut scene);
    rejected(&scene, "NON_PENETRATION");
    scene.non_penetration.as_mut().unwrap().surfaces[1]
        .local_frame
        .translation_m[2] = 0.004;
    rejected(&scene, "NON_PENETRATION_STALE");
    rebind(&mut scene);
    scene.validate().unwrap();
}

#[test]
fn cad_basis_parent_rotation_reattachment_and_units_are_live() {
    let mut scene = mount();
    let mut parent = scene.instances[0].clone();
    parent.id = "carrier".into();
    parent.transform.rotation_xyz_deg[0] = 90.;
    parent.transform.translation_m[2] = 0.004;
    scene.instances.push(parent);
    scene.instances[1].parent_id = Some("carrier".into());
    scene.instances[1].transform = Transform::default();
    let s = &mut scene.non_penetration.as_mut().unwrap().surfaces[1];
    s.frame = Frame::CadZUp;
    s.units = Units::Metres;
    s.features[0].triangles[0] = [[0.; 3], [0.01, 0., 0.], [0., 0.01, 0.]];
    rebind(&mut scene);
    let report = scene.compile_non_penetration().unwrap().unwrap();
    let gap = report.pairs[0].closest.as_ref().unwrap().gap_mm.unwrap();
    assert!((gap - 3.).abs() < 1e-12);
    scene.instances[2].transform.translation_m[2] = 0.002;
    rejected(&scene, "NON_PENETRATION");
    scene.instances[2].transform.translation_m[2] = 0.004;
    scene.instances[1].parent_id = Some("base".into());
    rejected(&scene, "NON_PENETRATION");
}

fn tetra(offset: f64, size: f64) -> Vec<Triangle> {
    let a = [offset; 3];
    let [b, c, d] = [0, 1, 2].map(|i| {
        let mut p = a;
        p[i] += size;
        p
    });
    vec![[a, c, b], [a, b, d], [a, d, c], [b, c, d]]
}

#[test]
fn solid_interior_and_contained_shell_are_blocked_and_open_solid_is_unresolved() {
    let mut scene = mount();
    scene.instances[1].transform = Transform::default();
    let p = scene.non_penetration.as_mut().unwrap();
    p.phase = "locked".into();
    for (s, faces) in p.surfaces.iter_mut().zip([tetra(0., 50.), tetra(8., 1.)]) {
        s.geometry = Geometry::Solid {};
        s.features[0].triangles = faces;
    }
    rebind(&mut scene);
    let failure = rejected(&scene, "NON_PENETRATION").details.unwrap();
    assert_eq!(failure["reason"], "interior_overlap");
    assert!(failure["gap_mm"].is_null());
    scene.non_penetration.as_mut().unwrap().surfaces[1].features[0]
        .triangles
        .pop();
    rebind(&mut scene);
    rejected(&scene, "NON_PENETRATION_UNRESOLVED");
    scene.non_penetration.as_mut().unwrap().surfaces[1].geometry =
        Geometry::Shell { thickness_mm: 1. };
    rebind(&mut scene);
    rejected(&scene, "NON_PENETRATION");
}

#[test]
fn unresolved_work_never_yields_a_clear_fit() {
    let mut scene = mount();
    for s in &mut scene.non_penetration.as_mut().unwrap().surfaces {
        let faces = &mut s.features[0].triangles;
        faces.resize(3500, faces[0]);
    }
    rebind(&mut scene);
    rejected(&scene, "NON_PENETRATION_UNRESOLVED");
}

#[test]
fn signed_zero_is_portable_but_legacy_oi_cannot_carry_a_native_guard() {
    let mut scene = mount();
    scene.non_penetration.as_mut().unwrap().surfaces[0].features[0].triangles[0][0][0] = -0.;
    scene.validate().unwrap();
    let mut oi: Value =
        serde_json::from_str(include_str!("../../../fixtures/room-table.oi.json")).unwrap();
    oi["non_penetration"] = json!(scene.non_penetration);
    assert_eq!(
        forma_core::oi::import(&oi.to_string(), "flat")
            .unwrap_err()
            .code,
        "NON_PORTABLE"
    );
}

#[test]
fn large_cancelling_offsets_and_excessive_attachment_work_are_unresolved() {
    let mut scene = mount();
    let base = &mut scene.non_penetration.as_mut().unwrap().surfaces[0];
    base.local_frame.translation_m[2] = 1e16;
    for v in &mut base.features[0].triangles[0] {
        v[2] = 3.;
    }
    scene.instances[0].transform.translation_m[2] = -1e16;
    rebind(&mut scene);
    rejected(&scene, "NON_PENETRATION_UNRESOLVED");

    let mut scene = mount();
    for i in 0..70 {
        let mut parent = scene.instances[0].clone();
        parent.id = format!("carrier-{i}");
        scene.instances[0].parent_id = Some(parent.id.clone());
        scene.instances.push(parent);
    }
    let policy = scene.non_penetration.as_mut().unwrap();
    policy.phase = "removed".into();
    let faces = &mut policy.surfaces[0].features[0].triangles;
    faces.resize(10000, faces[0]);
    rebind(&mut scene);
    let error = rejected(&scene, "NON_PENETRATION_UNRESOLVED");
    assert!(error.message.contains("transform budget"));
}

#[test]
fn rounding_combined_thickness_cannot_permit_overlap() {
    for side in [0, 1] {
        let mut scene = mount();
        scene.instances[1].transform.translation_m[2] = 0.001;
        let policy = scene.non_penetration.as_mut().unwrap();
        policy.phase = "locked".into();
        policy.surfaces[side].geometry = Geometry::Shell {
            thickness_mm: 1.0_f64.next_up(),
        };
        rebind(&mut scene);
        let details = rejected(&scene, "NON_PENETRATION").details.unwrap();
        assert!(details["gap_mm"].as_f64().unwrap() < 0.);
    }
}
