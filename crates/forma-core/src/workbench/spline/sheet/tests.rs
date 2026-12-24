use super::*;
const SLEEVE: &str = include_str!("../../../../../../fixtures/surface177/sleeve.json");
const TORUS: &str = include_str!("../../../../../../fixtures/surface177/torus.json");
const LOFT: &str = include_str!("../../../../../../fixtures/surface177/loft.json");
fn nodes(doc: &str) -> Value {
    serde_json::from_str::<Value>(doc).unwrap()["nodes"].clone()
}
fn surface(doc: &str) -> Surface {
    serde_json::from_value(nodes(doc)[0]["feature"]["surface"].clone()).unwrap()
}

// Independently count the physical edges and the Euler characteristic.
// Any unmatched seam or T junction will change the edge counts.
fn check(s: &Display, chi: isize) {
    let mut vertices = BTreeSet::new();
    let mut edges = BTreeMap::<_, Vec<bool>>::new();
    for tri in &s.mesh {
        for (a, b) in tri.iter().zip(tri.iter().cycle().skip(1)) {
            let (a, b) = (a.map(f64::to_bits), b.map(f64::to_bits));
            vertices.insert(a);
            edges.entry((a.min(b), a.max(b))).or_default().push(a < b);
        }
    }
    assert!(edges
        .values()
        .all(|x| x.len() == 1 || x.len() == 2 && x[0] != x[1]));
    assert_eq!(
        edges.values().filter(|x| x.len() == 1).count(),
        s.boundary_edges
    );
    assert_eq!(
        (vertices.len() + s.mesh.len()) as isize - edges.len() as isize,
        chi
    );
}

#[test]
fn periodic_charts_close_after_adaptive_splits() {
    for (name, doc, chi) in [
        ("sleeve", SLEEVE, -1),
        ("torus", TORUS, 0),
        ("loft", LOFT, 0),
    ] {
        let mut s = surface(doc);
        let p = s.patch().unwrap();
        for i in 0..=32 {
            let t = i as f64 / 32.;
            for (periodic, a, b) in [
                (s.u.periodic, p.jet(0., t), p.jet(1., t)),
                (s.v.periodic, p.jet(t, 0.), p.jet(t, 1.)),
            ] {
                if periodic {
                    for (x, y) in a.into_iter().zip(b) {
                        assert!(norm(sub(x, y)) < 1e-9);
                    }
                }
            }
        }
        let mut last = 0;
        for tol in [0.35, 0.09] {
            s.tolerance_mm = tol;
            let d = s.display(1, Pose::default()).unwrap();
            check(&d, chi);
            assert!(d.mesh.len() > last && d.sampled_error_mm <= tol);
            assert_eq!(d.seam_edges > 0, s.u.periodic || s.v.periodic);
            if doc == TORUS {
                assert_eq!(d.boundary_edges, 0);
            }
            if doc == LOFT {
                let mut area = 0.;
                for t in &d.mesh {
                    area += cross(sub(t[1], t[0]), sub(t[2], t[0]))[2] / 2.;
                    let [x, y, z] = mul(add(add(t[0], t[1]), t[2]), 1. / 3.);
                    let (u, v) = (x / 40., y / 30.);
                    let expected = 8. + 4. * u + 2. * v + 88. * u * (1. - u) * v * (1. - v);
                    assert!((z - expected).abs() < tol + 1e-8);
                }
                assert!((area - 945.).abs() < 1e-6, "{area}");
            }
            println!(
                "sheet177 {name} {tol} {} {} {} {}",
                d.mesh.len(),
                d.sampled_error_mm,
                d.boundary_edges,
                d.seam_edges
            );
            last = d.mesh.len();
        }
    }
}

#[test]
fn trim_edits_are_revision_checked_and_atomic() {
    let mut doc = Design::default();
    let load = json!({"op":"load","nodes":nodes(LOFT)}).to_string();
    let initial = doc.edit(0, &load, false).unwrap();
    assert!(doc.step().is_ok() && doc.machine("inspection").is_err());
    let cmd = |points: Value| json!({"op":"trim","id":1,"loop_id":1,"points":points}).to_string();
    for bad in [
        json!([[0.2, 0.2], [0.7, 0.6], [0.7, 0.2], [0.2, 0.6]]),
        json!([[0.1, 0.3], [1.1, 0.2], [0.4, 0.7]]),
    ] {
        assert!(doc.edit(1, &cmd(bad), false).is_err());
    }
    let update = cmd(json!([[0.1, 0.2], [0.4, 0.4], [0.15, 0.6]]));
    doc.edit(1, &update, true).unwrap();
    doc.edit(1, &update, false).unwrap();
    assert!(doc.edit(1, &update, false).is_err());
    let undone = doc.edit(2, r#"{"op":"undo"}"#, false).unwrap();
    assert_eq!(nodes(&initial), nodes(&undone));
    doc.edit(3, r#"{"op":"redo"}"#, false).unwrap();
    let removed = doc
        .edit(4, r#"{"op":"remove_trim","id":1,"loop_id":1}"#, false)
        .unwrap();
    assert_eq!(nodes(&removed)[0]["feature"]["surface"]["trims"], json!([]));
}

#[test]
fn invalid_sheet_inputs_fail_before_commit() {
    let mut s = surface(SLEEVE);
    s.u.knots[0] += 0.1;
    assert!(s.patch().is_err());
    let mut s = surface(SLEEVE);
    s.trims.push(Trim {
        handles: vec![],
        id: 2,
        points: vec![[0.01, 0.4], [0.03, 0.4], [0.03, 0.45]],
    });
    assert!(s.display(1, Pose::default()).is_err());
    let mut s = surface(LOFT);
    s.net[1][1][3] = 0.;
    assert!(s.patch().is_err());
    for row in &mut s.net {
        row.fill([1., 1., 1., 1.]);
    }
    assert!(s.display(1, Pose::default()).is_err());
}

#[test]
fn trim_across_both_seams_and_insert_handle() {
    let mut s = surface(TORUS);
    // Nonuniform spacing repeats across both exterior knot extensions.
    for t in &mut s.u.knots {
        if *t == 1. || *t == 9. {
            *t += 0.25;
        }
    }
    s.trims.push(Trim {
        handles: vec![],
        id: 1,
        points: vec![[0.91, 0.91], [1.09, 0.91], [1.09, 1.09], [0.91, 1.09]],
    });
    check(&s.display(1, Pose::default()).unwrap(), -1);
    s.trims[0].points.insert(1, [1., 0.91]);
    check(&s.display(1, Pose::default()).unwrap(), -1);
    s.trims[0].points[1][0] = 1.16;
    assert!(s.display(1, Pose::default()).is_err());
    s.trims[0].points[1][0] = -1e60;
    assert!(s.display(1, Pose::default()).is_err());
}
const BLADE: &str = include_str!("../../../../../../fixtures/surface177/blade.json");
#[test]
fn twisted_blade_geometry() {
    let mut doc = Design::default();
    doc.edit(
        0,
        &json!({"op":"load","nodes":nodes(BLADE)}).to_string(),
        false,
    )
    .unwrap();
    let query = |v: Value| {
        serde_json::from_str::<Value>(&doc.surface_query(1, &v.to_string()).unwrap()).unwrap()
    };
    let expected = [40., 0., 10.];
    let n = unit([-0.2, 0., 1.]);
    let target = add(expected, mul(n, 2.));
    let projection = query(json!({"op":"project","point":target}));
    let point = |v: &Value| serde_json::from_value::<P>(v.clone()).unwrap();
    assert!(
        norm(sub(point(&projection["point"]), expected)) < 1e-7,
        "{projection}"
    );
    assert!(norm(sub(point(&projection["normal"]), n)) < 1e-8);
    assert!((projection["distance_mm"].as_f64().unwrap() - 2.).abs() < 1e-9);
    let hits = query(json!({"op":"intersect","controls":[[40,-4.5,6],[40,0,16],[40,4.5,6]]}));
    assert_eq!(hits.as_array().unwrap().len(), 2, "{hits}");
    for (i, side) in [-1., 1.].iter().enumerate() {
        assert!((hits[i]["t"].as_f64().unwrap() - 0.5 - side / 18_f64.sqrt()).abs() < 1e-8);
    }
    let mut blade = surface(BLADE);
    let p = blade.patch().unwrap();
    let [x, _, _] = p.jet(0.75, 0.5);
    assert!(doc
        .surface_query(1, r#"{"op":"evaluate","uv":[0.75,0.5]}"#)
        .is_err());
    assert_eq!(
        query(json!({"op":"intersect","controls":[add(x,[0.,0.,20.]),sub(x,[0.,0.,20.])]})),
        json!([])
    );
    let proj = query(json!({"op":"project","point":x}));
    let [u, v]: [f64; 2] = serde_json::from_value(proj["uv"].clone()).unwrap();
    assert!((((u - 0.75) / 0.1).hypot((v - 0.5) / 0.2) - 1.).abs() < 1e-7);
    for tol in [0.35, 0.09] {
        blade.tolerance_mm = tol;
        let d = blade.display(1, Pose::default()).unwrap();
        check(&d, 0);
        println!(
            "sheet177 blade {tol} {} {} {} {}",
            d.mesh.len(),
            d.sampled_error_mm,
            d.boundary_edges,
            d.seam_edges
        );
    }
}

#[test]
fn exchange_checks_the_face_and_both_curve_representations() {
    for (name, src) in [
        ("blade", BLADE),
        ("loft", LOFT),
        ("sleeve", SLEEVE),
        ("torus", TORUS),
    ] {
        let mut doc = Design::default();
        doc.edit(
            0,
            &json!({"op":"load","nodes":nodes(src)}).to_string(),
            false,
        )
        .unwrap();
        let step = doc.step().unwrap();
        let data = Design::import_step(&step).unwrap_or_else(|e| panic!("{name}: {e}"));
        doc.edit(
            1,
            &json!({"op":"load","nodes":nodes(&data)}).to_string(),
            false,
        )
        .unwrap();
        assert_eq!(doc.step().unwrap(), step);
        for bad in [
            step.replacen("PCURVE(", "LINE(", 1),
            step.replacen(".PCURVE_S1.", ".CURVE_3D.", 1),
            step.replacen("VERTEX_POINT(", "EDGE_CURVE(", 1),
        ] {
            assert!(Design::import_step(&bad).is_err());
        }
    }
}

#[test]
fn curved_handle_edits_and_placed_queries() {
    let mut doc = Design::default();
    let mut src = nodes(BLADE);
    src[0]["pose"] = json!({"x":2,"y":-3,"yaw":90});
    doc.edit(0, &json!({"op":"load","nodes":src}).to_string(), false)
        .unwrap();
    let before = doc.step().unwrap();
    let eval = |d: &Design, uv: [f64; 2]| -> P {
        let value: Value = serde_json::from_str(
            &d.surface_query(1, &json!({"op":"evaluate","uv":uv}).to_string())
                .unwrap(),
        )
        .unwrap();
        serde_json::from_value(value["point"].clone()).unwrap()
    };
    assert!(norm(sub(eval(&doc, [0.5, 0.5]), [2., 37., 10.])) < 1e-9);
    assert!(eval(&doc, [0.65, 0.5])[2].is_finite());
    let field = |value: f64| {
        json!({"op":"set","id":1,"field":"/feature/surface/trims/0/handles/0/2","value":value})
            .to_string()
    };
    assert!(doc.edit(1, &field(0.), false).is_err());
    assert!(doc.edit(1,r#"{"op":"trim","id":1,"loop_id":1,"points":[[0.1,0.1],[0.2,0.1],[0.2,0.2]],"handles":[null]}"#,false).is_err());
    assert_eq!(doc.step().unwrap(), before);
    doc.edit(1, &field(0.8), true).unwrap();
    doc.edit(1, &field(0.8), false).unwrap();
    assert_ne!(doc.step().unwrap(), before);
    let changed = before
        .replace("#15=", "#99999=")
        .replace(",#15)", ",#99999)");
    let restored = Design::import_step(&changed).unwrap();
    doc.edit(
        2,
        &json!({"op":"load","nodes":nodes(&restored)}).to_string(),
        false,
    )
    .unwrap();
    assert!(norm(sub(eval(&doc, [0.5, 0.5]), [2., 37., 10.])) < 1e-9);
}

#[test]
fn contact_events_use_original_curve_parameters() {
    let mut doc = Design::default();
    doc.edit(
        0,
        &json!({"op":"load","nodes":nodes(BLADE)}).to_string(),
        false,
    )
    .unwrap();
    let probe = |v: Value| {
        serde_json::from_str::<Value>(
            &doc.surface_query(1, &json!({"op":"intersect","controls":v}).to_string())
                .unwrap(),
        )
        .unwrap()
    };
    // Blade section x=40 has z = 10 - 2*(y/9)^2.
    let tangent = probe(json!([[40, -3, 10], [40, 7, 10]]));
    assert_eq!(tangent.as_array().unwrap().len(), 1, "{tangent}");
    assert_eq!(tangent[0]["kind"], "tangent");
    assert!((tangent[0]["t"].as_f64().unwrap() - 0.3).abs() < 1e-8);
    assert_eq!(
        probe(json!([[40, -3, 10.000001], [40, 7, 10.000001]])),
        json!([])
    );
    let pair = probe(json!([[40, -3, 9.999999], [40, 7, 9.999999]]));
    assert_eq!(pair.as_array().unwrap().len(), 2, "{pair}");
    let common = probe(json!([[40, -9, 8], [40, 0, 12], [40, 9, 8]]));
    assert_eq!(common.as_array().unwrap().len(), 1, "{common}");
    assert_eq!(common[0]["range"], json!([0., 1.]));
    // An isoparametric NURBS curve crosses the elliptical trim twice.
    let s = surface(BLADE);
    let controls: Vec<_> = s
        .net
        .iter()
        .map(|row| [row[1][0], 0., row[1][2] - 2., row[1][3]])
        .collect();
    let cmd = json!({"op":"add","node":{"id":2,"feature":{"kind":"curve","curve":{"axis":{"degree":2,"knots":[2,2,2,4,4,4]},"controls":controls,"tolerance_mm":0.1}}}});
    doc.edit(1, &cmd.to_string(), false).unwrap();
    let overlaps = |d: &Design| {
        serde_json::from_str::<Value>(
            &d.surface_query(1, r#"{"op":"intersect","curve":2}"#)
                .unwrap(),
        )
        .unwrap()
    };
    for revision in [2, 3] {
        let parts = overlaps(&doc);
        assert_eq!(parts.as_array().unwrap().len(), 2, "{parts}");
        for (i, range) in [[2., 3.3], [3.7, 4.]].iter().enumerate() {
            assert_eq!(parts[i]["kind"], "coincident");
            for (j, &t) in range.iter().enumerate() {
                assert!(
                    (parts[i]["range"][j].as_f64().unwrap() - t).abs() < 1e-8,
                    "{parts}"
                )
            }
        }
        if revision == 2 {
            doc.edit(
                2,
                r#"{"op":"insert_knot","id":2,"axis":"u","value":3.2}"#,
                false,
            )
            .unwrap();
        }
    }
}

#[test]
fn independent_step_imports() {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/surface177/occt");
    for name in ["circle", "patch", "blade", "loft", "sleeve", "torus"] {
        let s = std::fs::read_to_string(root.join(format!("{name}.step"))).unwrap();
        let data = Design::import_step(&s).unwrap_or_else(|e| panic!("{name} {e}"));
        let mut doc = Design::default();
        doc.edit(
            0,
            &json!({"op":"load","nodes":nodes(&data)}).to_string(),
            false,
        )
        .unwrap();
        let request = if name == "circle" {
            json!({"op":"evaluate","t":3.})
        } else {
            json!({"op":"evaluate","uv":[0.,0.]})
        };
        let eval = |d: &Design| {
            let v =
                serde_json::from_str::<Value>(&d.surface_query(1, &request.to_string()).unwrap())
                    .unwrap();
            serde_json::from_value::<P>(v["point"].clone()).unwrap()
        };
        let before = eval(&doc);
        if name == "circle" {
            let orphan = s.replace(
                "#15 = GEOMETRIC_CURVE_SET",
                "#999 = GEOMETRIC_CURVE_SET('',(#16));\n#15 = GEOMETRIC_CURVE_SET",
            );
            assert!(Design::import_step(&orphan).is_err());
            let partial = s
                .replace("(#21,PARAMETER_VALUE(2.))", "(PARAMETER_VALUE(2.5))")
                .replace("(#22,\n    PARAMETER_VALUE(4.))", "(PARAMETER_VALUE(3.5))");
            let clipped = Design::import_step(&partial).unwrap();
            assert_eq!(
                nodes(&clipped)[0]["feature"]["curve"]["axis"]["knots"],
                json!([2.5, 2.5, 2.5, 3.5, 3.5, 3.5])
            );
            assert!(norm(sub(before, [50f64.sqrt(), 50f64.sqrt(), 0.])) < 1e-8)
        }
        if name == "patch" {
            let value: Value = serde_json::from_str(
                &doc.surface_query(1, r#"{"op":"evaluate","uv":[0.5,0.5]}"#)
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(value["point"], json!([16., 9., 10.]));
            assert!(
                Design::import_step(&s.replace("(0.,9.,3.)", "(0.,9.,4.)").replacen(
                    "(0.,9.,4.)",
                    "(0.,9.,3.)",
                    1
                ))
                .is_err()
            );
        }
        let step = doc.step().unwrap();
        let restored = Design::import_step(&step).unwrap_or_else(|e| panic!("{name} reimport {e}"));
        doc.edit(
            1,
            &json!({"op":"load","nodes":nodes(&restored)}).to_string(),
            false,
        )
        .unwrap();
        assert!(norm(sub(before, eval(&doc))) < 1e-8);
        println!("OCCT {name} roundtrip verified");
    }
}

#[test]
fn finite_sheet_clips_overlap_and_retains_isolated_tangent() {
    let mut s = surface(LOFT);
    s.trims.clear();
    for point in s.net.iter_mut().flatten() {
        point[2] = 0.;
    }
    let mut data = nodes(LOFT);
    data[0]["feature"]["surface"] = json!(s);
    let mut doc = Design::default();
    doc.edit(0, &json!({"op":"load","nodes":data}).to_string(), false)
        .unwrap();
    let probe = |controls: Value| {
        serde_json::from_str::<Value>(
            &doc.surface_query(
                1,
                &json!({"op":"intersect","controls":controls}).to_string(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let hit = probe(json!([[0, 15, 1], [20, 15, -1], [40, 15, 1]]));
    assert_eq!(hit.as_array().unwrap().len(), 1, "{hit}");
    assert_eq!(hit[0]["kind"], "tangent");
    let common = probe(json!([[-10, 15, 0], [50, 15, 0]]));
    assert_eq!(common.as_array().unwrap().len(), 1, "{common}");
    for (i, t) in [1. / 6., 5. / 6.].iter().enumerate() {
        assert!((common[0]["range"][i].as_f64().unwrap() - t).abs() < 1e-8);
    }
}
