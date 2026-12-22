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
