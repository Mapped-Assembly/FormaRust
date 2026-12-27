use super::*;

fn scene(nodes: Value) -> R<Scene> {
    build(&serde_json::from_value::<Vec<Node>>(nodes).unwrap())
}
fn block() -> Value {
    json!([{"id":1,"feature":{"kind":"rectangle","x":0,"y":0,"width":20,"height":12}},{"id":2,"feature":{"kind":"extrude","profile":1,"height":8}}])
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "{a} != {b}")
}
#[test]
fn history() {
    let mut d = Design::default();
    let run = |d: &mut Design, rev, cmd: Value, preview| {
        d.edit(rev, &cmd.to_string(), preview)
            .map(|s| serde_json::from_str::<Value>(&s).unwrap())
    };
    run(&mut d, 0, json!({"op":"load","nodes":block()}), false).unwrap();
    let set = |w| json!({"op":"set","id":1,"field":"/feature/width","value":w});
    let vol = |v: Value| v["scene"]["bodies"][0]["volume"].as_f64().unwrap();
    close(vol(run(&mut d, 1, set(40), true).unwrap()), 3840.);
    assert!(run(&mut d, 1, set(-1), false).is_err());
    assert!(run(&mut d, 1, json!({"op":"delete","id":1}), false).is_err());
    close(vol(run(&mut d, 1, set(40), false).unwrap()), 3840.);
    assert!(run(&mut d, 1, set(2), false).is_err());
    close(
        vol(run(&mut d, 2, json!({"op":"undo"}), false).unwrap()),
        1920.,
    );
    close(
        vol(run(&mut d, 3, json!({"op":"redo"}), false).unwrap()),
        3840.,
    );
}
#[test]
fn booleans_and_interference() {
    for (x, v) in [(0, 1920.), (5, 1440.), (20, 0.), (25, 0.)] {
        let mut nodes = block();
        nodes.as_array_mut().unwrap().truncate(2);
        nodes.as_array_mut().unwrap().push(
            json!({"id":3,"feature":{"kind":"extrude","profile":1,"height":8},"pose":{"x":x}}),
        );
        let s = scene(nodes.clone()).unwrap();
        close(s.clashes.first().map_or(0., |c| c.2), v);
        for (mode, expected) in [("union", 3840. - v), ("intersect", v), ("cut", 1920. - v)] {
            nodes.as_array_mut().unwrap().truncate(3);
            nodes
                .as_array_mut()
                .unwrap()
                .push(json!({"id":4,"feature":{"kind":"boolean","left":2,"right":3,"mode":mode}}));
            let result = scene(nodes.clone());
            if expected == 0. {
                assert!(result.is_err());
                continue;
            }
            let a = result.unwrap();
            close(a.bodies[0].volume, expected);
            crate::guided::cad::step::workbench(&[(4, a.bodies[0].mesh.clone())]).unwrap();
        }
    }
}
#[test]
fn profile_tools() {
    let mut nodes = block();
    for feature in [
        json!({"kind":"fillet","body":2,"radius":3,"corner":0}),
        json!({"kind":"chamfer","body":2,"distance":2,"corner":1}),
        json!({"kind":"revolve","profile":1,"offset":20}),
        json!({"kind":"sweep","profile":1,"height":60,"dx":5,"dy":1,"bend":20}),
    ] {
        nodes.as_array_mut().unwrap().truncate(2);
        nodes
            .as_array_mut()
            .unwrap()
            .push(json!({"id":3,"feature":feature,"pose":{"z":30}}));
        let s = scene(nodes.clone()).unwrap();
        let b = s.bodies.last().unwrap();
        assert!(b.volume > 0.);
        crate::guided::cad::step::workbench(&[(3, b.mesh.clone())]).unwrap();
    }
    nodes.as_array_mut().unwrap().truncate(2);
    nodes
        .as_array_mut()
        .unwrap()
        .push(json!({"id":3,"feature":{"kind":"circle","x":0,"y":0,"radius":4}}));
    nodes.as_array_mut().unwrap().truncate(3);
    nodes.as_array_mut().unwrap().push(json!({"id":4,"feature":{"kind":"loft","profile":1,"top":3,"height":12},"pose":{"mate":"stack","parent":2}}));
    let s = scene(nodes.clone()).unwrap();
    close(s.bodies[1].bounds[0][2], 8.);
    nodes[1]["feature"]["height"] = json!(17);
    close(scene(nodes).unwrap().bodies[1].bounds[0][2], 17.);
}
#[test]
fn arc_profile_and_invalid_path() {
    let mut n = block();
    n[0]["feature"] = json!({"kind":"path","x":0,"y":0,"segments":[{"length":10,"angle":0,"sweep":180}],"closing":0});
    let s = scene(n.clone()).unwrap();
    assert!((s.bodies[0].volume - std::f64::consts::PI * 100.).abs() < 1.);
    n[0]["feature"]["segments"][0]["sweep"] = json!(0);
    assert!(scene(n).is_err());
}

#[test]
fn rotated_mate_chain() {
    let s=scene(json!([
 {"id":1,"feature":{"kind":"circle","x":0,"y":0,"radius":3}},
 {"id":2,"feature":{"kind":"extrude","profile":1,"height":10},"pose":{"pitch":90}},
 {"id":3,"feature":{"kind":"extrude","profile":1,"height":5},"pose":{"mate":"coaxial","parent":2,"z":15}},
 {"id":4,"feature":{"kind":"extrude","profile":1,"height":5},"pose":{"mate":"fixed","parent":3,"x":12}}
 ])).unwrap();
    close(centre(s.bodies[1].bounds)[0], 20.);
    close(centre(s.bodies[2].bounds)[2], -12.);
    close(s.bodies[2].frame[2][0], 1.);
    assert!(s.clashes.is_empty())
}

fn stage() -> Design {
    let row = json!({"motion":"linear","features_and_mates":[
        {"component":{"id":"bed","material":"steel","dimensions_mm":[260,110,16],"supports":[]},
        "features":[],"volume_mm3":457600,"pose":{"origin_mm":[0,0,0],"axes":BASIS}},
        {"component":{"id":"slide","material":"aluminum","dimensions_mm":[100,80,22],"supports":["bed"]},
         "features":[{"kind":"pocket","width_mm":50,"height_mm":40,"depth_mm":5.5,"offset_mm":[0,0]}],
         "mates":{"bed":{"child_face":"bottom","parent_face":"top","offset_mm":[0,0]}},
         "volume_mm3":165000,"pose":{"origin_mm":[80,15,16],"axes":BASIS}}
    ]});
    let mut d = Design::default();
    let mut data: Value =
        serde_json::from_str(&Design::guided_document(&row.to_string()).unwrap()).unwrap();
    d.edit(
        0,
        &json!({"op":"load","nodes":data["nodes"].take()}).to_string(),
        false,
    )
    .unwrap();
    d
}
fn files(d: &Design, motion: &str) -> BTreeMap<String, String> {
    serde_json::from_str(&d.machine(motion).unwrap()).unwrap()
}
#[test]
fn edited_machine_recomputes_properties_and_limits() {
    let mut d = stage();
    let before = files(&d, "linear");
    let read = |files: &BTreeMap<String, String>| {
        serde_json::from_str::<Value>(&files["cad.json"]).unwrap()
    };
    close(read(&before)["moving_mass_kg"].as_f64().unwrap(), 0.4455);
    for (id, field, value) in [(3, "width", 140), (5, "depth", 8)] {
        d.edit(
            d.revision,
            &json!({"op":"set","id":id,"field":format!("/feature/{field}"),"value":value})
                .to_string(),
            false,
        )
        .unwrap();
    }
    let after = files(&d, "linear");
    assert_eq!(after["assembly.step"], d.step().unwrap());
    assert_eq!(before["000-part-2.step"], after["000-part-2.step"]);
    for key in [
        "assembly.step",
        "model.xml",
        "configuration.json",
        "machine-package.json",
        "task.json",
        "001-part-5.step",
    ] {
        assert_ne!(before[key], after[key]);
    }
    let audit = read(&after);
    assert_eq!(audit["travel_limit"], 54.);
    close(audit["moving_mass_kg"].as_f64().unwrap(), 0.62208);
    close(
        audit["parts"][1]["center_of_mass_mm"][2].as_f64().unwrap(),
        27. - 7. * 16000. / 230400.,
    );
    let expected =
        2.7e-6 * (246400. * (140. * 140. + 80. * 80.) - 16000. * (50. * 50. + 40. * 40.)) / 12.
            * 1e-6;
    assert!((audit["moving_inertia_z_kg_m2"].as_f64().unwrap() - expected).abs() < 1e-12);
    for _ in 0..2 {
        d.edit(d.revision, r#"{"op":"undo"}"#, false).unwrap();
    }
    assert_eq!(before, files(&d, "linear"));
}
#[test]
fn invalid_stage_never_reuses_good_machine() {
    let mut d = stage();
    for (field, value) in [("/feature/width", 260.), ("/feature/width", 100.)] {
        d.edit(
            d.revision,
            &json!({"op":"set","id":3,"field":field,"value":value}).to_string(),
            false,
        )
        .unwrap();
        assert_eq!(d.machine("linear").is_ok(), value == 100.);
    }
    d.edit(
        d.revision,
        r#"{"op":"set","id":4,"field":"/pose/z","value":-1}"#,
        false,
    )
    .unwrap();
    assert!(d
        .machine("inspection")
        .unwrap_err()
        .contains("interference"));
    assert!(d.machine("xyc").is_err());
}
#[test]
fn rigid_inspection_integrates_a_circular_sweep() {
    let mut d = Design::default();
    d.edit(0,r#"{"op":"load","nodes":[{"id":1,"feature":{"kind":"circle","x":0,"y":0,"radius":10}},
 {"id":2,"material":"brass","feature":{"kind":"sweep","profile":1,"height":50,"dx":10,"dy":0,"bend":5}}]}"#,false).unwrap();
    let f = files(&d, "inspection");
    let audit: Value = serde_json::from_str(&f["cad.json"]).unwrap();
    let area = 24. * 100. * (std::f64::consts::TAU / 48.).sin();
    close(
        audit["mass_kg"].as_f64().unwrap(),
        area * 50. * 8500. * 1e-9,
    );
    assert!(f["model.xml"].contains("fullinertia="));
    assert!(f["model.xml"].contains("type=\"hinge\""));
}

#[test]
fn circle_arrangement_conserves_material() {
    use std::f64::consts::PI;
    let a = kernel::Solid::extrude(kernel::circle(10., true), 6.).unwrap();
    for i in 0..40 {
        let d = i as f64 * 0.5;
        let mut b = a.clone();
        let angle = i as f64 * 0.317;
        b.origin = [angle.cos() * d, angle.sin() * d, 0.];
        let lens = 6. * (200. * (d / 20.).acos() - d * 0.5 * (400. - d * d).sqrt());
        let full = 600. * PI;
        close(a.boolean(&b, Mode::Intersect).unwrap().volume(), lens);
        close(
            a.boolean(&b, Mode::Union).unwrap().volume(),
            2. * full - lens,
        );
        if i == 0 {
            assert!(a.boolean(&b, Mode::Cut).is_err())
        } else {
            close(a.boolean(&b, Mode::Cut).unwrap().volume(), full - lens)
        }
    }
    let mut tangent = a.clone();
    tangent.origin[0] = 20.;
    assert!(a.boolean(&tangent, Mode::Union).is_err());
    assert!(a.boolean(&tangent, Mode::Intersect).is_err());
    close(a.boolean(&tangent, Mode::Cut).unwrap().volume(), a.volume());
}

fn roundtrip(s: &kernel::Solid) {
    let step =
        crate::guided::cad::step::mixed(&[(1, &s.mesh().unwrap(), Some(s), None, None)]).unwrap();
    let doc: Value = serde_json::from_str(&Design::import_step(&step).unwrap()).unwrap();
    let restored = scene(doc["nodes"].clone()).unwrap();
    assert_eq!(restored.bodies.len(), 1);
    close(restored.bodies[0].analytic_volume.unwrap(), s.volume());
    let shape = restored.bodies[0].shape.as_ref().unwrap();
    let back =
        crate::guided::cad::step::mixed(&[(1, &shape.mesh().unwrap(), Some(shape), None, None)])
            .unwrap();
    assert_eq!(
        step.matches("CYLINDRICAL_SURFACE(").count(),
        back.matches("CYLINDRICAL_SURFACE(").count()
    );
}

#[test]
fn all_edges_of_rotated_stock() {
    let mut v = block();
    v[1]["pose"] = json!({"yaw":39,"pitch":-31,"roll":14,"x":8,"z":-15});
    let s = scene(v).unwrap();
    let stock = s.bodies[0].shape.as_ref().unwrap();
    assert_eq!(stock.edges().len(), 12);
    for (id, a, b) in stock.edges() {
        let f = stock.rounded(2., id).unwrap();
        close(
            f.volume(),
            1920. - norm(sub(a, b)) * (4. - std::f64::consts::PI),
        );
        roundtrip(&f);
    }
    assert!(stock.rounded(50., 5).is_err());
}

#[test]
fn transverse_drilling_and_inside_blend() {
    let s = scene(block()).unwrap();
    let stock = s.bodies[0].shape.as_ref().unwrap();
    let mut drill = kernel::Solid::extrude(kernel::circle(2., true), 24.).unwrap();
    drill.axes = [BASIS[1], BASIS[2], BASIS[0]];
    drill.origin = [-12., 0., 4.];
    let cut = stock.boolean(&drill, Mode::Cut).unwrap();
    close(cut.volume(), 1920. - 80. * std::f64::consts::PI);
    roundtrip(&cut);
    drill.axes = [BASIS[1], BASIS[0], mul(BASIS[2], -1.)];
    drill.origin = [0., 0., 10.];
    let vertical = stock.boolean(&drill, Mode::Cut).unwrap();
    close(vertical.volume(), 1920. - 32. * std::f64::consts::PI);
    roundtrip(&vertical);
    let mut tool = stock.clone();
    tool.origin = [10., 0., 4.];
    let step = stock.boolean(&tool, Mode::Cut).unwrap();
    let (id, _, _) = step
        .edges()
        .into_iter()
        .find(|(_, a, b)| {
            a[0].abs() < EPS
                && b[0].abs() < EPS
                && (a[2] - 4.).abs() < EPS
                && (b[2] - 4.).abs() < EPS
        })
        .unwrap();
    let blend = step.rounded(1., id).unwrap();
    close(
        blend.volume(),
        1440. + 12. * (1. - std::f64::consts::FRAC_PI_4),
    );
    roundtrip(&blend)
}

#[test]
fn unsupported_step_is_rejected() {
    let mut d = Design::default();
    d.edit(0, &json!({"op":"load","nodes":block()}).to_string(), false)
        .unwrap();
    let text = d.step().unwrap();
    assert!(Design::import_step(&text.replace("SI_UNIT(.MILLI.", "SI_UNIT(.INVALID.")).is_err());
    assert!(Design::import_step(&text.replace("PLANE(", "B_SPLINE_SURFACE(")).is_err());
    assert!(
        Design::import_step(&text.replacen("VERTEX_POINT('',#", "VERTEX_POINT('',#999999", 1))
            .is_err()
    );
    assert!(Design::import_step(&text.replace("CLOSED_SHELL", "OPEN_SHELL")).is_err());
    assert!(Design::import_step(&text.replace("END-ISO-10303-21;", "")).is_err());
    let stock = scene(block()).unwrap().bodies.pop().unwrap().shape.unwrap();
    let mut tool = kernel::Solid::extrude(kernel::circle(2., true), 3.).unwrap();
    tool.origin[2] = 1.;
    let cavity = stock.boolean(&tool, Mode::Cut).unwrap();
    roundtrip(&cavity);
}

#[test]
fn variable_blends_and_exact_boolean_guard() {
    let mut v = block();
    v.as_array_mut().unwrap().push(
        json!({"id":3,"feature":{"kind":"fillet","body":2,"radius":1.,"end_radius":4.,"corner":0}}),
    );
    let s = scene(v.clone()).unwrap();
    let exact = 1920. - 8. * (4. - std::f64::consts::PI) * 7.;
    assert!((s.bodies[0].volume - exact).abs() < 0.25);
    v[2]["feature"]["end_radius"] = json!(20.);
    assert!(scene(v).is_err());
    let v = json!([
        {"id":1,"feature":{"kind":"circle","x":0,"y":0,"radius":6}},
        {"id":2,"feature":{"kind":"extrude","profile":1,"height":20}},
        {"id":3,"feature":{"kind":"extrude","profile":1,"height":20},"pose":{"pitch":37,"y":1}},
        {"id":4,"feature":{"kind":"boolean","mode":"cut","left":2,"right":3,"exact":true}}
    ]);
    assert!(scene(v).err().unwrap().contains("Exact Boolean"));
}

#[test]
fn closed_loop_reports_mobility_and_rejects_conflicting_drive() {
    let mut v = json!([{"id":1,"feature":{"kind":"rectangle","x":0,"y":0,"width":3,"height":3}}]);
    for (id, x, y, angle) in [
        (2, 0, 0, 0),
        (3, -14, 10, 48),
        (4, 26, 10, 56),
        (5, 10, 19, 3),
    ] {
        v.as_array_mut().unwrap().push(json!({"id":id,"feature":{"kind":"extrude","profile":1,"height":3},"pose":{"x":x,"y":y,"yaw":angle}}));
    }
    let pin = |a, b, x, y| json!({"kind":"revolute","a":a,"b":b,"p":[x,0,0],"q":[y,0,0]});
    let drive = |value| json!({"kind":"angle","a":2,"b":3,"u":[1,0,0],"v":[1,0,0],"value":value});
    let pins = vec![
        pin(2, 3, -20, -10),
        pin(2, 4, 20, -10),
        pin(3, 5, 10, -20),
        pin(4, 5, 10, 20),
    ];
    v.as_array_mut()
        .unwrap()
        .push(json!({"id":6,"feature":{"kind":"assembly","grounded":[2],"constraints":pins}}));
    assert_eq!(json!(scene(v.clone()).unwrap())["solver"]["dof"], 1);
    v[5]["feature"]["constraints"]
        .as_array_mut()
        .unwrap()
        .push(drive(65));
    for _ in 0..2 {
        let s = scene(v.clone()).unwrap();
        let r = json!(&s.solver);
        assert_eq!(r["dof"], 0);
        let p = centre(s.bodies[3].bounds);
        close(p[0], 20. * 65f64.to_radians().cos());
        close(p[1], 20. * 65f64.to_radians().sin());
        v[5]["feature"]["constraints"]
            .as_array_mut()
            .unwrap()
            .reverse();
    }
    let mut doc = Design::default();
    doc.edit(0, &json!({"op":"load","nodes":v}).to_string(), false)
        .unwrap();
    let step = doc.step().unwrap();
    v[5]["feature"]["constraints"]
        .as_array_mut()
        .unwrap()
        .push(drive(30));
    let error = doc
        .edit(1, &json!({"op":"load","nodes":v}).to_string(), false)
        .unwrap_err();
    assert!(error.contains("Unsolved constraints"));
    assert_eq!(doc.step().unwrap(), step);
    assert_eq!(doc.revision, 1);
}

#[test]
fn rotated_spline_roundtrip_and_invalid_net() {
    let mut net = vec![];
    for x in 0..3 {
        let mut row = vec![];
        for y in 0..3 {
            row.push([
                x as f64 * 10.,
                y as f64 * 8.,
                if x == 1 && y == 1 { 20. } else { 6. },
                1.,
            ]);
        }
        net.push(row)
    }
    let axis = json!({"degree":2,"knots":[0,0,0,1,1,1]});
    let mut nodes = json!([{"id":1,"pose":{"yaw":25,"pitch":52,"roll":13,"x":-5,"y":12,"z":2},"feature":{"kind":"nurbs","patch":{"u":axis,"v":axis,"net":net,"steps":24}}}]);
    let mut doc = Design::default();
    doc.edit(0, &json!({"op":"load","nodes":nodes}).to_string(), false)
        .unwrap();
    let step = doc.step().unwrap();
    let restored: Value = serde_json::from_str(&Design::import_step(&step).unwrap()).unwrap();
    let before = scene(nodes.clone()).unwrap();
    let after = scene(restored["nodes"].clone()).unwrap();
    for (a, b) in before.bodies[0]
        .mesh
        .iter()
        .flatten()
        .zip(after.bodies[0].mesh.iter().flatten())
    {
        assert!(norm(sub(*a, *b)) < EPS)
    }
    nodes[0]["feature"]["patch"]["net"][1][1][3] = json!(-1);
    assert!(scene(nodes).is_err())
}

fn crossing(radius: f64, theta: f64, scale: f64, mode: &str, strict: bool) -> Value {
    let h = 100. * scale;
    let (s, c) = theta.to_radians().sin_cos();
    json!([
        {"id":1,"feature":{"kind":"circle","x":0,"y":0,"radius":10.*scale}},
        {"id":2,"feature":{"kind":"extrude","profile":1,"height":h},"pose":{"z":-h/2.}},
        {"id":3,"feature":{"kind":"circle","x":0,"y":0,"radius":radius*scale}},
        {"id":4,"feature":{"kind":"extrude","profile":3,"height":h},"pose":{"pitch":theta,"x":-s*h/2.,"z":-c*h/2.}},
        {"id":5,"feature":{"kind":"boolean","mode":mode,"left":2,"right":4,"exact":strict,"preview_steps":8}}
    ])
}
#[test]
fn spatial_volume_symmetry_and_resolution() {
    let limits: Value =
        serde_json::from_str(include_str!("../../../../fixtures/boolean176/limits.json")).unwrap();
    for scale in limits["scales"].as_array().unwrap() {
        let k = scale.as_f64().unwrap();
        for angle in limits["angles_deg"].as_array().unwrap() {
            let theta = angle.as_f64().unwrap();
            let common = 16. * (10. * k).powi(3) / (3. * theta.to_radians().sin());
            let full = 10000. * std::f64::consts::PI * k.powi(3);
            for (mode, expected) in [
                ("intersect", common),
                ("cut", full - common),
                ("union", 2. * full - common),
            ] {
                let mut nodes = crossing(10., theta, k, mode, true);
                for flip in [false, true] {
                    if flip {
                        nodes[4]["feature"]["left"] = json!(4);
                        nodes[4]["feature"]["right"] = json!(2)
                    }
                    let result = scene(nodes.clone()).unwrap();
                    let b = &result.bodies[0];
                    let v = b.analytic_volume.unwrap();
                    assert!(
                        (v / expected - 1.).abs() < limits["native_relative"].as_f64().unwrap(),
                        "{mode} {theta} {v} vs {expected}"
                    );
                    assert_eq!(
                        b.spatial.as_ref().unwrap().shells.len(),
                        if mode == "cut" { 2 } else { 1 }
                    );
                }
            }
        }
    }
}

#[test]
fn spatial_rollback_and_step_invariance() {
    let mut doc = Design::default();
    let mut nodes = crossing(6., 37., 1., "cut", false);
    let mut load = |v: &Value, rev: u32| -> R<(Value, String)> {
        let data = doc.edit(rev, &json!({"op":"load","nodes":v}).to_string(), false)?;
        Ok((
            serde_json::from_str::<Value>(&data).unwrap()["scene"]["bodies"][0].clone(),
            doc.step()?,
        ))
    };
    let (a, original) = load(&nodes, 0).unwrap();
    assert!(original.contains("B_SPLINE_CURVE_WITH_KNOTS"));
    assert_eq!(a["boolean_result"]["quality"], "bounded");
    nodes[4]["feature"]["preview_steps"] = json!(32);
    let (b, new) = load(&nodes, 1).unwrap();
    assert_ne!(a["mesh"], b["mesh"]);
    assert_eq!(original, new);
    nodes[4]["feature"]["exact"] = json!(true);
    assert!(load(&nodes, 2).unwrap_err().contains("Exact Boolean"));
    nodes[4]["feature"]["mode"] = json!("intersect");
    nodes[3]["pose"]["y"] = json!(40);
    assert!(load(&nodes, 2).unwrap_err().contains("Empty"));
    nodes[2]["feature"]["radius"] = json!(0);
    assert!(load(&nodes, 2).is_err());
    assert_eq!(doc.revision, 2);
    assert_eq!(doc.step().unwrap(), original);
}

#[test]
fn regularized_contacts_and_slivers() {
    let mut v = block();
    v.as_array_mut().unwrap().extend([
        json!({"id":3,"feature":{"kind":"extrude","profile":1,"height":8}}),
        json!({"id":4,"feature":{"kind":"boolean","mode":"union","left":2,"right":3,"exact":true}}),
    ]);
    let check = |pose: Value, mode: &str| -> R<Value> {
        let mut nodes = v.clone();
        nodes[2]["pose"] = pose;
        nodes[3]["feature"]["mode"] = json!(mode);
        Ok(scene(nodes)?.bodies.remove(0).boolean_result.unwrap())
    };
    assert_eq!(check(json!({}), "union").unwrap()["volume_mm3"], 1920.);
    assert!(check(json!({}), "cut").unwrap_err().contains("Empty"));
    assert_eq!(check(json!({"x":20}), "union").unwrap()["solid_count"], 1);
    assert_eq!(
        check(json!({"x":21}), "union").unwrap()["status"],
        "disjoint"
    );
    for pose in [json!({"x":20,"y":12}), json!({"x":20,"y":12,"z":8})] {
        assert_eq!(check(pose.clone(), "cut").unwrap()["status"], "touching");
        assert!(check(pose.clone(), "intersect").is_err());
        if let Ok(v) = check(pose, "union") {
            assert_eq!(v["solid_count"], 2)
        }
    }
    close(
        check(json!({"x":19.9999}), "intersect").unwrap()["volume_mm3"]
            .as_f64()
            .unwrap(),
        0.0096,
    );
}
#[test]
fn tilted_enclosed_void_and_disconnected_stock() {
    let mut v = crossing(2., 37., 1., "cut", true);
    v[3]["feature"]["height"] = json!(6);
    v[3]["pose"] = json!({"pitch":37,"z":-2.});
    let mut d = Design::default();
    d.edit(0, &json!({"op":"load","nodes":v}).to_string(), false)
        .unwrap();
    let step = d.step().unwrap();
    assert!(step.contains("BREP_WITH_VOIDS") && !step.contains("B_SPLINE_CURVE"));
    v[3]["pose"]["y"] = json!(45);
    v[4]["feature"]["mode"] = json!("union");
    let s = scene(v).unwrap();
    let info = s.bodies[0].boolean_result.as_ref().unwrap();
    assert_eq!(info["status"], "disjoint");
    assert_eq!(info["solid_count"], 2);
}

#[test]
fn unequal_branch_and_nested_cutters_conserve_volume() {
    for k in [0.1, 1., 10.] {
        let mut pair = crossing(6., 37., k, "intersect", false);
        let mut get = |mode: &str, a: usize, b: usize| {
            pair[4]["feature"]["mode"] = json!(mode);
            pair[4]["feature"]["left"] = json!(a);
            pair[4]["feature"]["right"] = json!(b);
            scene(pair.clone()).unwrap().bodies[0]
                .spatial
                .as_ref()
                .unwrap()
                .volume
        };
        let i = get("intersect", 2, 4);
        let u = get("union", 2, 4);
        let total = std::f64::consts::PI * 100. * k.powi(3);
        let same = |x: f64, y: f64| assert!((x / y - 1.).abs() < 1e-8, "{x} / {y}");
        same(i, get("intersect", 4, 2));
        same(u, get("union", 4, 2));
        same(i + u, 136. * total);
        same(i + get("cut", 2, 4), 100. * total);
        same(i + get("cut", 4, 2), 36. * total);
        // Removing a second drill nested inside the first must leave
        // the exact same amount of material.
        let mut nodes = crossing(6., 37., k, "cut", false);
        let mut tool = nodes[3].clone();
        tool["id"] = json!(7);
        tool["feature"]["profile"] = json!(6);
        nodes.as_array_mut().unwrap().extend([
            json!({"id":6,"feature":{"kind":"circle","x":0,"y":0,"radius":3.*k}}),
            tool,
            json!({"id":8,"feature":{"kind":"boolean","mode":"cut","left":5,"right":7}}),
        ]);
        let s = scene(nodes).unwrap();
        let b = s.bodies[0].spatial.as_ref().unwrap();
        same(b.volume, 100. * total - i);
        assert!(b.faces.iter().all(|f| f.surface.source != 7));
    }
}

fn triad(radii: [f64; 3], mode: &str) -> Value {
    let mut v = crossing(radii[1], 90., 1., mode, false);
    v[0]["feature"]["radius"] = json!(radii[0]);
    v.as_array_mut().unwrap().extend([
        json!({"id":6,"feature":{"kind":"circle","radius":radii[2],"x":0,"y":0}}),
        json!({"id":7,"feature":{"kind":"extrude","profile":6,"height":100},"pose":{"pitch":90,"yaw":90,"y":-50}}),
        json!({"id":8,"feature":{"kind":"boolean","mode":mode,"left":5,"right":7,"preview_steps":16}})
    ]);
    v
}
#[test]
fn independent_axes_keep_conics_and_signed_volume() {
    let common = 8. * (2. - 2_f64.sqrt()) * 1000.;
    let full = 10000. * std::f64::consts::PI;
    let pair = 16000. / 3.;
    for (mode, expected) in [
        ("cut", full - 2. * pair + common),
        ("union", 3. * full - 3. * pair + common),
        ("intersect", common),
    ] {
        let mut nodes = triad([10.; 3], mode);
        nodes[4]["feature"]["exact"] = json!(true);
        nodes[7]["feature"]["exact"] = json!(true);
        for reverse in [false, true] {
            if reverse {
                if mode == "cut" {
                    continue;
                }
                nodes[7]["feature"]["left"] = json!(7);
                nodes[7]["feature"]["right"] = json!(5);
            }
            let s = scene(nodes.clone()).unwrap();
            let b = &s.bodies[0];
            let info = b.boolean_result.as_ref().unwrap();
            assert_eq!(info["quality"], "exact");
            assert!((b.analytic_volume.unwrap() / expected - 1.).abs() < 1e-8);
            assert_eq!(info["solid_count"], if mode == "cut" { 2 } else { 1 });
            let ids = b
                .spatial
                .as_ref()
                .unwrap()
                .faces
                .iter()
                .map(|f| f.surface.source)
                .collect::<BTreeSet<_>>();
            assert_eq!(ids, BTreeSet::from([2, 4, 7]));
        }
    }
}
#[test]
fn multiaxis_rollback_and_resolution() {
    let mut doc = Design::default();
    let mut nodes = triad([13., 8., 6.], "union");
    let load = |nodes: &Value| json!({"op":"load","nodes":nodes}).to_string();
    doc.edit(0, &load(&nodes), false).unwrap();
    let first = doc.step().unwrap();
    assert!(first.contains("B_SPLINE_CURVE_WITH_KNOTS"));
    nodes[7]["feature"]["exact"] = json!(true);
    assert!(doc
        .edit(1, &load(&nodes), false)
        .unwrap_err()
        .contains("Exact Boolean"));
    assert_eq!(doc.revision, 1);
    nodes[7]["feature"]["exact"] = json!(false);
    nodes[7]["feature"]["preview_steps"] = json!(48);
    doc.edit(1, &load(&nodes), false).unwrap();
    assert_eq!(doc.step().unwrap(), first);
}
#[test]
fn chart_display_edges_match() {
    fn key(p: P) -> [i64; 3] {
        p.map(|v| (v * 1e7).round() as i64)
    }
    for mode in ["union", "cut", "intersect"] {
        for nodes in [triad([13., 8., 6.], mode), clevis(true, mode)] {
            let s = scene(nodes).unwrap();
            let boundary = s.bodies[0].spatial.as_ref().unwrap();
            for n in [8, 32] {
                let mesh = boundary.mesh(n).unwrap();
                let mut edges = BTreeMap::new();
                for f in &mesh {
                    for i in 0..3 {
                        let (a, b) = (key(f[i]), key(f[(i + 1) % 3]));
                        *edges.entry((a, b)).or_insert(0) += 1;
                    }
                }
                for (&(a, b), &count) in &edges {
                    assert_eq!(count, 1);
                    assert_eq!(edges.get(&(b, a)), Some(&1), "{mode} {a:?} {b:?}");
                }
                assert!((volume(&mesh) / boundary.volume - 1.).abs() < 0.03);
            }
        }
    }
}

#[test]
fn rotated_third_drill_and_mixed_corner_keep_reference_volumes() {
    // Independent OCCT receipts in evidence/studio/boolean176.json.
    let mut nodes = triad([13., 8., 6.], "cut");
    let (s, c) = 68_f64.to_radians().sin_cos();
    let (u, v) = 71_f64.to_radians().sin_cos();
    nodes[6]["pose"] = json!({"pitch":68,"yaw":71,"x":3.-50.*s*v,"y":2.-50.*s*u,"z":4.-50.*c});
    let skew = scene(nodes).unwrap();
    let b = skew.bodies[0].spatial.as_ref().unwrap();
    assert!(b.bounded);
    assert!((b.volume / 46648.05465746181 - 1.).abs() < 1e-8);

    let mut v = json!([
        {"id":1,"feature":{"kind":"rectangle","x":0,"y":0,"width":60,"height":44}},
        {"id":2,"feature":{"kind":"extrude","profile":1,"height":40},"pose":{"z":-20}},
        {"id":3,"feature":{"kind":"fillet","body":2,"radius":6,"corner":0}}
    ]);
    for (r, pose) in [
        (10, json!({"z":-50})),
        (8, json!({"pitch":90,"x":-50})),
        (6, json!({"pitch":90,"yaw":90,"y":-50})),
    ] {
        let list = v.as_array_mut().unwrap();
        let i = list.len() + 1;
        list.extend([
            json!({"id":i,"feature":{"kind":"circle","radius":r,"x":0,"y":0}}),
            json!({"id":i+1,"feature":{"kind":"extrude","profile":i,"height":100},"pose":pose}),
            json!({"id":i+2,"feature":{"kind":"boolean","mode":"cut","left":i-1,"right":i+1}}),
        ]);
    }
    let s = scene(v).unwrap();
    let block = s.bodies[0].spatial.as_ref().unwrap();
    assert!(block.bounded && block.shells.len() == 1);
    assert!((block.volume / 80578.89995938964 - 1.).abs() < 1e-8);
    assert!((volume(&block.mesh(24).unwrap()) / block.volume - 1.).abs() < 0.005);
}

fn clevis(round: bool, mode: &str) -> Value {
    let mut nodes = crossing(4., 82., 1., mode, true);
    let segments = [(60,0),(44,90),(20,180),(24,-90),(20,180),(24,90),(20,180)]
        .into_iter().enumerate().map(|(i,(length, angle))| {
            json!({"length":length,"angle":angle,"sweep":if round && i==4 {-180} else {0}})
        }).collect::<Vec<_>>();
    nodes[0]["feature"] = json!({"kind":"path","x":-30,"y":-22,"segments":segments,"closing":0});
    nodes[1]["feature"]["height"] = json!(24);
    nodes[1]["pose"]["z"] = json!(-12);
    nodes[3]["pose"]["y"] = json!(10);
    nodes
}

#[test]
fn concave_fork_has_two_disjoint_pin_intersections() {
    let pi = std::f64::consts::PI;
    let overlap = 40. * pi * 16. / 82_f64.to_radians().sin();
    for round in [false, true] {
        let stock = 24. * (60. * 44. - 20. * 24. - if round { 50. * pi } else { 0. });
        for (mode, expected, count) in [
            ("cut", stock - overlap, 1),
            ("union", stock + 1600. * pi - overlap, 1),
            ("intersect", overlap, 2),
        ] {
            let mut nodes = clevis(round, mode);
            for reverse in [false, true] {
                if reverse {
                    if mode == "cut" {
                        continue;
                    }
                    nodes[4]["feature"]["left"] = json!(4);
                    nodes[4]["feature"]["right"] = json!(2);
                }
                let s = scene(nodes.clone()).unwrap();
                let info = s.bodies[0].boolean_result.as_ref().unwrap();
                assert_eq!(info["quality"], "exact");
                assert_eq!(info["solid_count"], count);
                assert!((info["volume_mm3"].as_f64().unwrap() / expected - 1.).abs() < 1e-8);
            }
        }
    }
}

#[test]
fn tiny_overlap_is_conserved_across_all_three_operations() {
    let pi = std::f64::consts::PI;
    for depth in [0.1, 0.01, 0.001, 0.0001] {
        let volume_at = |mode| {
            let mut nodes = crossing(6., 90., 1., mode, false);
            nodes[3]["pose"]["y"] = json!(16. - depth);
            scene(nodes).unwrap().bodies[0]
                .spatial
                .as_ref()
                .unwrap()
                .volume
        };
        let overlap = volume_at("intersect");
        assert!(overlap > 0.);
        // Measure the error against the tiny overlap, not the entire stock.
        for removed in [
            10000. * pi - volume_at("cut"),
            13600. * pi - volume_at("union"),
        ] {
            assert!(
                (removed / overlap - 1.).abs() < 0.001,
                "{depth}: {removed} vs {overlap}"
            );
        }
    }
}

#[test]
fn unresolved_contact_does_not_replace_the_last_valid_body() {
    let mut doc = Design::default();
    let mut nodes = crossing(6., 90., 1., "intersect", false);
    let load = |v: &Value| json!({"op":"load","nodes":v}).to_string();
    nodes[3]["pose"]["y"] = json!(15.99999);
    doc.edit(0, &load(&nodes), false).unwrap();
    let original = doc.step().unwrap();
    for offset in [15.99999999, 16., 16.0001] {
        nodes[3]["pose"]["y"] = json!(offset);
        assert!(doc.edit(1, &load(&nodes), false).is_err());
        assert_eq!(doc.revision, 1);
        assert_eq!(doc.step().unwrap(), original);
    }
}

#[test]
fn curved_slot_preview_has_no_folded_caps() {
    let s = scene(clevis(true, "cut")).unwrap();
    let shell = s.bodies[0].spatial.as_ref().unwrap();
    for resolution in [8, 24, 32] {
        let mesh = shell.mesh(resolution).unwrap();
        for triangle in mesh {
            let a = triangle[0];
            if (a[2].abs() - 12.).abs() < EPS && triangle.iter().all(|p| (p[2] - a[2]).abs() < EPS)
            {
                let normal = cross(sub(triangle[1], a), sub(triangle[2], a));
                assert!(normal[2] * a[2] > 0., "folded cap at {triangle:?}");
            }
        }
    }
}

fn crowns(mode: &str) -> Value {
    let roof = |id: u32, rim: i32, center: i32| {
        let net = (-1..=1)
            .map(|i| {
                (-1..=1)
                    .map(|j| {
                        [
                            i * 20,
                            j * 20,
                            if i == 0 && j == 0 { center } else { rim },
                            1,
                        ]
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let axis = json!({"degree":2,"knots":[0,0,0,1,1,1]});
        json!({"id":id,"feature":{"kind":"nurbs","patch":{"u":axis,"v":axis,"net":net,"steps":16}}})
    };
    json!([roof(1,5,25),roof(2,8,4),{"id":3,"feature":{"kind":"boolean","mode":mode,"left":1,"right":2,"exact":false}}])
}

#[test]
fn spline_regions_conserve_mass_and_share_edges() {
    let mut volumes = vec![];
    for mode in ["cut", "union", "intersect"] {
        let s = scene(crowns(mode)).unwrap();
        let b = &s.bodies[0];
        let report = b.boolean_result.as_ref().unwrap();
        assert_eq!(report["quality"], "fitted");
        assert_eq!(report["trim_loops"], 1);
        volumes.push(report["volume_mm3"].as_f64().unwrap());
        let mut edges = BTreeMap::new();
        for f in &b.mesh {
            let key = |p: P| p.map(|v| (v * 1e7).round() as i64);
            for i in 0..f.len() {
                *edges
                    .entry((key(f[i]), key(f[(i + 1) % f.len()])))
                    .or_insert(0) += 1;
            }
        }
        for (&(a, c), &n) in &edges {
            assert_eq!(n, 1);
            assert_eq!(edges.get(&(c, a)), Some(&1));
        }
    }
    close(volumes[0] + volumes[2], 1600. * (5. + 20. / 9.));
    close(volumes[1] + volumes[2], 1600. * (13. + 16. / 9.));
}

#[test]
fn spline_contacts_and_rejected_edits_preserve_design() {
    let mut doc = Design::default();
    let mut nodes = crowns("cut");
    let load = |v: &Value| json!({"op":"load","nodes":v}).to_string();
    doc.edit(0, &load(&nodes), false).unwrap();
    let step = doc.step().unwrap();
    assert_eq!(step.matches("RATIONAL_B_SPLINE_SURFACE").count(), 2);
    assert_eq!(step.matches("B_SPLINE_CURVE_WITH_KNOTS").count(), 4);
    nodes[0]["feature"]["patch"]["steps"] = json!(25);
    nodes[2]["feature"]["preview_steps"] = json!(32);
    doc.edit(1, &load(&nodes), false).unwrap();
    assert_eq!(doc.step().unwrap(), step);
    nodes[2]["feature"]["exact"] = json!(true);
    assert!(doc
        .edit(2, &load(&nodes), false)
        .unwrap_err()
        .contains("Exact Boolean"));
    // Both surfaces touch at the crown maximum. No positive material
    // remains above the plane. Intersection keeps the original roof.
    for row in nodes[1]["feature"]["patch"]["net"].as_array_mut().unwrap() {
        for p in row.as_array_mut().unwrap() {
            p[2] = json!(10)
        }
    }
    assert!(doc
        .edit(2, &load(&nodes), false)
        .unwrap_err()
        .contains("Empty"));
    assert_eq!(doc.revision, 2);
    assert_eq!(doc.step().unwrap(), step);
    nodes[2]["feature"]["mode"] = json!("intersect");
    let s = scene(nodes.clone()).unwrap();
    let info = s.bodies[0].boolean_result.as_ref().unwrap();
    assert_eq!(info["quality"], "exact");
    close(
        info["volume_mm3"].as_f64().unwrap(),
        1600. * (5. + 20. / 9.),
    );
    nodes[1]["feature"] = nodes[0]["feature"].clone();
    assert_eq!(scene(nodes.clone()).unwrap().bodies.len(), 1);
    nodes[2]["feature"]["mode"] = json!("cut");
    assert!(scene(nodes).is_err());
}

#[test]
fn cylinder_contacts_distinguish_a_point_from_a_gap() {
    for (y, status, count) in [
        (16., "touching", 2),
        (16.0001, "disjoint", 2),
        (15.99999, "solid", 1),
    ] {
        let mut nodes = crossing(6., 90., 1., "union", false);
        nodes[3]["pose"]["y"] = json!(y);
        let s = scene(nodes).unwrap();
        let info = s.bodies[0].boolean_result.as_ref().unwrap();
        assert_eq!(info["status"], status);
        assert_eq!(info["solid_count"], count);
    }
}

#[test]
fn subgrid_lens_survives_refinement_and_operand_reversal() {
    // On a 40 mm square the gap is 50 (1-X²)(1-Y²) - 49.997,
    // X=x/20 and Y=y/20. Neither staggered lattice enters the lens.
    let mut nodes = crowns("cut");
    nodes[0]["feature"]["patch"]["net"][1][1][2] = json!(205);
    for row in nodes[1]["feature"]["patch"]["net"].as_array_mut().unwrap() {
        for p in row.as_array_mut().unwrap() {
            p[2] = json!(54.997);
        }
    }
    let mut doc = Design::default();
    let load = |v: &Value| json!({"op":"load","nodes":v}).to_string();
    doc.edit(0, &load(&nodes), false).unwrap();
    let step = doc.step().unwrap();
    let report = |v: &Value| {
        scene(v.clone()).unwrap().bodies[0]
            .boolean_result
            .clone()
            .unwrap()
    };
    let cut = report(&nodes);
    assert_eq!(cut["trim_loops"], 1);
    assert_eq!(cut["quality"], "fitted");
    let volume = cut["volume_mm3"].as_f64().unwrap();
    assert!((volume / 0.00011309790102545 - 1.).abs() < 1e-5, "{volume}");
    nodes[2]["feature"]["preview_steps"] = json!(32);
    doc.edit(1, &load(&nodes), false).unwrap();
    assert_eq!(step, doc.step().unwrap());
    nodes[2]["feature"]["exact"] = json!(true);
    assert!(doc
        .edit(2, &load(&nodes), false)
        .unwrap_err()
        .contains("Exact Boolean"));
    assert_eq!(step, doc.step().unwrap());
    nodes[2]["feature"]["exact"] = json!(false);
    nodes[2]["feature"]["mode"] = json!("union");
    let union = report(&nodes);
    nodes[2]["feature"]["left"] = json!(2);
    nodes[2]["feature"]["right"] = json!(1);
    let reverse = report(&nodes);
    assert_eq!(reverse["trim_loops"], 1);
    for result in [union, reverse] {
        let excess = result["volume_mm3"].as_f64().unwrap() - 1600. * 54.997;
        assert!((excess - volume).abs() < 1e-9);
    }
}

#[test]
fn split_lens_keeps_shared_trims_and_rejects_ambiguous_edits() {
    let mut nodes = crowns("cut");
    let volume = |value: Value| {
        let s = scene(value).unwrap();
        let r = s.bodies[0].boolean_result.as_ref().unwrap();
        assert_eq!(r["quality"], "fitted");
        r["volume_mm3"].as_f64().unwrap()
    };
    let whole = volume(nodes.clone());
    nodes.as_array_mut().unwrap().extend([
        json!({"id":4,"feature":{"kind":"rectangle","x":20,"y":0,"width":40,"height":60}}),
        json!({"id":5,"feature":{"kind":"extrude","profile":4,"height":50},"pose":{"z":-5,"yaw":27,"x":3}}),
        json!({"id":6,"feature":{"kind":"boolean","left":3,"right":5,"mode":"cut","exact":false,"preview_steps":8}})
    ]);
    let keep = volume(nodes.clone());
    nodes[5]["feature"]["mode"] = json!("intersect");
    let other = volume(nodes.clone());
    close(whole, keep + other);
    assert!(keep > other && other > 0.);
    let load = |v: &Value| json!({"op":"load","nodes":v}).to_string();
    let mut doc = Design::default();
    doc.edit(0, &load(&nodes), false).unwrap();
    let before = doc.step().unwrap();
    assert_eq!(before.matches("B_SPLINE_CURVE_WITH_KNOTS").count(), 6);
    assert_eq!(before.matches("RATIONAL_B_SPLINE_SURFACE").count(), 2);
    nodes[5]["feature"]["preview_steps"] = json!(32);
    doc.edit(1, &load(&nodes), false).unwrap();
    assert_eq!(before, doc.step().unwrap());
    nodes[5]["feature"]["exact"] = json!(true);
    assert!(doc
        .edit(2, &load(&nodes), false)
        .unwrap_err()
        .contains("Exact Boolean"));
    nodes[5]["feature"]["exact"] = json!(false);
    nodes[4]["feature"]["height"] = json!(12);
    assert!(doc.edit(2, &load(&nodes), false).is_err());
    assert_eq!(before, doc.step().unwrap());
}

#[test]
fn ruled_spline_rejects_crossed_and_warped_sections() {
    let node = |points: [[i32; 2]; 5]| {
        let net = points.map(|[x, y]| [[x, y, 0, 1], [x, y, 8, 1]]);
        json!([{"id":1,"feature":{"kind":"nurbs","patch":{"steps":8,"net":net,
            "u":{"degree":1,"knots":[-1,0,0.25,0.5,0.75,1,2]},
            "v":{"degree":1,"knots":[0,0,1,1]}}}}])
    };
    let mut square = node([[0, 0], [10, 0], [10, 10], [0, 10], [0, 0]]);
    close(
        scene(square.clone()).unwrap().bodies[0]
            .analytic_volume
            .unwrap(),
        800.,
    );
    square[0]["feature"]["patch"]["net"][2][1][0] = json!(12);
    assert!(scene(square).is_err());
    assert!(scene(node([[0, 0], [10, 10], [10, 0], [0, 10], [0, 0]])).is_err());
}

#[test]
fn freeform_arrangement_preserves_provenance_and_mass() {
    let mut nodes = crowns("cut");
    nodes.as_array_mut().unwrap().extend([
        json!({"id":4,"feature":{"kind":"rectangle","x":0,"y":0,"width":8,"height":6}}),
        json!({"id":5,"feature":{"kind":"extrude","profile":4,"height":42},"pose":{"z":-4}}),
        json!({"id":6,"feature":{"kind":"boolean","left":3,"right":5,"mode":"intersect","exact":false}})
    ]);
    let expected = 48. * (6. * (1. - 16. / 1200.) * (1. - 9. / 1200.) - 3.);
    let check = |nodes: Value, volume: f64, ids: Value| {
        let s = scene(nodes).unwrap();
        let r = s.bodies[0].boolean_result.as_ref().unwrap();
        assert_eq!(r["quality"], "fitted");
        assert_eq!(r["surfaces"], ids);
        close(r["volume_mm3"].as_f64().unwrap(), volume);
    };
    check(nodes.clone(), expected, json!([1, 2, 5]));
    nodes.as_array_mut().unwrap().extend([
        json!({"id":7,"feature":{"kind":"circle","x":0,"y":0,"radius":1.5}}),
        json!({"id":8,"feature":{"kind":"extrude","profile":7,"height":72},"pose":{"z":-36}}),
        json!({"id":9,"feature":{"kind":"boolean","left":6,"right":8,"mode":"cut","exact":false}}),
    ]);
    let square = 1.5_f64.powi(2);
    let disk = std::f64::consts::PI
        * square
        * (6. * (1. - square / 800. + square * square / (24. * 400. * 400.)) - 3.);
    check(nodes, expected - disk, json!([1, 2, 5, 8]));
}

#[test]
fn open_freeform_seam_is_symmetric_and_atomic() {
    let mut nodes = crowns("cut");
    for (i, slope) in [(0usize, 0.15), (1usize, -0.15)] {
        for row in nodes[i]["feature"]["patch"]["net"].as_array_mut().unwrap() {
            for p in row.as_array_mut().unwrap() {
                let x = p[0].as_f64().unwrap();
                let z = if x == 0. && p[1] == 0 { 18. } else { 9. };
                p[2] = json!(z + slope * x);
            }
        }
    }
    let mut doc = Design::default();
    let load = |nodes: &Value| json!({"op":"load","nodes":nodes}).to_string();
    doc.edit(0, &load(&nodes), false).unwrap();
    let before = doc.step().unwrap();
    assert_eq!(before.matches("RATIONAL_B_SPLINE_SURFACE").count(), 2);
    nodes[2]["feature"]["exact"] = json!(true);
    assert!(doc.edit(1, &load(&nodes), false).is_err());
    assert_eq!(before, doc.step().unwrap());
    nodes[2]["feature"]["exact"] = json!(false);
    nodes[2]["feature"]["left"] = json!(2);
    nodes[2]["feature"]["right"] = json!(1);
    let reversed = scene(nodes).unwrap();
    close(
        reversed.bodies[0].boolean_result.as_ref().unwrap()["volume_mm3"]
            .as_f64()
            .unwrap(),
        2400.,
    );
}

#[test]
fn knot_edit_preserves_weighted_step_and_history() {
    let mut node = crowns("cut")[0].clone();
    node["feature"]["patch"]["net"][1][1][3] = json!(1.7);
    node["feature"]["patch"]["steps"] = json!(24);
    node["pose"] = json!({"roll":17,"pitch":24,"yaw":-33,"z":7});
    let mut doc = Design::default();
    let before = scene(json!([node])).unwrap();
    doc.edit(0, &json!({"op":"add","node":node}).to_string(), false)
        .unwrap();
    let start = doc.step().unwrap();
    let insert =
        |axis: &str, t: f64| json!({"op":"insert_knot","axis":axis,"value":t,"id":1}).to_string();
    let first = insert("u", 0.4);
    doc.edit(1, &first, true).unwrap();
    assert_eq!(doc.step().unwrap(), start);
    doc.edit(1, &first, false).unwrap();
    let mid = doc.step().unwrap();
    doc.edit(2, &insert("v", 0.7), false).unwrap();
    let refined = doc.step().unwrap();
    assert_ne!(start, refined);
    let imported: Value = serde_json::from_str(&Design::import_step(&refined).unwrap()).unwrap();
    let patch = &imported["nodes"][0]["feature"]["patch"];
    assert_eq!(patch["u"]["knots"][3], json!(0.4));
    assert_eq!(patch["v"]["knots"][3], json!(0.7));
    let reopened = scene(imported["nodes"].clone()).unwrap();
    for (a, b) in before.bodies[0]
        .mesh
        .iter()
        .flatten()
        .zip(reopened.bodies[0].mesh.iter().flatten())
    {
        assert!(norm(sub(*a, *b)) < 1e-7)
    }
    doc.edit(3, r#"{"op":"undo"}"#, false).unwrap();
    assert_eq!(mid, doc.step().unwrap());
    doc.edit(4, r#"{"op":"redo"}"#, false).unwrap();
    assert_eq!(refined, doc.step().unwrap());
    doc.edit(5, &first, false).unwrap();
    let stable = doc.step().unwrap();
    for invalid in [
        first,
        insert("w", 0.2),
        insert("v", 0.),
        insert("v", 1.),
        insert("u", 0.4 + 1e-12),
    ] {
        assert!(doc.edit(6, &invalid, false).is_err());
        assert_eq!(stable, doc.step().unwrap());
    }
    assert_eq!(doc.revision, 6);
}

fn section_fixture(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/sections")
        .join(format!("{name}.json"));
    serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()["nodes"].take()
}

#[test]
fn moving_sections_keep_both_ends_and_cavity_orientation() {
    let mut nodes = section_fixture("boss");
    let pi = std::f64::consts::PI;
    for (z, extra) in [(1., 93.), (-1., (217. + 61.) / 3.)] {
        nodes[4]["pose"]["z"] = json!(z);
        for (left, right) in [(2, 5), (5, 2)] {
            nodes[5]["feature"]["left"] = json!(left);
            nodes[5]["feature"]["right"] = json!(right);
            let s = scene(nodes.clone()).unwrap();
            let result = s.bodies[0].boolean_result.as_ref().unwrap();
            assert_eq!(result["quality"], "exact");
            close(result["volume_mm3"].as_f64().unwrap(), 12000. + pi * extra);
        }
    }
    let mut doc = Design::default();
    let load = |nodes| json!({"op":"load","nodes":nodes}).to_string();
    doc.edit(0, &load(section_fixture("void")), false).unwrap();
    let step = doc.step().unwrap();
    assert!(step.contains("BREP_WITH_VOIDS"));
    let mut bad = section_fixture("void");
    bad[4]["pose"]["x"] = json!(38);
    assert!(doc.edit(1, &load(bad), false).is_err());
    assert_eq!(doc.step().unwrap(), step);
}

#[test]
fn independently_sized_prism_vertices_and_tilted_mesh_budget() {
    let mut nodes = section_fixture("corners");
    let s = scene(nodes.clone()).unwrap();
    assert!(s.bodies[0].spline_step);
    for radii in [
        json!([2, 3]),
        json!([1, 3, 4, 5, 3, 4]),
        json!([2, 3, 4, 35, 3, 4]),
    ] {
        nodes[2]["feature"]["axial_radii"] = radii;
        assert!(scene(nodes.clone()).is_err());
    }
    let mut mesh = section_fixture("tilted");
    let body = scene(mesh.clone()).unwrap().bodies.remove(0);
    assert_eq!(body.boolean_result.unwrap()["quality"], "reconstructed");
    close(
        body.recovered_supports[&3]["max_error_mm"]
            .as_f64()
            .unwrap(),
        6. * (1. - (std::f64::consts::PI / 16.).cos()),
    );
    mesh[2]["feature"]["cylinder_tolerance_mm"] = json!(0.01);
    assert!(scene(mesh).is_err());
}

#[test]
fn assembly180_shaft() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/assembly180/shaft.forma.json"
    ))
    .unwrap();
    let nodes = fixture["nodes"].clone();
    let s = scene(nodes.clone()).unwrap();
    let shaft = s.bodies.iter().find(|b| b.id == 10).unwrap();
    assert!(norm(centre(shaft.bounds)) < 1e-6);
    assert!(norm(sub(shaft.frame[2], [0.48, 0.36, 0.8])) < 1e-8);
    assert_eq!(json!(s.solver)["dof"], 1);
    assert!(s.clashes.is_empty(), "{:?}", json!(s.clashes));
    let mut manual = Design::default();
    let mut guided = Design::default();
    let run = |doc: &mut Design, rev, cmd: Value, preview| {
        doc.edit(rev, &cmd.to_string(), preview)
            .map(|s| serde_json::from_str::<Value>(&s).unwrap())
    };
    let mut parts = nodes;
    let graph = parts.as_array_mut().unwrap().pop().unwrap();
    let manual_result = run(
        &mut manual,
        0,
        json!({"op":"load","nodes":fixture["nodes"]}),
        false,
    )
    .unwrap();
    run(&mut guided, 0, json!({"op":"load","nodes":parts}), false).unwrap();
    let mut proposal = json!({"op":"solve","id":11,"grounded":[5,8],"constraints":graph["feature"]["constraints"]});
    let preview = run(&mut guided, 1, proposal.clone(), true).unwrap();
    assert_eq!(preview["scene"], manual_result["scene"]);
    let accepted = run(&mut guided, 1, proposal.clone(), false).unwrap();
    assert_eq!(preview["scene"], accepted["scene"]);
    assert_eq!(manual.step().unwrap(), guided.step().unwrap());
    proposal["constraints"].as_array_mut().unwrap().reverse();
    proposal["grounded"] = json!([8, 5]);
    let reordered = run(&mut guided, 2, proposal.clone(), false).unwrap();
    let report = &reordered["scene"]["solver"];
    assert_eq!(report["mates"][0]["source"], "rear-bore");
    assert_eq!(report["dof"], 1);
    for mate in report["mates"].as_array().unwrap() {
        assert!(mate["max_mm"].as_f64().unwrap() <= 1e-6);
        assert!(mate["max_angular_error"].as_f64().unwrap() <= 1e-8);
    }
    let moved = build(&guided.nodes).unwrap();
    let other = moved.bodies.iter().find(|b| b.id == 10).unwrap();
    assert!(norm(centre(other.bounds)) < 1e-6);
    for (a, b) in shaft.frame.iter().zip(other.frame) {
        assert!(norm(sub(*a, b)) < 1e-8);
    }
    let step = guided.step().unwrap();
    let mut bad = proposal.clone();
    bad["constraints"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"plane","a":5,"b":10,"value":22,"source":"wrong-stop"}));
    for preview in [true, false] {
        let error = run(&mut guided, 3, bad.clone(), preview).unwrap_err();
        assert!(
            error.contains("wrong-stop") && error.contains("axial-stop"),
            "{error}"
        );
    }
    bad["constraints"][3]["source"] = json!("front-bore");
    assert!(run(&mut guided, 3, bad, false)
        .unwrap_err()
        .contains("duplicate"));
    assert_eq!(guided.revision, 3);
    assert_eq!(guided.step().unwrap(), step);
    proposal["constraints"][2]["value"] = json!(22);
    run(&mut guided, 3, proposal, false).unwrap();
    let moved = build(&guided.nodes).unwrap();
    let shifted = moved.bodies.iter().find(|b| b.id == 10).unwrap();
    assert!(norm(sub(centre(shifted.bounds), [0.96, 0.72, 1.6])) < 1e-6);
}

#[test]
fn assembly180_fork() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/assembly180/fork.forma.json"
    ))
    .unwrap();
    let mut nodes = fixture["nodes"].clone();
    let check = |nodes: &Value, targets: [f64; 3], dof| {
        let s = scene(nodes.clone()).unwrap();
        let r = json!(s.solver);
        assert_eq!(r["dof"], json!(dof), "{r}");
        assert!(s.clashes.is_empty());
        let mates = r["mates"].as_array().unwrap();
        for m in mates {
            assert_eq!(m["redundant"], m["source"] == "extra-guide", "{r}");
        }
        for (name, x) in ["lift", "left", "right"].into_iter().zip(targets) {
            let m = mates.iter().find(|m| m["source"] == name).unwrap();
            close(m["coordinate"].as_f64().unwrap(), x);
        }
        for (id, side, angle) in [(5, -1., targets[1]), (6, 1., targets[2])] {
            let arm = s.bodies.iter().find(|b| b.id == id).unwrap();
            let (sin, cos) = angle.to_radians().sin_cos();
            assert!(
                norm(sub(
                    centre(arm.bounds),
                    [side * (15. + 6. * cos), side * 6. * sin, 4. + targets[0]]
                )) < 1e-5
            );
            assert!(norm(sub(arm.frame[0], [cos, sin, 0.])) < 1e-7);
        }
    };
    for targets in [
        [8., -30., 45.],
        [4., -60., -30.],
        [12., 30., 60.],
        [7., 0., 0.],
    ] {
        for (i, x) in targets.iter().enumerate() {
            nodes[6]["feature"]["constraints"][i]["drive"] = json!(x);
        }
        check(&nodes, targets, 0);
        let mut reversed = nodes.clone();
        reversed[6]["feature"]["constraints"]
            .as_array_mut()
            .unwrap()
            .reverse();
        check(&reversed, targets, 0);
    }
    let mut bad = nodes.clone();
    bad[6]["feature"]["constraints"][3]["limits"] = json!([0, 1]);
    assert!(scene(bad).is_err());
    for (index, limits) in [
        (0, json!([9, 4])),
        (1, json!([-181, 30])),
        (2, json!([1, 30])),
    ] {
        let mut bad = nodes.clone();
        bad[6]["feature"]["constraints"][index]["limits"] = limits;
        assert!(scene(bad).is_err());
    }
    for i in 0..3 {
        nodes[6]["feature"]["constraints"][i]
            .as_object_mut()
            .unwrap()
            .remove("drive");
    }
    check(&nodes, [6., 0., 0.], 3);
    nodes[6]["feature"]["constraints"]
        .as_array_mut()
        .unwrap()
        .pop();
    check(&nodes, [6., 0., 0.], 3);
    nodes[6]["feature"]["constraints"][0]["limits"] = json!([4, 6]);
    check(&nodes, [6., 0., 0.], 3);
    nodes[6]["feature"]["constraints"][0]["limits"] = json!([6, 6]);
    check(&nodes, [6., 0., 0.], 2);
}

#[test]
fn assembly180_free_joints_recover_and_failed_drives_roll_back() {
    let mut nodes = json!([
        {"id":1,"feature":{"kind":"rectangle","x":0,"y":0,"width":6,"height":2}},
        {"id":2,"feature":{"kind":"extrude","profile":1,"height":2}},
        {"id":3,"feature":{"kind":"extrude","profile":1,"height":2},"pose":{"z":15}},
        {"id":4,"feature":{"kind":"assembly","grounded":[2],"constraints":[
            {"source":"axis","kind":"prismatic","a":2,"b":3,"limits":[4,10]}
        ]}}
    ]);
    let mut doc = Design::default();
    for (kind, z, yaw, expected, bad) in [
        ("prismatic", 15, 0, 10., 11.),
        ("prismatic", 2, 0, 4., 3.),
        ("revolute", 5, -75, -30., -31.),
        ("revolute", 5, 70, 30., 31.),
        ("revolute", 5, 179, 30., 31.),
    ] {
        nodes[2]["pose"] = json!({"z":z,"yaw":yaw});
        nodes[3]["feature"]["constraints"][0] = if kind == "prismatic" {
            json!({"source":"axis","kind":kind,"a":2,"b":3,"limits":[4,10]})
        } else {
            json!({"source":"axis","kind":kind,"a":2,"b":3,"p":[0,0,5],"limits":[-30,30]})
        };
        let reply = doc
            .edit(
                doc.revision,
                &json!({"op":"load","nodes":nodes}).to_string(),
                false,
            )
            .unwrap();
        let r = serde_json::from_str::<Value>(&reply).unwrap()["scene"]["solver"].clone();
        assert_eq!(r["dof"], 1);
        close(r["mates"][0]["coordinate"].as_f64().unwrap(), expected);
        let step = doc.step().unwrap();
        let rev = doc.revision;
        let mut graph = nodes[3]["feature"]["constraints"].clone();
        graph[0]["drive"] = json!(bad);
        let cmd = json!({"op":"solve","id":4,"grounded":[2],"constraints":graph});
        for preview in [true, false] {
            assert!(doc
                .edit(rev, &cmd.to_string(), preview)
                .unwrap_err()
                .contains("axis"));
        }
        assert_eq!(doc.revision, rev);
        assert_eq!(doc.step().unwrap(), step);
    }
}

#[test]
fn assembly180_local_axis_and_duplicate_joint() {
    // Both local Z axes point along world X. Twist rotates world Y toward Z.
    let mut nodes = json!([
        {"id":1,"feature":{"kind":"rectangle","x":0,"y":0,"width":6,"height":2}},
        {"id":2,"feature":{"kind":"extrude","profile":1,"height":2},"pose":{"pitch":90}},
        {"id":3,"feature":{"kind":"extrude","profile":1,"height":2},"pose":{"pitch":90,"x":5}},
        {"id":4,"feature":{"kind":"assembly","grounded":[2],"constraints":[
            {"source":"pin","kind":"revolute","a":2,"b":3,"p":[0,0,5],"limits":[-80,10],"drive":-45},
            {"source":"spare","kind":"revolute","a":2,"b":3,"p":[0,0,5]}
        ]}}
    ]);
    for _ in 0..2 {
        let s = scene(nodes.clone()).unwrap();
        let r = json!(s.solver);
        assert_eq!(r["dof"], 0);
        for m in r["mates"].as_array().unwrap() {
            assert_eq!(m["redundant"], m["source"] == "spare");
        }
        let h = std::f64::consts::FRAC_1_SQRT_2;
        assert!(norm(sub(s.bodies[1].frame[1], [0., h, -h])) < 1e-7);
        nodes[3]["feature"]["constraints"]
            .as_array_mut()
            .unwrap()
            .reverse();
    }
    // This mate adds no independent equality rows but its stop still matters.
    nodes[3]["feature"]["constraints"][1]["limits"] = json!([0, 20]);
    let error = scene(nodes).err().unwrap();
    assert!(error.contains("pin") && error.contains("spare"), "{error}");
}

#[test]
fn assembly180_interface_rebuild() {
    let mut doc = Design::default();
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/assembly180/interface.forma.json"
    ))
    .unwrap();
    let run = |doc: &mut Design, cmd: Value, preview| {
        doc.edit(doc.revision, &cmd.to_string(), preview)
            .map(|s| serde_json::from_str::<Value>(&s).unwrap())
    };
    let check = |reply: &Value, target: P| {
        let s = &reply["scene"];
        assert_eq!(s["solver"]["dof"], 1);
        let bounds: [P; 2] = serde_json::from_value(s["bodies"][1]["bounds"].clone()).unwrap();
        assert!(norm(sub(centre(bounds), target)) < 1e-6, "{bounds:?}");
        assert_eq!(s["clashes"], json!([]));
    };
    let load = |nodes: Value| json!({"op":"load","nodes":nodes});
    let set = |id, field: &str, value| json!({"op":"set","id":id,"field":field,"value":value});
    check(
        &run(&mut doc, load(fixture["nodes"].clone()), false).unwrap(),
        [3., 2., 5.],
    );
    let shift = set(3, "/feature/x", -4);
    check(&run(&mut doc, shift.clone(), true).unwrap(), [-4., 2., 5.]);
    assert_eq!(doc.revision, 1);
    let moved = run(&mut doc, shift, false).unwrap();
    check(&moved, [-4., 2., 5.]);
    let mut graph = moved["nodes"][7]["feature"]["constraints"].clone();
    graph.as_array_mut().unwrap().push(json!({"kind":"plane","source":"base-stop","a":5,"b":7,"ref_a":"start","ref_b":"start","value":-3}));
    let solve =
        |constraints: Value| json!({"op":"solve","id":8,"grounded":[5],"constraints":constraints});
    run(&mut doc, solve(graph.clone()), false).unwrap();
    let accepted = doc.step().unwrap();
    let resize = set(2, "/feature/height", 12);
    for preview in [true, false] {
        let error = run(&mut doc, resize.clone(), preview).unwrap_err();
        assert!(
            error.contains("isolated conflict")
                && error.contains("shoulder")
                && error.contains("base-stop")
                && !error.contains("pin-guide"),
            "{error}"
        );
    }
    assert_eq!(doc.revision, 3);
    assert_eq!(doc.step().unwrap(), accepted);
    // Remove only the overconstraint, retry the same edit, then resume
    // from serialized nodes. The original point offsets must not accumulate.
    graph.as_array_mut().unwrap().pop();
    run(&mut doc, solve(graph), false).unwrap();
    let resized = run(&mut doc, resize, false).unwrap();
    check(&resized, [-4., 2., 9.]);
    let step = doc.step().unwrap();
    check(
        &run(&mut doc, json!({"op":"undo"}), false).unwrap(),
        [-4., 2., 5.],
    );
    check(
        &run(&mut doc, json!({"op":"redo"}), false).unwrap(),
        [-4., 2., 9.],
    );
    let mut reopened = Design::default();
    check(
        &run(&mut reopened, load(resized["nodes"].clone()), false).unwrap(),
        [-4., 2., 9.],
    );
    assert_eq!(reopened.step().unwrap(), step);
    let error = run(&mut reopened, set(3, "/feature/x", 15), false).unwrap_err();
    assert!(
        error.contains("pin-guide") && error.contains("missing circular bore"),
        "{error}"
    );
    let mut multiple = resized["nodes"].clone();
    multiple[4]["feature"]["left"] = json!(11);
    multiple.as_array_mut().unwrap().splice(4..4,[
        json!({"id":9,"feature":{"kind":"circle","x":7,"y":2,"radius":2}}),
        json!({"id":10,"feature":{"kind":"extrude","profile":9,"height":20},"pose":{"z":-2}}),
        json!({"id":11,"feature":{"kind":"boolean","mode":"cut","left":2,"right":10,"exact":true}}),
    ]);
    let error = run(&mut reopened, load(multiple), false).unwrap_err();
    assert!(error.contains("ambiguous circular bore"), "{error}");
    assert_eq!(reopened.revision, 1);
    assert_eq!(reopened.step().unwrap(), step);
    check(
        &run(&mut reopened, set(3, "/feature/x", 1), false).unwrap(),
        [1., 2., 9.],
    );
}

#[test]
fn assembly180_rotated_datum_keeps_authored_points() {
    let mut nodes = json!([
        {"id":1,"feature":{"kind":"rectangle","x":3,"y":0,"width":8,"height":8}},
        {"id":2,"feature":{"kind":"extrude","profile":1,"height":4},"pose":{"pitch":30,"yaw":45,"x":10,"y":9,"z":20}},
        {"id":3,"feature":{"kind":"extrude","profile":1,"height":2}},
        {"id":4,"feature":{"kind":"assembly","grounded":[2],"constraints":[
            {"source":"mount","kind":"fixed","a":2,"b":3,"ref_a":"datum","ref_b":"start","p":[4,-2,10],"q":[1,0,0]}
        ]}}
    ]);
    let (s, c) = 30f64.to_radians().sin_cos();
    let x = 3. * c + 11. * s;
    let h = std::f64::consts::FRAC_1_SQRT_2;
    let target = [
        10. + h * (x + 2.),
        9. + h * (x - 2.),
        20. + 11. * c - 3. * s,
    ];
    for offset in [3, -4] {
        nodes[0]["feature"]["x"] = json!(offset);
        let scene = scene(nodes.clone()).unwrap();
        assert!(norm(sub(centre(scene.bodies[1].bounds), target)) < 1e-5);
        assert_eq!(json!(scene.solver)["dof"], 0);
    }
}

#[test]
fn assembly180_motion_rejects_unsupported_graphs() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/assembly180/fork.forma.json"
    ))
    .unwrap();
    let mut doc = Design::default();
    let load = |doc: &mut Design, nodes: &Value| {
        doc.edit(
            doc.revision,
            &json!({"op":"load","nodes":nodes}).to_string(),
            false,
        )
        .unwrap();
    };
    let mut nodes = fixture["nodes"].clone();
    load(&mut doc, &nodes);
    let home = doc.step().unwrap();
    let model: Value = serde_json::from_str(&doc.joint_model().unwrap()).unwrap();
    assert_eq!(model["joints"].as_array().unwrap().len(), 3);
    assert_eq!(doc.step().unwrap(), home);
    nodes[6]["feature"]["constraints"][0]["drive"] = json!(null);
    load(&mut doc, &nodes);
    assert!(doc
        .joint_model()
        .unwrap_err()
        .contains("requires limits and a drive"));
    let mut nodes = fixture["nodes"].clone();
    let mut duplicate = nodes[6]["feature"]["constraints"][1].clone();
    duplicate["source"] = json!("duplicate");
    nodes[6]["feature"]["constraints"]
        .as_array_mut()
        .unwrap()
        .push(duplicate);
    load(&mut doc, &nodes);
    assert!(doc.joint_model().unwrap_err().contains("one parent"));
    let mut nodes = fixture["nodes"].clone();
    nodes[6]["feature"]["constraints"][3] =
        json!({"kind":"parallel","a":2,"b":3,"u":[1,0,0],"v":[1,0,0]});
    load(&mut doc, &nodes);
    assert!(doc.joint_model().unwrap_err().contains("Parallel guide"));
    let mut nodes = fixture["nodes"].clone();
    nodes[6]["feature"]["constraints"][0]["limits"] = json!([1, 12]);
    nodes[6]["feature"]["constraints"][0]["drive"] = json!(1);
    load(&mut doc, &nodes);
    assert!(doc.joint_model().unwrap_err().contains("interference"));
}

#[test]
fn assembly180_four_bar_drives_one_hinge_and_closes_the_passive_pin() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/assembly180/four-bar.forma.json"
    ))
    .unwrap();
    let mut nodes = fixture["nodes"].clone();
    let mut doc = Design::default();
    let load = |doc: &mut Design, nodes: &Value| {
        let result = doc
            .edit(
                doc.revision,
                &json!({"op":"load","nodes":nodes}).to_string(),
                false,
            )
            .unwrap();
        serde_json::from_str::<Value>(&result).unwrap()["scene"]["solver"]["dof"].clone()
    };
    for angle in [35, 52, 74, 103] {
        let pins = nodes[29]["feature"]["constraints"].as_array_mut().unwrap();
        pins.reverse();
        let drive = pins.iter().position(|c| c["source"] == "crank").unwrap();
        pins[drive]["drive"] = json!(angle);
        assert_eq!(load(&mut doc, &nodes), 0);
        let model: Value = serde_json::from_str(&doc.joint_model().unwrap()).unwrap();
        assert_eq!(model["joints"].as_array().unwrap().len(), 1);
        assert_eq!(model["joints"][0]["index"], drive);
        assert_eq!(model["joints"][0]["body"], 15);
        let xml = model["xml"].as_str().unwrap();
        assert_eq!(xml.matches("<joint ").count(), 3);
        assert_eq!(xml.matches("<connect ").count(), 1);
        assert_eq!(xml.matches("<position ").count(), 1);
        let theta = (angle as f64).to_radians();
        let center: P = serde_json::from_value(model["frames"]["29"]["p"].clone()).unwrap();
        assert!(norm(sub(center, [36. * theta.cos(), 36. * theta.sin(), 19.])) < 1e-5);
    }
    nodes[29]["feature"]["constraints"][0]
        .as_object_mut()
        .unwrap()
        .remove("drive");
    assert_eq!(load(&mut doc, &nodes), 1);
    assert!(doc.joint_model().unwrap_err().contains("one driven"));
    // Never silently discard a second joint's stop.
    nodes[29]["feature"]["constraints"][0]["drive"] = json!(52);
    nodes[29]["feature"]["constraints"][1]["limits"] = json!([35, 103]);
    assert_eq!(load(&mut doc, &nodes), 0);
    assert!(doc.joint_model().unwrap_err().contains("three free pins"));
}
