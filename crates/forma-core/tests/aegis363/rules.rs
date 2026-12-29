//! M1 binds fresh M0 samples to the public Scene validator. Each snapshot is
//! independent. A translated obstacle is a static control, never a suit refit.
use super::{fixture::inputs, geometry::Face, pose::pose, verify_hit};
use forma_core::{non_penetration::Surface, Scene, Transform};
use serde_json::{from_value, json};

const SOURCE: &str = "sha256:8797dd3845e63c187e7933dc7d97f8808c788764cb8c6149cae88e4681f41448";

fn check_pair(names: [&str; 2], faces: [&[Face]; 2], deforming: bool) {
    let mut assets = Vec::new();
    let mut instances = Vec::new();
    let surfaces = [0, 1].map(|i| {
        let name = names[i];
        let asset = format!("{name}-mesh");
        // Preserve the pilot frame for both instances. The posed M0 vertices
        // are in dm. Scene placements are metres, surface samples are mm.
        let triangles: Vec<_> = faces[i]
            .iter()
            .map(|f| f.tri.map(|p| p.map(|x| x * 100.)))
            .collect();
        let dimensions = [0, 1, 2].map(|axis| {
            let values = triangles.iter().flatten().map(|p| p[axis]);
            let hi = values.clone().fold(f64::NEG_INFINITY, f64::max);
            let lo = values.fold(f64::INFINITY, f64::min);
            (hi - lo) / 1000.
        });
        assets.push(json!({"id":asset, "source_digest":SOURCE, "dimensions_xyz_m":dimensions}));
        instances.push(json!({"id":name, "name":name, "asset_id":asset,
            "transform":Transform::default(), "visible": !(deforming && i == 0)}));
        // Nominal 1 mm test shell around each original triangle surface.
        from_value::<Surface>(json!({
            "id":format!("{name}-surface"), "instance_id":name, "asset_id":asset,
            "source_digest":SOURCE, "units":"mm", "frame":"instance_y_up",
            "geometry":{"kind":"shell","thickness_mm":1.0},
            "features":[{"id":name, "triangles":triangles}]
        }))
        .unwrap()
    });
    let [a, b] = surfaces
        .each_ref()
        .map(|s| json!({"surface_id":s.id,"revision":s.revision()}));
    let rule = format!("{}-against-{}", names[0], names[1]);
    let model = if deforming { "deforming" } else { "rigid" };
    let mut scene = Scene::from_json(
        &json!({
            "schema_version":"0.3.0", "id":"fit", "revision":0,
            "coordinates":{"units":"m","up_axis":"Y","handedness":"right"},
            "room_width_depth_height_m":[8,8,4], "assets":assets,"instances":instances,"regions":[]
        })
        .to_string(),
    )
    .unwrap();
    scene.non_penetration = Some(from_value(json!({
        "phase":"installed", "phases":["installed"], "surfaces":surfaces,
        "rules":[{"id":rule,"a":a,"b":b,"required_gap_mm":2.0,
            "active_phases":["installed"], "motion_model":model, "response":"block","contacts":[]}]
    })).unwrap());

    let error = scene
        .validate()
        .expect_err("source crossing must reject this fit");
    assert_eq!(error.code, "NON_PENETRATION", "{rule}: {error:?}");
    let details = error.details.as_ref().unwrap();
    assert_eq!(details["rule_id"], rule);
    assert_eq!(details["a_feature"], names[0]);
    assert_eq!(details["b_feature"], names[1]);

    // Same geometry, bindings and rule. Only the obstacle placement changes.
    scene.instances[1].transform.translation_m[2] = 2.;
    scene.validate().unwrap();
    if faces.iter().all(|part| part.len() == 1) {
        // The two original triangle surfaces actually cross. A near miss that
        // only violates the requested gap or shell thickness is insufficient.
        super::near(
            from_value(details["point_a_mm"].clone()).unwrap(),
            from_value(details["point_b_mm"].clone()).unwrap(),
        );
        // A previously clear snapshot cannot cache approval across a refit.
        let mut reopened = Scene::from_json(&scene.to_json().unwrap()).unwrap();
        reopened.instances[1].transform = Transform::default();
        assert_eq!(reopened.validate().unwrap_err(), error);
    }
}

#[test]
fn original_stand_rejects_both_complete_shoulders_against_the_complete_chest() {
    for (pilot, rig) in inputs().rigs.iter().enumerate() {
        let frames = pose(&rig.joints, pilot, "stand", 0.08);
        let mesh = rig.mesh(&frames);
        assert_eq!(mesh[2].len(), 1944);
        for (unit, name) in [(8, "shoulder-positive-x"), (14, "shoulder-negative-x")] {
            // All physical child streams, with no degeneracy filter.
            assert_eq!(mesh[unit].len(), 1408);
            check_pair([name, "chest"], [&mesh[unit], &mesh[2]], false);
        }
    }
}

#[test]
fn isolated_source_faces_reject_all_five_crossings_including_hidden_hand_skin() {
    let input = inputs();
    for (pilot, rig) in input.rigs.iter().enumerate() {
        let skin = (pilot == 1).then_some(&input.skin);
        for case in input.cases[pilot].iter().chain(skin) {
            let frames = pose(&rig.joints, pilot, &case.mode, case.phase);
            let mesh = rig.mesh(&frames);
            // Isolate the reported faces. A different interfering pair must
            // not mask a regression on the selected crossing.
            let pair = [case.a, case.b].map(|[unit, index]| {
                mesh[unit]
                    .iter()
                    .find(|f| f.id == [unit, 0, index])
                    .unwrap()
            });
            verify_hit(pair.map(|f| f.tri), case);
            let names = [case.a, case.b].map(|[unit, index]| format!("unit-{unit}-face-{index}"));
            let faces = pair.map(std::slice::from_ref);
            check_pair([&names[0], &names[1]], faces, case.a[0] == 17);
            if pilot == 0 && case.mode == "run" {
                check_pair(["panel", "guide"], faces, false);
            }
        }
    }
}
