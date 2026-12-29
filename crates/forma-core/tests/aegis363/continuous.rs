//! Compare M2's generic mesh sweep with the independent M0 controls.
use super::{
    fixture::inputs,
    geometry::{sub, Tri, V},
    near,
    pose::pose,
    sweep::{box_mesh, evaluate, gap_mm, REQUIRED_MM},
    verify_hit,
};
use forma_core::{
    non_penetration::{sweep::SweepRequest, Surface},
    Scene, Transform,
};
use serde_json::{from_value, json, Value};
use sha2::{Digest, Sha256};

fn pair(meshes: [&[Tri]; 2], poses: [Transform; 2], geometry: Value) -> Scene {
    let mut assets = vec![];
    let mut instances = vec![];
    let surfaces = [0, 1].map(|i| {
        let name = ["arm", "plate"][i];
        let triangles = meshes[i];
        let hash = Sha256::digest(serde_json::to_vec(triangles).unwrap());
        let source = format!("sha256:{hash:x}");
        let size = [0, 1, 2].map(|axis| {
            let values = triangles.iter().flatten().map(|p| p[axis]);
            (values.clone().fold(f64::NEG_INFINITY, f64::max)
                - values.fold(f64::INFINITY, f64::min))
                / 1000.
        });
        assets.push(json!({"id":name, "source_digest":source, "dimensions_xyz_m":size}));
        instances.push(json!({"id":name, "asset_id":name, "name":name,
            "transform":poses[i], "visible":true}));
        from_value::<Surface>(json!({
            "id":name, "instance_id":name, "asset_id":name, "source_digest":source,
            "units":"mm", "frame":"instance_y_up", "geometry":geometry,
            "features":[{"id":name,"triangles":triangles}]
        }))
        .unwrap()
    });
    let [a, b] = surfaces
        .each_ref()
        .map(|s| json!({"surface_id":s.id,"revision":s.revision()}));
    Scene::from_json(&json!({
        "schema_version":"0.3.0", "id":"sweep", "revision":1,
        "coordinates":{"units":"m","up_axis":"Y","handedness":"right"},
        "room_width_depth_height_m":[4,4,4], "assets":assets, "instances":instances, "regions":[],
        "non_penetration":{"phase":"test", "phases":["test"], "surfaces":surfaces,
            "rules":[{"id":"clearance","a":a,"b":b,"required_gap_mm":REQUIRED_MM,
                "active_phases":["test"],"motion_model":"rigid","response":"block","contacts":[]}]}
    }).to_string()).unwrap()
}

fn request(scene: &Scene, end: Transform) -> SweepRequest {
    from_value(
        json!({"scene_revision":scene.revision, "interpolation":"linear_xyz",
        "frames":[{"id":"arm","end":end}]}),
    )
    .unwrap()
}

fn blocked(report: &Value) -> [f64; 2] {
    assert_eq!(report["decision"], "blocked", "{report}");
    assert_eq!(report["path_verified"], false);
    assert_eq!(report["rule_id"], "clearance");
    assert_eq!(report["witness"]["a_feature"], "arm");
    assert_eq!(report["witness"]["b_feature"], "plate");
    let [lo, hi]: [f64; 2] = from_value(report["bracket"].clone()).unwrap();
    assert!(0. < lo && lo < hi && hi - lo <= 1e-5);
    assert_eq!(report["safe_fraction"], lo);
    [lo, hi]
}

fn on_box(p: V, lower: V, upper: V) {
    let mut on_face = false;
    for i in 0..3 {
        assert!(p[i] >= lower[i] - 1e-8 && p[i] <= upper[i] + 1e-8);
        on_face |= (p[i] - lower[i]).abs() < 1e-8 || (p[i] - upper[i]).abs() < 1e-8;
    }
    assert!(on_face, "interior witness {p:?}");
}

#[test]
fn rotating_box_matches_the_viewer_and_independent_first_limit() {
    let arm = box_mesh([0., -20., -15.], [300., 20., 15.]);
    let plate = box_mesh([295., -200., -40.], [305., 200., 40.]);
    let angle = |z| Transform {
        rotation_xyz_deg: [0., 0., z],
        ..Transform::default()
    };
    for shift in [0., 7.5, 15.] {
        let obstacle = Transform {
            translation_m: [shift / 1000., 0., 0.],
            ..Transform::default()
        };
        let scene = pair(
            [&arm, &plate],
            [angle(-30.), obstacle],
            json!({"kind":"solid"}),
        );
        let request = request(&scene, angle(30.));
        let oracle = evaluate(shift);

        // One full motion request. Neither end collides, and with +7.5 mm
        // even the midpoint is clear while the two interior minima fail.
        let report = json!(scene.verify_sweep(&request).unwrap());
        for u in [0., 0.25, oracle.first_minimum_u, 0.5, 0.75, 1.] {
            let sample = scene.sample_sweep(&request, u).unwrap();
            let actual = &sample.instances[0].transform;
            // The offline viewer rotates in XY by (u - 1/2)π/3.
            let theta = (u - 0.5) * std::f64::consts::FRAC_PI_3;
            near(actual.rotation_xyz_deg, [0., 0., theta.to_degrees()]);
            assert_eq!(actual.translation_m, [0.; 3]);
            assert_eq!(sample.instances[1], scene.instances[1]);
            if shift == 15. {
                let y = if theta > 0. { -20. } else { 20. };
                let world = sample.world_point("arm", [0.3, y / 1000., 0.015]).unwrap();
                let (s, c) = theta.sin_cos();
                near(
                    world.map(|v| v * 1000.),
                    [300. * c - y * s, 300. * s + y * c, 15.],
                );
            }
        }
        if let Some(root) = oracle.first_limit_u {
            let [lo, hi] = blocked(&report);
            // M0's analytic first root bounds every instant of the accepted prefix.
            assert!(lo <= root && root <= hi, "{report}");
            assert!(gap_mm(lo, shift) >= REQUIRED_MM && gap_mm(hi, shift) < REQUIRED_MM);
            let [a, b]: [V; 2] = ["point_a_mm", "point_b_mm"]
                .map(|key| from_value(report["witness"][key].clone()).unwrap());
            let distance = sub(a, b).map(|d| d * d).iter().sum::<f64>().sqrt();
            assert!(distance < REQUIRED_MM && distance + 1e-8 >= gap_mm(hi, shift));
            // Undo the viewer transforms at the violating end of the bracket.
            // Both reported points must actually lie on their source boxes.
            let (s, c) = (-30. + 60. * hi).to_radians().sin_cos();
            let local = [a[0] * c + a[1] * s, a[1] * c - a[0] * s, a[2]];
            on_box(local, [0., -20., -15.], [300., 20., 15.]);
            on_box(
                sub(b, [shift, 0., 0.]),
                [295., -200., -40.],
                [305., 200., 40.],
            );
        } else {
            assert_eq!(report["decision"], "verified", "{report}");
            assert_eq!(report["path_verified"], true);
            assert_eq!(report["safe_fraction"], 1.);
            assert!(report["bracket"].is_null());
            assert!(oracle.minimum_mm > REQUIRED_MM);
        }
    }
}

#[test]
fn imposed_translation_of_pilot_01_faces_blocks_before_the_saved_crossing() {
    // This imposed translation tests the production sweep on real geometry.
    // It neither reconstructs the original gait nor approves the failed suit.
    let rig = &inputs().rigs[0];
    let case = inputs().cases[0]
        .iter()
        .find(|case| case.mode == "run")
        .unwrap();
    assert_eq!((case.a, case.b), ([9, 151], [2, 898]));
    let mesh = rig.mesh(&pose(&rig.joints, 0, &case.mode, case.phase));
    let faces = [case.a, case.b].map(|[unit, id]| {
        mesh[unit]
            .iter()
            .find(|f| f.id == [unit, 0, id])
            .unwrap()
            .tri
    });
    verify_hit(faces, case);
    let [arm, chest] = faces.map(|tri| tri.map(|p| p.map(|x| x * 100.)));
    let offset = |z| Transform {
        translation_m: [0., 0., z],
        ..Transform::default()
    };
    let scene = pair(
        [&[arm], &[chest]],
        [offset(-0.2), offset(0.)],
        json!({"kind":"shell","thickness_mm":1.}),
    );
    let request = request(&scene, offset(0.2));
    let report = json!(scene.verify_sweep(&request).unwrap());
    let [lo, hi] = blocked(&report);
    assert!(hi < 0.5);
    for u in [0., lo, 1.] {
        scene.sample_sweep(&request, u).unwrap().validate().unwrap();
    }
    for u in [hi, 0.5] {
        let error = scene
            .sample_sweep(&request, u)
            .unwrap()
            .validate()
            .unwrap_err();
        assert_eq!(error.code, "NON_PENETRATION");
    }
}
