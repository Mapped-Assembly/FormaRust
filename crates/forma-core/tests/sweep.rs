//! #363. Exercise the public sweep contract independently of the Aegis controls.
use forma_core::{
    non_penetration::{sweep::SweepRequest, Frame, Geometry, MotionModel, Surface, Units},
    Scene, Transform,
};
use serde_json::{from_value, json, Value};

fn mount() -> Scene {
    let mut scene =
        Scene::from_json(include_str!("../../../fixtures/non-penetration/mount.json")).unwrap();
    scene.instances[1].transform.translation_m[2] = 0.006;
    scene
}

fn travel(scene: &Scene, z_mm: f64) -> Value {
    let end = Transform {
        translation_m: [0., 0., z_mm / 1000.],
        ..Transform::default()
    };
    json!({"scene_revision":scene.revision,"interpolation":"linear_xyz",
        "frames":[{"id":"plate","end":end}]})
}

fn sweep(scene: &Scene, input: Value, expected: &str) -> Value {
    let before = scene.clone();
    let req: SweepRequest = from_value(input).unwrap();
    let report = json!(scene.verify_sweep(&req).unwrap());
    assert_eq!(scene, &before);
    assert_eq!(report["decision"], expected, "{report}");
    assert_eq!(report["path_verified"], expected == "verified");
    if expected == "verified" {
        assert_eq!(report["safe_fraction"], 1.);
    } else {
        assert!((0.0..1.0).contains(&report["safe_fraction"].as_f64().unwrap()));
    }
    report
}

fn first_limit(report: &Value, expected: f64) {
    let [lo, hi]: [f64; 2] = from_value(report["bracket"].clone()).unwrap();
    assert!(
        lo <= expected && expected <= hi && hi - lo <= 1e-5,
        "{report}"
    );
    assert_eq!(report["safe_fraction"], lo);
}

fn deformation(start: &Surface, end: &Surface) -> Value {
    json!({"surface_id":start.id,"start_revision":start.revision(),
        "end_revision":end.revision(),"features":end.features})
}

fn stretch(s: &Surface, z_mm: f64) -> Value {
    // Stretch each triangle in its plane as its whole surface moves along Z.
    let mut end = s.clone();
    let face = &mut end.features[0].triangles[0];
    face[1][0] += 2.;
    face[2][1] -= 1.;
    for p in face {
        p[2] += z_mm;
    }
    deformation(s, &end)
}

fn skins(scene: &mut Scene, base: f64, plate: f64) -> Value {
    let policy = scene.non_penetration.as_mut().unwrap();
    policy.rules[0].motion_model = MotionModel::Deforming;
    json!({"scene_revision":scene.revision,"interpolation":"linear_xyz","frames":[],
        "deformations":[stretch(&policy.surfaces[0],base),stretch(&policy.surfaces[1],plate)]})
}

#[test]
fn inspection_applies_skin_basis_attachment_and_parent_even_when_hidden() {
    let mut scene = mount();
    let mut parent = scene.instances[0].clone();
    parent.id = "carrier".into();
    scene.instances.push(parent);
    scene.instances[1].parent_id = Some("carrier".into());
    scene.instances[1].visible = false;
    let policy = scene.non_penetration.as_mut().unwrap();
    let plate = &mut policy.surfaces[1];
    plate.local_frame.translation_m[0] = 0.001;
    plate.frame = Frame::CadZUp;
    plate.units = Units::Metres;
    let face = [[0.; 3], [0.010, 0., 0.], [0., 0., 0.010]];
    plate.features[0].triangles = vec![face, face.map(|[x, y, z]| [x + 0.020, y, z])];
    let mut other = plate.features[0].clone();
    other.id = "alpha".into();
    other.triangles = vec![face.map(|[x, y, z]| [x, y, z + 0.025])];
    plate.features.push(other);
    policy.rules[0].b.revision = plate.revision();
    policy.rules[0].motion_model = MotionModel::Deforming;
    let mut end = plate.clone();
    end.features[0].triangles[0][1][0] = 0.018;
    let request: SweepRequest = from_value(json!({
        "scene_revision": scene.revision, "interpolation":"linear_xyz",
        "frames":[{"id":"carrier","end":{"translation_m":[0,0,0],"rotation_xyz_deg":[0,0,360]}}],
        "deformations":[deformation(plate, &end)]
    }))
    .unwrap();
    policy.surfaces.reverse();
    let before = scene.clone();
    let meshes = scene.inspection_meshes(&request, 0.25).unwrap();
    assert_eq!(scene, before);
    assert_eq!(meshes.len(), 2);
    assert_eq!(meshes[0].id, "plate-shell");
    assert_eq!(meshes[0].instance_id, "plate");
    let features = &meshes[0].features;
    assert_eq!(features[0].id, "pad");
    assert_eq!(features[1].id, "alpha");
    // The stretching tip reaches 12 mm locally. Its 1 mm attachment is
    // applied before the quarter turn around the carrier's Z axis.
    for (point, expected) in [
        (features[0].triangles[0][1], [0., 13., 6.]),
        (features[0].triangles[1][0], [0., 21., 6.]),
        (features[1].triangles[0][0], [-25., 1., 6.]),
    ] {
        for i in 0..3 {
            assert!((point[i] - expected[i]).abs() < 1e-10, "{point:?}");
        }
    }
}

#[test]
fn inspection_can_show_a_blocked_witness_without_publishing_it() {
    let mut scene = mount();
    let rule = &mut scene.non_penetration.as_mut().unwrap().rules[0];
    std::mem::swap(&mut rule.a, &mut rule.b);
    for contact in &mut rule.contacts {
        std::mem::swap(&mut contact.a_feature, &mut contact.b_feature);
    }
    let before = scene.clone();
    let request = from_value(travel(&scene, -6.)).unwrap();
    let report = scene.verify_sweep(&request).unwrap();
    let hit = report.bracket.unwrap()[1];
    let witness = report.witness.unwrap();
    let meshes = scene.inspection_meshes(&request, hit).unwrap();
    assert_eq!(meshes[1].features[0].id, witness.a_feature);
    assert_eq!(meshes[0].features[0].id, witness.b_feature);
    assert_eq!(
        meshes[1].features[0].triangles[witness.a_triangle][0][2],
        witness.point_a_mm[2]
    );
    assert_eq!(
        meshes[0].features[0].triangles[witness.b_triangle][0][2],
        witness.point_b_mm[2]
    );
    assert!(scene
        .sample_sweep(&request, hit)
        .unwrap()
        .validate()
        .is_err());
    assert_eq!(scene, before);
}

#[test]
fn two_deforming_surfaces_cross_before_a_clear_midpoint() {
    let mut scene = mount();
    scene.instances[1].visible = false;
    let input = skins(&mut scene, 14., -16.);
    let req = from_value(input.clone()).unwrap();
    let report = sweep(&scene, input, "blocked");
    // The matching XY projections overlap at every u. Exact signed plane
    // separation is 6 - 30u mm. Subtract two 0.5 mm radii for the free gap.
    first_limit(&report, (6. - 1. - 2.) / 30.);
    for u in [0., 0.2, 0.5, 1.] {
        let sample = scene.sample_sweep(&req, u).unwrap();
        let p = sample.non_penetration.as_ref().unwrap();
        for (s, dz) in p.surfaces.iter().zip([14., -16.]) {
            let v = s.features[0].triangles[0][1];
            assert!((v[0] - (10. + 2. * u)).abs() < 1e-10);
            assert!((v[2] - dz * u).abs() < 1e-10);
        }
        if u == 0.2 {
            assert_eq!(sample.validate().unwrap_err().code, "NON_PENETRATION");
        } else {
            sample.validate().unwrap();
        }
    }
    // A common drift and a smaller relative stretch leave at least 4 mm
    // of occupied gap throughout the interval, even with overlapping swept bounds.
    let clear = skins(&mut scene, 14., 13.);
    let verified = sweep(&scene, clear, "verified");
    assert_eq!(verified["stats"]["candidates"], 1);
    assert!(verified["stats"]["replay_checks"].as_u64().unwrap() > 0);
}

#[test]
fn shortened_skin_motion_repins_only_the_verified_shape() {
    let mut scene = mount();
    let motion: SweepRequest = from_value(skins(&mut scene, 14., -16.)).unwrap();
    let before = scene.clone();
    let result = scene.advance_motion(&motion).unwrap();
    assert!(result.recheck.unwrap().path_verified);
    assert!((0.1 - 1e-5..=0.1).contains(&result.accepted_fraction));
    let mut expected = before
        .sample_sweep(&motion, result.accepted_fraction)
        .unwrap();
    expected.revision += 1;
    assert_eq!(scene, expected);
    let policy = scene.non_penetration.as_ref().unwrap();
    for (surface, target) in policy.surfaces.iter().zip(&motion.deformations) {
        assert_ne!(surface.revision(), target.start_revision);
        assert_ne!(surface.revision(), target.end_revision);
    }
    scene.validate().unwrap();
    let mut stale = motion;
    stale.scene_revision = scene.revision;
    assert_eq!(
        scene.advance_motion(&stale).unwrap_err().code,
        "NON_PENETRATION_STALE"
    );
    assert_eq!(scene, expected);
}

#[test]
fn unwrapped_parent_turn_cannot_collapse_to_the_same_endpoint() {
    let mut scene = mount();
    let mut carrier = scene.instances[0].clone();
    carrier.id = "carrier".into();
    scene.instances.push(carrier);
    scene.instances[1].parent_id = Some("carrier".into());
    let end = Transform {
        rotation_xyz_deg: [0., 360., 0.],
        ..Transform::default()
    };
    let input = json!({"scene_revision":scene.revision,"interpolation":"linear_xyz",
        "frames":[{"id":"carrier","end":end}]});
    let req = from_value(input.clone()).unwrap();
    for u in [0., 0.5, 1.] {
        scene.sample_sweep(&req, u).unwrap().validate().unwrap();
    }
    // At a quarter turn the plate origin reaches [6,0,0] mm on the seat.
    let quarter = scene.sample_sweep(&req, 0.25).unwrap();
    assert_eq!(quarter.instances[2].transform.rotation_xyz_deg[1], 90.);
    assert_eq!(quarter.validate().unwrap_err().code, "NON_PENETRATION");
    let report = sweep(&scene, input, "blocked");
    assert!(report["bracket"][1].as_f64().unwrap() < 0.25);
}

#[test]
fn active_phase_changes_clearance_without_waiving_overlap() {
    let mut scene = mount();
    let approach = travel(&scene, 1.5);
    let free = sweep(&scene, approach.clone(), "blocked");
    first_limit(&free, (6. - 3.) / (6. - 1.5));
    scene.non_penetration.as_mut().unwrap().phase = "locked".into();
    sweep(&scene, approach, "verified");
    let crossing = sweep(&scene, travel(&scene, -6.), "blocked");
    first_limit(&crossing, (6. - 1.) / 12.);
}

#[test]
fn both_error_sources_count_on_both_surfaces() {
    let scene = mount();
    let surfaces = &scene.non_penetration.as_ref().unwrap().surfaces;
    let errors: Vec<_> = surfaces
        .iter()
        .map(|s| {
            json!({"surface_id":s.id,"revision":s.revision(),
            "tessellation_mm":0.1,"distance_field_mm":0.2})
        })
        .collect();
    // 0.55 mm nominal spare clearance. All four errors are needed to
    // exhaust that margin. The nominal triangle sweep alone would pass.
    let mut input = travel(&scene, 3.55);
    sweep(&scene, input.clone(), "verified");
    input["errors"] = json!(errors);
    let report = sweep(&scene, input.clone(), "unresolved");
    assert!(report["reason"].is_string());
    let mut clear = travel(&scene, 3.8);
    clear["errors"] = json!(errors);
    sweep(&scene, clear, "verified");
    input["errors"][0]["revision"] = json!("stale");
    assert!(scene.verify_sweep(&from_value(input).unwrap()).is_err());
}

#[test]
fn work_budget_is_capped_before_narrowing_to_wasm_word_size() {
    let mut input = travel(&mount(), -24.);
    let default = from_value::<SweepRequest>(input.clone()).unwrap();
    input["max_queries"] = json!(1_u64 << 32);
    let large = from_value::<SweepRequest>(input).unwrap();
    assert_eq!(large.max_queries, default.max_queries);
}

#[test]
fn exhausted_work_cannot_approve_a_crossing() {
    let scene = mount();
    let mut input = travel(&scene, -24.);
    input["max_queries"] = json!(0);
    let report = sweep(&scene, input, "unresolved");
    assert!(report["reason"].is_string());
    assert_eq!(report["safe_fraction"], 0.);
}

#[test]
fn request_rejects_invalid_scene_and_frame_bindings() {
    let mut scene = mount();
    let input = travel(&scene, 9.);
    let req = from_value(input.clone()).unwrap();
    for u in [f64::NAN, -0.1, 1.1] {
        assert!(scene.sample_sweep(&req, u).is_err());
        assert!(scene.inspection_meshes(&req, u).is_err());
    }
    for (field, bad) in [
        ("interpolation", json!("guess")),
        ("proxy_only", json!(true)),
    ] {
        let mut doc = input.clone();
        doc[field] = bad;
        assert!(from_value::<SweepRequest>(doc).is_err());
    }
    for frames in [
        json!([input["frames"][0], input["frames"][0]]),
        json!([{"id":"missing","end":Transform::default()}]),
    ] {
        let mut doc = input.clone();
        doc["frames"] = frames;
        assert!(scene.verify_sweep(&from_value(doc).unwrap()).is_err());
    }
    scene.revision += 1;
    assert!(scene.verify_sweep(&req).is_err());
    assert_eq!(
        scene.inspection_meshes(&req, 0.).unwrap_err().code,
        "NON_PENETRATION_STALE"
    );
    scene.revision -= 1;
    scene.instances[1].transform = Transform::default();
    assert_eq!(
        scene.verify_sweep(&req).unwrap_err().code,
        "NON_PENETRATION"
    );
    scene.non_penetration = None;
    assert!(scene.verify_sweep(&req).is_err());
}

#[test]
fn deformation_requires_exact_correspondence_and_both_pins() {
    let mut scene = mount();
    let mut input = skins(&mut scene, 1., 2.);
    for key in ["start_revision", "end_revision"] {
        let mut stale = input.clone();
        stale["deformations"][0][key] = json!("stale");
        assert!(scene.verify_sweep(&from_value(stale).unwrap()).is_err());
    }
    let policy = scene.non_penetration.as_mut().unwrap();
    policy.rules[0].motion_model = MotionModel::Rigid;
    assert!(scene
        .verify_sweep(&from_value(input.clone()).unwrap())
        .is_err());
    let policy = scene.non_penetration.as_mut().unwrap();
    policy.rules[0].motion_model = MotionModel::Deforming;
    let start = &policy.surfaces[0];
    let mut end = start.clone();
    let faces = &mut end.features[0].triangles;
    faces.push(faces[0].map(|[x, y, z]| [x + 20., y, z]));
    input["deformations"][0] = deformation(start, &end);
    assert!(scene.verify_sweep(&from_value(input).unwrap()).is_err());
}

#[test]
fn valid_endpoints_cannot_hide_an_interior_skin_collapse() {
    let mut scene = mount();
    let mut input = skins(&mut scene, 0., 1.);
    let start = &scene.non_penetration.as_ref().unwrap().surfaces[0];
    let mut end = start.clone();
    // The endpoints are regular with identical winding. At u=1/3 both
    // moving vertices coincide with the fixed one, between replay samples.
    for v in &mut end.features[0].triangles[0] {
        v[0] *= -2.;
        v[1] *= -2.;
    }
    input["deformations"][0] = deformation(start, &end);
    let req = from_value(input).unwrap();
    scene.sample_sweep(&req, 1.).unwrap().validate().unwrap();
    let error = scene.verify_sweep(&req).unwrap_err();
    assert_eq!(error.code, "NON_PENETRATION_UNRESOLVED");
}

#[test]
fn unsupported_deformation_of_closed_solid_fails_closed() {
    let mut scene = mount();
    let p = scene.non_penetration.as_mut().unwrap();
    let a = &mut p.surfaces[0];
    a.geometry = Geometry::Solid {};
    let (o, x, y, z) = ([0.; 3], [10., 0., 0.], [0., 10., 0.], [0., 0., 1.]);
    a.features[0].triangles = vec![[o, y, x], [o, x, z], [o, z, y], [x, y, z]];
    p.rules[0].a.revision = a.revision();
    p.rules[0].motion_model = MotionModel::Deforming;
    let mut end = a.clone();
    for v in end.features[0].triangles.iter_mut().flatten() {
        v[2] *= 1.5;
    }
    let input = json!({"scene_revision":scene.revision,"interpolation":"linear_xyz","frames":[],
        "deformations":[deformation(a,&end),stretch(&p.surfaces[1],1.)]});
    scene.validate().unwrap();
    let before = scene.clone();
    let error = scene.verify_sweep(&from_value(input).unwrap()).unwrap_err();
    assert_eq!(error.code, "NON_PENETRATION_UNRESOLVED");
    assert_eq!(scene, before);
}

#[test]
fn opposite_rotations_have_an_independent_support_limit() {
    let scene = mount();
    let frames = scene
        .instances
        .iter()
        .zip([-180., 180.])
        .map(|(item, angle)| {
            let mut end = item.transform.clone();
            end.rotation_xyz_deg[1] = angle;
            json!({"id":item.id,"end":end})
        })
        .collect::<Vec<_>>();
    let input =
        json!({"scene_revision":scene.revision,"interpolation":"linear_xyz","frames":frames});
    let report = sweep(&scene, input, "blocked");
    // Until the first contact the two 10 mm tips have identical XY positions.
    // Their Z separation bounds the whole triangles and attains that bound.
    // 6 - 2*10*sin(πu) = 1 mm combined shell radii + 2 mm free gap.
    first_limit(&report, (3.0_f64 / 20.).asin() / std::f64::consts::PI);
}

#[test]
fn earlier_of_two_crossings_wins_regardless_of_rule_order() {
    let mut scene = mount();
    let mut second = scene.instances[1].clone();
    second.id = "second".into();
    scene.instances.push(second);
    let p = scene.non_penetration.as_mut().unwrap();
    let mut surface = p.surfaces[1].clone();
    surface.id = "second-shell".into();
    surface.instance_id = "second".into();
    let mut rule = p.rules[0].clone();
    rule.id = "z-earlier".into();
    rule.b.surface_id = surface.id.clone();
    rule.b.revision = surface.revision();
    p.surfaces.push(surface);
    p.rules.push(rule);

    let mut input = travel(&scene, -6.); // mount reaches the free limit at u=1/4
    let mut earlier = travel(&scene, -24.)["frames"][0].clone();
    earlier["id"] = json!("second");
    input["frames"].as_array_mut().unwrap().push(earlier);
    for _ in 0..2 {
        let report = sweep(&scene, input.clone(), "blocked");
        first_limit(&report, 0.1);
        assert_eq!(report["rule_id"], "z-earlier");
        assert_eq!(report["stats"]["rules"], 2);
        scene.non_penetration.as_mut().unwrap().rules.reverse();
        input["frames"].as_array_mut().unwrap().reverse();
    }
}

#[test]
fn tied_rules_and_features_keep_their_witness_and_budget_under_permutation() {
    let mut scene = mount();
    let policy = scene.non_penetration.as_mut().unwrap();
    // Both features attain exactly the same distance. The lexically first
    // feature has a distant face before the limiting face in its source.
    let base = &mut policy.surfaces[0];
    let mut tip = base.features[0].clone();
    tip.id = "alpha-tip".into();
    let far = tip.triangles[0].map(|[x, y, z]| [x + 100., y, z]);
    tip.triangles.insert(0, far);
    base.features.push(tip);
    policy.rules[0].a.revision = base.revision();
    let mut second = policy.surfaces[1].clone();
    second.id = "z-coincident".into();
    let mut rule = policy.rules[0].clone();
    rule.id = "alpha-rule".into();
    rule.b.surface_id = second.id.clone();
    rule.b.revision = second.revision();
    policy.surfaces.push(second);
    policy.rules.push(rule);

    let mut input = travel(&scene, -6.);
    input["frames"].as_array_mut().unwrap().push(json!({
        "id":"base", "end":Transform::default()
    }));
    let expected = sweep(&scene, input.clone(), "blocked");
    first_limit(&expected, 0.25);
    assert_eq!(expected["rule_id"], "alpha-rule");
    assert_eq!(
        expected["surface_ids"],
        json!(["base-shell", "z-coincident"])
    );
    assert_eq!(expected["witness"]["a_feature"], "alpha-tip");
    assert_eq!(expected["witness"]["a_triangle"], 1);

    // Exhaustion in the last pair must supersede the provisional hit and
    // name the same unresolved pair in both runs.
    let budget = expected["stats"]["queries"].as_u64().unwrap() - 1;
    let mut limited = input.clone();
    limited["max_queries"] = json!(budget);
    let unresolved = sweep(&scene, limited, "unresolved");
    assert_eq!(unresolved["rule_id"], "mount");
    assert_eq!(
        unresolved["surface_ids"],
        json!(["base-shell", "plate-shell"])
    );
    assert!(unresolved["witness"].is_null());
    assert_eq!(unresolved["stats"]["queries"], budget);

    let policy = scene.non_penetration.as_mut().unwrap();
    policy.surfaces[0].features.reverse();
    // Reauthoring feature order changes the content pin. The solver must
    // never silently repin an input while canonicalizing its traversal.
    assert_eq!(scene.validate().unwrap_err().code, "NON_PENETRATION_STALE");
    let policy = scene.non_penetration.as_mut().unwrap();
    for r in &mut policy.rules {
        r.a.revision = policy.surfaces[0].revision();
    }
    policy.rules.reverse();
    policy.surfaces.reverse();
    scene.instances.reverse();
    input["frames"].as_array_mut().unwrap().reverse();
    let fit = scene.compile_non_penetration().unwrap().unwrap();
    let closest = fit.pairs[0].closest.as_ref().unwrap();
    assert_eq!(closest.a_feature, "alpha-tip");
    assert_eq!(closest.a_triangle, 1);
    assert_eq!(sweep(&scene, input.clone(), "blocked"), expected);
    input["max_queries"] = json!(budget);
    assert_eq!(sweep(&scene, input, "unresolved"), unresolved);
}

#[test]
fn exchanging_selectors_preserves_contact_scope_and_reports_the_authored_sides() {
    let mut scene = mount();
    scene.non_penetration.as_mut().unwrap().phase = "locked".into();
    let original = sweep(&scene, travel(&scene, 0.), "blocked");
    let rule = &mut scene.non_penetration.as_mut().unwrap().rules[0];
    std::mem::swap(&mut rule.a, &mut rule.b);
    for contact in &mut rule.contacts {
        std::mem::swap(&mut contact.a_feature, &mut contact.b_feature);
    }
    sweep(&scene, travel(&scene, 1.), "verified");
    let swapped = sweep(&scene, travel(&scene, 0.), "blocked");
    for field in [
        "stats",
        "rule_id",
        "surface_ids",
        "bracket",
        "safe_fraction",
    ] {
        assert_eq!(swapped[field], original[field]);
    }
    assert_eq!(swapped["witness"]["a_feature"], "pad");
    assert_eq!(swapped["witness"]["b_feature"], "seat");
    assert_eq!(
        swapped["witness"]["point_a_mm"],
        original["witness"]["point_b_mm"]
    );
    assert_eq!(swapped["witness"]["contact_allowed"], true);
    scene.instances[1].transform.translation_m[2] = 0.001;
    let fit = scene.compile_non_penetration().unwrap().unwrap();
    let witness = fit.pairs[0].closest.as_ref().unwrap();
    assert!(witness.contact_allowed);
    assert_eq!(witness.point_a_mm[2], 1.);
    assert_eq!(witness.point_b_mm[2], 0.);
}

#[test]
fn only_a_provable_contact_can_waive_the_numeric_guard() {
    let mut scene = mount();
    scene.non_penetration.as_mut().unwrap().phase = "locked".into();
    let seat = travel(&scene, 1.);
    sweep(&scene, seat, "verified");
    scene.instances[1].transform.translation_m[2] = 0.001;
    sweep(&scene, travel(&scene, 6.), "verified");

    // Both endpoint subtractions round to 1 mm. Interior sampling exposes
    // negative occupied clearance that is invisible at the quarter points.
    let mut together = travel(&scene, 15.);
    let mut base = together["frames"][0].clone();
    base["id"] = json!("base");
    base["end"]["translation_m"][2] = json!(0.014);
    together["frames"].as_array_mut().unwrap().push(base);
    let request = from_value(together.clone()).unwrap();
    assert!(scene
        .sample_sweep(&request, 3. / 16.)
        .unwrap()
        .validate()
        .is_err());
    sweep(&scene, together, "unresolved");
}

#[test]
fn a_stretching_tip_rotates_after_local_deformation() {
    let mut scene = mount();
    let p = scene.non_penetration.as_mut().unwrap();
    p.rules[0].motion_model = MotionModel::Deforming;
    let s = &mut p.surfaces[1];
    let end = s.clone();
    s.features[0].triangles[0][1][0] = 2.;
    p.rules[0].b.revision = s.revision();
    let target = deformation(s, &end);
    let mut request = travel(&scene, 6.);
    request["frames"][0]["end"]["rotation_xyz_deg"] = json!([0, 180, 0]);
    request["deformations"] = json!([target]);
    let blocked = sweep(&scene, request.clone(), "blocked");
    // On [0, 1/2] the tip projects into the seat and advances strictly
    // towards its plane. Its X radius grows from 2 mm to 10 mm.
    let signed_gap = |u: f64| 6. - (2. + 8. * u) * (std::f64::consts::PI * u).sin() - 1.;
    let [lo, hi]: [f64; 2] = from_value(blocked["bracket"].clone()).unwrap();
    assert!(lo > 0. && hi < 0.5 && hi - lo <= 1e-5);
    assert!(signed_gap(lo) >= 2. && signed_gap(hi) < 2.);
    scene.instances[1].transform.translation_m[2] = 0.015;
    request["frames"][0]["end"]["translation_m"][2] = json!(0.015);
    sweep(&scene, request, "verified");
}

#[test]
fn named_solid_contact_never_waives_interior_overlap() {
    let mut trial: Value = serde_json::from_str(include_str!(
        "../../../fixtures/non-penetration/rotating-plate.json"
    ))
    .unwrap();
    trial["scene"]["non_penetration"]["rules"][0]["contacts"] = json!([{
        "a_feature":"arm","b_feature":"plate","phase":"test"
    }]);
    let scene = Scene::from_json(&trial["scene"].to_string()).unwrap();
    let report = sweep(&scene, trial["request"].clone(), "blocked");
    assert_eq!(report["reason"], "interior_overlap");
    assert_eq!(report["witness"]["contact_allowed"], true);
    let theta = (20.0_f64).atan2(300.) + (295. / 300.0_f64.hypot(20.)).acos();
    first_limit(&report, 0.5 - theta / std::f64::consts::FRAC_PI_3);
}
