use forma_core::workbench::{solid_asset::author, Design};
use serde_json::{json, Value};
use std::f64::consts::PI;

#[test]
fn union_accounts_for_overlap_at_an_offset() {
    let spec = json!({
        "schema_id":"forma.solid-asset/1",
        "operations":[
            {"shape":"box","size":{"x_mm":20,"y_mm":10,"z_mm":4},"center":{"x_mm":30,"z_mm":-5}},
            {"shape":"box","size":{"x_mm":10,"y_mm":10,"z_mm":4},"center":{"x_mm":40,"z_mm":-5}}
        ]
    });
    let asset = author(spec.to_string().as_bytes()).unwrap();
    let g = &asset.receipt["geometry"];
    assert_eq!(g["solid_count"], 1);
    assert_eq!(g["bounds_min_xyz_mm"], json!([20., -5., -7.]));
    assert_eq!(g["bounds_max_xyz_mm"], json!([45., 5., -3.]));
    assert!((g["volume_mm3"].as_f64().unwrap() - 1000.).abs() < 1e-8);
}
fn plate() -> Value {
    json!({
        "schema_id":"forma.solid-asset/1",
        "operations":[
            {"shape":"box", "size":{"x_mm":100, "y_mm":60, "z_mm":12}, "center":{"z_mm":6}},
            {"shape":"cylinder", "operation":"cut", "size":{"x_mm":10, "y_mm":10, "z_mm":14}, "center":{"x_mm":-25, "z_mm":6}},
            {"shape":"box", "operation":"cut", "size":{"x_mm":20, "y_mm":16, "z_mm":6}, "center":{"x_mm":20, "z_mm":11}}
        ]
    })
}

#[test]
fn plate_reopens_and_regenerates_after_edit() {
    let mut spec = plate();
    let expected = 72_000. - PI * 25. * 12. - 320. * 4.;
    let asset = author(spec.to_string().as_bytes()).unwrap();
    let g = &asset.receipt["geometry"];
    assert_eq!(g["bounds_min_xyz_mm"], json!([-50., -30., 0.]));
    assert_eq!(g["bounds_max_xyz_mm"], json!([50., 30., 12.]));
    assert_eq!(g["solid_count"], 1);
    assert!((g["volume_mm3"].as_f64().unwrap() - expected).abs() < 1e-8);
    let count = u32::from_le_bytes(asset.stl[80..84].try_into().unwrap());
    assert!(count > 0);
    assert_eq!(asset.stl.len(), 84 + 50 * count as usize);
    assert!(asset.step.contains("CYLINDRICAL_SURFACE"));
    let mut design = Design::default();
    design.edit(0, &asset.tree, false).unwrap();
    assert_eq!(design.step().unwrap(), asset.step);
    spec["operations"][2]["center"]["z_mm"] = json!(10);
    let edited = author(spec.to_string().as_bytes()).unwrap();
    assert_ne!(asset.step, edited.step);
    assert!(
        (edited.receipt["geometry"]["volume_mm3"].as_f64().unwrap() - (expected - 320.)).abs()
            < 1e-8
    );
}

#[test]
fn rejects_unsupported_or_invalid_programs() {
    for (path, bad) in [
        ("/operations/0/operation", json!("cut")),
        ("/operations/0/axis_labels", json!(true)),
        ("/operations/1/size/y_mm", json!(9)),
        ("/operations/1/shape", json!("cone")),
        ("/operations/2/center/y_mm", json!(10001)),
    ] {
        let mut spec = plate();
        let (prefix, key) = path.rsplit_once('/').unwrap();
        spec.pointer_mut(prefix).unwrap()[key] = bad;
        assert!(author(spec.to_string().as_bytes()).is_err(), "{path}");
    }
}

#[test]
fn trimmed_cylinder_preserves_extrema_and_stl_winding() {
    let spec = json!({
        "schema_id":"forma.solid-asset/1",
        "operations":[
            {"shape":"cylinder","size":{"x_mm":10,"y_mm":10,"z_mm":6},"center":{"x_mm":2,"y_mm":3}},
            {"shape":"box","operation":"cut","size":{"x_mm":4,"y_mm":20,"z_mm":8},"center":{"x_mm":7,"y_mm":3}}
        ]
    });
    let asset = author(spec.to_string().as_bytes()).unwrap();
    let g = &asset.receipt["geometry"];
    let expected = 6. * (25. * (PI - 0.6_f64.acos()) + 12.);
    assert!((g["volume_mm3"].as_f64().unwrap() - expected).abs() < 1e-8);
    for (key, values) in [
        ("bounds_min_xyz_mm", [-3., -2., -3.]),
        ("bounds_max_xyz_mm", [5., 8., 3.]),
    ] {
        for (axis, coordinate) in values.into_iter().enumerate() {
            assert!((g[key][axis].as_f64().unwrap() - coordinate).abs() < 1e-8);
        }
    }
    // Independently integrate the binary preview. Its circular contour is inscribed.
    let mut volume = 0.;
    let (records, remainder) = asset.stl[84..].as_chunks::<50>();
    assert!(remainder.is_empty());
    for record in records {
        let points: [f64; 9] = std::array::from_fn(|i| {
            let start = 12 + i * 4;
            f32::from_le_bytes(record[start..start + 4].try_into().unwrap()) as f64
        });
        let [a, b, c, d, e, f, g, h, i] = points;
        volume += (a * (e * i - f * h) + b * (f * g - d * i) + c * (d * h - e * g)) / 6.;
    }
    assert!(volume < expected && volume > 0.99 * expected, "{volume}");
}

#[test]
fn migrated_blend_rolls_back_when_its_edge_disappears() {
    use forma_core::workbench::editable;
    let mut source = json!([
        {"id":1,"operation":{"op":"create_sketch","plane":"XY","origin":[0,0,0],"profile":{"kind":"rectangle","x":0,"y":0,"width":5,"height":3}}},
        {"id":2,"operation":{"op":"extrude","sketch_id":1,"distance":4}},
        {"id":3,"operation":{"op":"fillet_edges","shape_id":2,"edge":"max_min","radius":1}}
    ]);
    let mut design = Design::default();
    editable::apply(&mut design, 0, &source.to_string()).unwrap();
    let before = design.step().unwrap();
    source[0]["operation"]["profile"]["width"] = json!(0.5);
    assert!(editable::apply(&mut design, 1, &source.to_string()).is_err());
    assert_eq!(design.step().unwrap(), before);
    source[0]["operation"]["profile"]["width"] = json!(6);
    editable::apply(&mut design, 1, &source.to_string()).unwrap();
    assert_ne!(design.step().unwrap(), before);
}

#[test]
fn engraved_faces_follow_the_box_and_preserve_depth() {
    let spec = json!({"schema_id":"forma.solid-asset/1","operations":[
        {"shape":"box","axis_labels":true,"size":{"x_mm":10,"y_mm":20,"z_mm":30},"center":{"x_mm":3,"y_mm":-4,"z_mm":5}}
    ]});
    let asset = author(spec.to_string().as_bytes()).unwrap();
    let mut design = Design::default();
    let scene: serde_json::Value =
        serde_json::from_str(&design.edit(0, &asset.tree, false).unwrap()).unwrap();
    assert_eq!(asset.step, design.step().unwrap());
    let mesh = &scene["scene"]["bodies"][0]["mesh"];
    // Lower-left extremity of each outline at the floor of its pocket.
    for corner in [[7.5, -8.5, 0.5], [2.55, 5.5, 2.75], [0.75, -6.25, 19.5]] {
        assert!(
            mesh.as_array().unwrap().iter().any(|f| f
                .as_array()
                .unwrap()
                .iter()
                .any(|v| (0..3).all(|i| (v[i].as_f64().unwrap() - corner[i]).abs() < 1e-7))),
            "{corner:?}"
        );
    }
}

#[test]
fn geometry_edits_preserve_orientation_and_reject_bad_axes() {
    let mut spec = json!({"schema_id":"forma.solid-asset/1","geometry":{"origin":[1,2,3],"axis":[0,0,1],
        "operation":{"op":"shell","size":[10,8,6],"thickness":1,"remove":"bottom"}}});
    let mut design = Design::default();
    let mut check = |rev, spec: &serde_json::Value, expected: f64| {
        let asset = author(spec.to_string().as_bytes()).unwrap();
        let scene: serde_json::Value =
            serde_json::from_str(&design.edit(rev, &asset.tree, false).unwrap()).unwrap();
        assert_eq!(design.step().unwrap(), asset.step);
        let body = &scene["scene"]["bodies"][0];
        assert!((body["analytic_volume"].as_f64().unwrap() - expected).abs() < 1e-7);
        body["mesh"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|f| f.as_array().unwrap())
            .map(|p| serde_json::from_value::<[f64; 3]>(p.clone()).unwrap())
            .collect::<Vec<_>>()
    };
    let cup = check(0, &spec, 240.);
    assert!(cup.contains(&[5., 5., 8.]));
    assert!(!cup.contains(&[5., 5., 4.]));
    spec["geometry"]["operation"] =
        json!({"op":"draft","size":[10,8,6],"neutral_z":2,"angle":14.036243467926479});
    let tapered = check(1, &spec, 432.);
    assert!(tapered.contains(&[6.5, 6.5, 3.]));
    assert!(tapered.contains(&[5., 5., 9.]));
    spec["geometry"]["operation"] = json!({"op":"create_cone","radius1":0,"radius2":3,"height":7});
    spec["geometry"]["axis"] = json!([0, -1, 0]);
    let cone = check(2, &spec, 21. * PI);
    assert!(cone.contains(&[1., 2., 3.]));
    assert!(cone.iter().any(|v| v[1] == -5.));
    spec["geometry"]["axis"] = json!([0, 0, 0]);
    assert!(author(spec.to_string().as_bytes()).is_err());
    spec["geometry"]["axis"] = json!([0, 0, 1]);
    spec["operations"] = json!([]);
    assert!(author(spec.to_string().as_bytes()).is_err());
}
