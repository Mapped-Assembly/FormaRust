//! Compare continuous verification and motion commits with the frozen M0 controls.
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
    named_pair(["arm", "plate"], meshes, poses, geometry)
}

pub(super) fn mesh_asset(name: &str, triangles: &[Tri]) -> forma_core::AssetReference {
    let hash = Sha256::digest(serde_json::to_vec(triangles).unwrap());
    let size = [0, 1, 2].map(|axis| {
        let values = triangles.iter().flatten().map(|p| p[axis]);
        (values.clone().fold(f64::NEG_INFINITY, f64::max) - values.fold(f64::INFINITY, f64::min))
            / 1000.
    });
    from_value(
        json!({"id":name,"source_digest":format!("sha256:{hash:x}"),"dimensions_xyz_m":size}),
    )
    .unwrap()
}

pub(super) fn named_pair(
    names: [&str; 2],
    meshes: [&[Tri]; 2],
    poses: [Transform; 2],
    geometry: Value,
) -> Scene {
    let mut assets = vec![];
    let mut instances = vec![];
    let surfaces = [0, 1].map(|i| {
        let name = names[i];
        let triangles = meshes[i];
        let asset = mesh_asset(name, triangles);
        let source = asset.source_digest.clone();
        assets.push(asset);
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

pub(super) fn request(scene: &Scene, id: &str, end: Transform) -> SweepRequest {
    from_value(
        json!({"scene_revision":scene.revision, "interpolation":"linear_xyz",
        "frames":[{"id":id,"end":end}]}),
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
        let request = request(&scene, "arm", angle(30.));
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

fn at_z(z: f64) -> Transform {
    Transform {
        translation_m: [0., 0., z],
        ..Transform::default()
    }
}

// Impose a translation on two real faces. The saved gait and the uncorrected
// suit remain negative controls. Only the displaced starting pose is valid.
fn approach(
    pilot: usize,
    mode: &str,
    expected: [[usize; 2]; 2],
    moving: &str,
) -> (Scene, SweepRequest) {
    let rig = &inputs().rigs[pilot];
    let case = inputs().cases[pilot]
        .iter()
        .find(|case| case.mode == mode)
        .unwrap();
    assert_eq!([case.a, case.b], expected);
    let mesh = rig.mesh(&pose(&rig.joints, pilot, &case.mode, case.phase));
    let faces = [case.a, case.b].map(|[unit, id]| {
        mesh[unit]
            .iter()
            .find(|f| f.id == [unit, 0, id])
            .unwrap()
            .tri
    });
    verify_hit(faces, case);
    let [arm, plate] = faces.map(|tri| tri.map(|p| p.map(|x| x * 100.)));
    let scene = pair(
        [&[arm], &[plate]],
        ["arm", "plate"].map(|id| at_z(if id == moving { -0.2 } else { 0. })),
        json!({"kind":"shell","thickness_mm":1.}),
    );
    let request = request(&scene, moving, at_z(0.2));
    (scene, request)
}

#[test]
fn imposed_translation_of_pilot_01_faces_blocks_before_the_saved_crossing() {
    let (scene, request) = approach(0, "run", [[9, 151], [2, 898]], "arm");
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

fn stop_before_crossing(scene: &mut Scene, command: &SweepRequest) {
    let initial = scene.clone();
    let preview = scene.preview_motion(command).unwrap();
    assert_eq!(*scene, initial);
    let [lo, hi] = blocked(&json!(preview.sweep));
    assert!(hi < 0.5);
    assert!(0. < preview.accepted_fraction && preview.accepted_fraction <= lo);
    let mut expected = initial
        .sample_sweep(command, preview.accepted_fraction)
        .unwrap();
    expected.revision += 1;
    let committed = scene.advance_motion(command).unwrap();
    assert_eq!(json!(committed), json!(preview));
    assert_eq!(committed.resulting_revision, expected.revision);
    assert_eq!(*scene, expected);
    scene.validate().unwrap();
}

#[test]
fn pilot_01_forearm_holds_until_the_chest_plate_withdraws_then_reaches_its_target() {
    let (mut scene, mut reach) = approach(0, "run", [[9, 151], [2, 898]], "arm");
    stop_before_crossing(&mut scene, &reach);
    let held = scene.clone();
    assert_eq!(
        scene.advance_motion(&reach).unwrap_err().code,
        "NON_PENETRATION_STALE"
    );
    reach.scene_revision = held.revision;
    let retry = scene.advance_motion(&reach).unwrap();
    assert_eq!(retry.accepted_fraction, 0.);
    assert_eq!(scene, held);

    // Withdraw the obstacle through the same verifier, keeping the stopped
    // forearm in place. Reissue its original destination in the live scene.
    let withdraw = request(&scene, "plate", at_z(0.4));
    assert!(scene.advance_motion(&withdraw).unwrap().sweep.path_verified);
    assert_eq!(scene.instances[0], held.instances[0]);
    assert_eq!(scene.instances[1].transform, at_z(0.4));
    reach.scene_revision = scene.revision;
    let resumed = scene.advance_motion(&reach).unwrap();
    assert!(resumed.sweep.path_verified);
    assert_eq!(resumed.accepted_fraction, 1.);
    assert_eq!(scene.instances[0].transform, reach.frames[0].end);
    assert_eq!(scene.instances[1].transform, at_z(0.4));
    assert_eq!(scene.revision, held.revision + 2);
    scene.validate().unwrap();
}

#[test]
fn pilot_02_rear_plate_stops_at_the_forearm_and_can_reverse() {
    let (mut scene, drive) = approach(1, "walk", [[9, 88], [1, 172]], "plate");
    let initial = scene.clone();
    stop_before_crossing(&mut scene, &drive);
    let reverse = request(&scene, "plate", initial.instances[1].transform.clone());
    let retreat = scene.advance_motion(&reverse).unwrap();
    assert!(retreat.sweep.path_verified);
    assert_eq!(retreat.accepted_fraction, 1.);
    assert_eq!(scene.instances, initial.instances);
    assert_eq!(scene.revision, initial.revision + 2);
}

// Share the two imposed crossings with the native and offline replay runners.
// Only export the starting inputs, after verifying each stop and withdrawal.
#[test]
fn replay_inputs() {
    let out = std::env::var_os("AEGIS363_REPLAY_OUT").map(std::path::PathBuf::from);
    for (name, (mut scene, mut drive), obstacle) in [
        (
            "pilot-01.json",
            approach(0, "run", [[9, 151], [2, 898]], "arm"),
            "plate",
        ),
        (
            "pilot-02.json",
            approach(1, "walk", [[9, 88], [1, 172]], "plate"),
            "arm",
        ),
    ] {
        let source = json!({"scene":scene, "request":drive});
        stop_before_crossing(&mut scene, &drive);
        let moving = scene
            .instances
            .iter()
            .position(|i| i.id == drive.frames[0].id)
            .unwrap();
        let held = scene.instances[moving].clone();
        let withdraw = request(&scene, obstacle, at_z(0.4));
        assert!(
            scene.advance_motion(&withdraw).unwrap().sweep.path_verified,
            "{name}"
        );
        assert_eq!(scene.instances[moving], held);
        drive.scene_revision = scene.revision;
        assert!(
            scene.advance_motion(&drive).unwrap().sweep.path_verified,
            "{name}"
        );
        assert_eq!(scene.instances[moving].transform, drive.frames[0].end);
        scene.validate().unwrap();
        if let Some(dir) = &out {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(name), serde_json::to_vec(&source).unwrap()).unwrap();
        }
    }
}
