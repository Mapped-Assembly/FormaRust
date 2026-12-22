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
