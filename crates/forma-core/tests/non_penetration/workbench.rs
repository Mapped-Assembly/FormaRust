//! Real Workbench plate edits must rebuild the selected physical mesh before
//! publication. Both instances start on the same asset pin.
use forma_core::{workbench::instance_asset::prepare, Scene, Transform};
use serde_json::{json, Value};

// Deliberately invisible at the STL preview's f32 precision.
const WIDTH: f64 = 10. + 1. / 8_388_608.;

fn profile(width: f64) -> Value {
    json!({"id":1,"feature":{"kind":"rectangle","x":0,"y":0,"width":width,"height":6}})
}

fn fixture() -> (Scene, String) {
    let design = json!({"version":1,"motion":"inspection","nodes":[profile(WIDTH),
        {"id":7,"feature":{"kind":"extrude","profile":1,"height":4},"pose":{"z":-2}}
    ]})
    .to_string();
    let compile = |id: &str| -> Value {
        let request = json!({"op":"compile","asset_id":"plate","design":design,
            "binding":{"instance_id":id,"surface_id":format!("{id}-solid")}});
        serde_json::from_str(&prepare(&request.to_string()).unwrap()).unwrap()
    };
    let (a, b) = (compile("left"), compile("right"));
    let scene = Scene::from_json(&json!({
        "schema_version":"0.3.0","id":"plate-pair","revision":0,
        "coordinates":{"units":"m","up_axis":"Y","handedness":"right"},
        "room_width_depth_height_m":[1.,1.,1.],"regions":[], "assets":[a["asset"]],
        "instances":[
            {"id":"left","name":"Left","asset_id":"plate","asset_version":1,
                "visible":true,"transform":Transform::default()},
            {"id":"right","name":"Right","asset_id":"plate","asset_version":1,
                "visible":true,"transform":{"translation_m":[0.016,0.,0.],"rotation_xyz_deg":[0.,0.,0.]}}
        ],
        "non_penetration":{"phase":"installed","phases":["installed"],
            "surfaces":[a["surface"],b["surface"]],
            "rules":[{"id":"clearance","a":a["selector"],"b":b["selector"],"required_gap_mm":2.,
                "active_phases":["installed"],"motion_model":"rigid","response":"block","contacts":[]}]}
    }).to_string()).unwrap();
    (scene, a["design"].as_str().unwrap().to_owned())
}

fn replace(scene: &Scene, design: &str, width: f64) -> Result<Scene, String> {
    let edit = json!({"op":"replace","scene":scene,"expected_revision":0,"instance_id":"left",
        "base":{"asset_id":"plate","version":1},"design":design,"node":profile(width)});
    let output: Value = serde_json::from_str(&prepare(&edit.to_string())?).unwrap();
    Ok(Scene::from_json(&output["scene"].to_string()).unwrap())
}

#[test]
fn scoped_rebuild_checks_interference_and_clearance_before_returning_a_scene() {
    let (scene, design) = fixture();
    let before = scene.non_penetration.as_ref().unwrap();
    let original = &before.surfaces[0].features[0];
    assert_eq!(original.id, "7");
    assert_eq!(original.triangles.len(), 12);
    assert!(original
        .triangles
        .iter()
        .flatten()
        .all(|p| p[0].abs() == WIDTH / 2.));
    for (width, reason) in [(24., "interior_overlap"), (20., "insufficient_gap")] {
        let error = replace(&scene, &design, width).unwrap_err();
        assert!(
            error.starts_with("NON_PENETRATION at clearance") && error.contains(reason),
            "{error}"
        );
    }
    let next = replace(&scene, &design, 14.).unwrap();
    assert_eq!(next.revision, 1);
    assert_eq!(next.instances[1], scene.instances[1]);
    let after = next.non_penetration.as_ref().unwrap();
    assert_eq!(after.surfaces[1], before.surfaces[1]);
    assert_eq!(after.rules[0].b, before.rules[0].b);
    let rebound = &after.surfaces[0];
    assert_eq!(rebound.asset_version, Some(2));
    assert_ne!(rebound.features[0], *original);
    assert_eq!(after.rules[0].a.revision, rebound.revision());
    let fit = next.compile_non_penetration().unwrap().unwrap();
    let gap = fit.pairs[0].closest.as_ref().unwrap().gap_mm.unwrap();
    assert!((gap - (16. - 7. - WIDTH / 2.)).abs() < 1e-10);
}

#[test]
fn custom_surface_or_attachment_requires_an_explicit_rebind() {
    let (base, design) = fixture();
    for shifted in [false, true] {
        let mut scene = base.clone();
        let policy = scene.non_penetration.as_mut().unwrap();
        let selected = &mut policy.surfaces[0];
        if shifted {
            selected.local_frame.translation_m[1] = 0.001;
        } else {
            for p in selected.features[0].triangles.iter_mut().flatten() {
                p[0] *= 0.5;
            }
        }
        policy.rules[0].a.revision = selected.revision();
        scene.validate().unwrap();
        let error = replace(&scene, &design, 14.).unwrap_err();
        assert!(error.starts_with("NON_PENETRATION_STALE"), "{error}");
    }
}

#[test]
fn older_plate_branches_after_the_latest_registered_version() {
    let (scene, design) = fixture();
    let mut next = replace(&scene, &design, 14.).unwrap();
    let branch = |scene: &Scene| {
        let edit = json!({"op":"replace","scene":scene,"expected_revision":scene.revision,
            "instance_id":"right","base":{"asset_id":"plate","version":1},
            "design":design,"node":profile(12.)});
        prepare(&edit.to_string()).map(|raw| serde_json::from_str::<Value>(&raw).unwrap())
    };
    let mut other = next.assets[0].clone();
    other.id = "other".into();
    other.filesystem_version = Some(12);
    other.manifest_path = Some("assets/other/v12/manifest.json".into());
    next.assets.push(other);
    let result = branch(&next).unwrap();
    let third = Scene::from_json(&result["scene"].to_string()).unwrap();
    assert_eq!(third.instances[0], next.instances[0]);
    assert_eq!(third.instances[1].asset_version, Some(3));
    assert_eq!(third.assets[..next.assets.len()], next.assets);
    assert_eq!(
        third.non_penetration.unwrap().surfaces[1].asset_version,
        Some(3)
    );
    let mut unused = next.assets[1].clone();
    unused.filesystem_version = Some(7);
    unused.manifest_path = Some("assets/plate/v7/manifest.json".into());
    next.assets.insert(0, unused);
    assert_eq!(branch(&next).unwrap()["asset"]["filesystem_version"], 8);
    next.assets[0].filesystem_version = Some(u64::MAX);
    next.assets[0].manifest_path = Some(format!("assets/plate/v{}/manifest.json", u64::MAX));
    assert_eq!(branch(&next).unwrap_err(), "Version overflow");
}
