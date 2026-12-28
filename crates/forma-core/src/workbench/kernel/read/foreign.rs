use super::*;

const HOLLOW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/step179/hollow.step"
));
const ROOF: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/step179/roof.step"
));
const SLOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/step179/slot.step"
));

fn decode(file: &str) -> Vec<Node> {
    let doc: serde_json::Value = serde_json::from_str(&Design::import_step(file).unwrap()).unwrap();
    serde_json::from_value(doc["nodes"].clone()).unwrap()
}

fn round_trip(file: &str, voids: usize) -> [Scene; 2] {
    let nodes = decode(file);
    let mut d = Design::default();
    d.edit(0, &json!({"op":"load","nodes":nodes}).to_string(), false)
        .unwrap();
    let step = d.step().unwrap();
    assert_eq!(step.matches("ORIENTED_CLOSED_SHELL").count(), voids);
    [build(&nodes).unwrap(), build(&decode(&step)).unwrap()]
}

#[test]
fn step_foreign_counterbore_and_two_cavities() {
    let expected = 36000. - PI * (16. * 15. + 36. * 5. + 25. * 12. + 16. * 8.);
    for scene in round_trip(HOLLOW, 2) {
        assert_eq!(scene.bodies.len(), 1);
        let body = &scene.bodies[0];
        assert!((body.analytic_volume.unwrap() - expected).abs() < 1e-6);
        let shape = body.shape.as_ref().unwrap();
        for (x, z, material) in [
            (10., 1., false),
            (15., 10., true),
            (15., 18., false),
            (30., 2., true),
            (30., 10., false),
            (30., 18., true),
            (48., 10., false),
            (48., 15., true),
        ] {
            assert_eq!(shape.contains([x, 15., z]), material, "{x}, {z}");
        }
    }
}

#[test]
fn step_foreign_slot() {
    let expected = 8. * (800. - 160. - 16. * PI);
    for scene in round_trip(SLOT, 0) {
        assert_eq!(scene.bodies.len(), 1);
        let body = &scene.bodies[0];
        assert!((body.analytic_volume.unwrap() - expected).abs() < 1e-6);
    }
    // Reversing both topological endpoints and both senses preserves the trim.
    let reverse = SLOT
        .replace("#111,#113,#400,.T.", "#113,#111,#400,.F.")
        .replace("#110,.T.", "#110,.F.");
    assert_ne!(reverse, SLOT);
    assert!(
        (build(&decode(&reverse)).unwrap().bodies[0]
            .analytic_volume
            .unwrap()
            - expected)
            .abs()
            < 1e-6
    );
}

#[test]
fn step_foreign_polynomial_roof_pair() {
    for scene in round_trip(ROOF, 0) {
        assert_eq!(scene.bodies.len(), 2);
        assert!(scene.clashes.is_empty());
        let bounds = [
            [[0., 10., 3.], [20., 22., 10.25]],
            [[40., 2.75, 3.], [60., 10., 15.]],
        ];
        for (body, expected) in scene.bodies.iter().zip(bounds) {
            for (got, want) in body.bounds.iter().zip(expected) {
                assert!(norm(sub(*got, want)) < 1e-6);
            }
        }
    }
}

#[test]
fn step_foreign_rejects_malformed_shells_and_trims() {
    for (file, old, new) in [
        (SLOT, "(#112),(#114)", "(#114),(#112)"),
        (SLOT, ".T.,.CARTESIAN.", ".F.,.CARTESIAN."),
        (SLOT, "(#114),(#123)", "(#114),(#112)"),
        (HOLLOW, "#250,.F.", "#250,.T."),
        (HOLLOW, "#52,.F.", "#52,.T."),
        (HOLLOW, "#249,#302", "#249,#249"),
        (ROOF, "(3,3),(3,3)", "(3,3),(2,3)"),
        (ROOF, "(0.,6.,5.)", "(0.,6.,6.)"),
        (ROOF, "#182,.T.", "#182,.F."),
    ] {
        let bad = file.replace(old, new);
        assert_ne!(bad, file, "{old}");
        assert!(Design::import_step(&bad).is_err(), "{old}");
    }
    let open = HOLLOW.replace(",15.,16.))", ",15.,20.))");
    assert!(Design::import_step(&open)
        .unwrap_err()
        .contains("reaches exterior cap"));
    // Preserve all faces and paired edges but swap two cavity caps.
    let swapped = HOLLOW
        .replace("#284,#293", "#284,#346")
        .replace("#337,#346", "#337,#293");
    assert!(Design::import_step(&swapped)
        .unwrap_err()
        .contains("shared between shells"));
    let joined = HOLLOW
        .replace("#249,#302", "#249")
        .replace("#284,#293", "#284,#293,#304,#337,#346");
    assert!(Design::import_step(&joined)
        .unwrap_err()
        .contains("Disconnected STEP shell"));
}

const STACKED: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/step179/stacked.step"
));

#[test]
fn step_stacked_cavities_require_material_between_caps() {
    for scene in round_trip(STACKED, 2) {
        let shape = scene.bodies[0].shape.as_ref().unwrap();
        assert!(!shape.contains([30., 15., 15.9]));
        assert!(shape.contains([30., 15., 16.0625]));
        assert!(!shape.contains([30., 15., 16.2]));
    }
    for bottom in ["16.", "15.875"] {
        let touching = STACKED.replace("16.125", bottom);
        assert!(
            Design::import_step(&touching).is_err(),
            "accepted second floor at {bottom}"
        );
    }
}

// Move just the second OCCT cylinder. Keep the vertices, trimming circles,
// supporting cylinder, seam and both cap planes consistent with one another.
fn second_cavity(x: f64, r: f64, lo: f64, hi: f64) -> String {
    let (head, tail) = HOLLOW.split_once("#303 =").unwrap();
    let tail = tail
        .replace(",4.);", &format!(",{r});"))
        .replace("(52.,15.,", &format!("({},15.,", x + r))
        .replace("(48.,15.,", &format!("({x},15.,"))
        .replace(",15.,6.))", &format!(",15.,{lo}))"))
        .replace(",15.,14.))", &format!(",15.,{hi}))"));
    format!("{head}#303 ={tail}")
}

#[test]
fn step_void_closures_distinguish_tangency_from_clearance() {
    // The first radius-5 cavity is centered at X=30 and ends at Z=16.
    for lo in [6., 16.] {
        for x in [30., 38., 39.] {
            let bad = second_cavity(x, 4., lo, 18.);
            assert!(Design::import_step(&bad)
                .unwrap_err()
                .contains("cavities touch or overlap"));
        }
        assert!(Design::import_step(&second_cavity(39.001, 4., lo, 18.)).is_ok());
    }
    // A void must not touch the plane at X=60 or swallow the entire bore.
    for (x, r) in [(56., 4.), (58., 4.), (70., 4.), (10., 7.), (10., 2.)] {
        let bad = second_cavity(x, r, 6., 14.);
        assert!(Design::import_step(&bad)
            .unwrap_err()
            .contains("outer shell"));
    }
    assert!(Design::import_step(&second_cavity(55.999, 4., 6., 14.)).is_ok());
}

#[test]
fn step_void_cannot_open_onto_internal_shoulder() {
    // The counterbore widens from radius 4 to 6 at Z=15. The cavity
    // fits in the lower wall but its cap must stay below the ledge.
    assert!(Design::import_step(&second_cavity(15., 0.5, 6., 14.999)).is_ok());
    for hi in [15., 15.001] {
        let bad = second_cavity(15., 0.5, 6., hi);
        assert!(Design::import_step(&bad)
            .unwrap_err()
            .contains("outer shell"));
    }
}

const OPPOSED: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/step179/opposed.step"
));

#[test]
fn step_opposing_bore_floors_require_clearance() {
    for scene in round_trip(OPPOSED, 0) {
        assert_eq!(scene.bodies.len(), 1);
        let shape = scene.bodies[0].shape.as_ref().unwrap();
        assert!(shape.contains([20., 15.0625, 10.]));
        assert!(!shape.contains([20., 10., 9.]));
        assert!(!shape.contains([20., 20.125, 11.]));
    }
    for y in ["19.", "20.", "10."] {
        let bad = OPPOSED.replace("20.125", y);
        assert!(Design::import_step(&bad)
            .unwrap_err()
            .contains("Self-intersecting STEP caps"));
    }
    // A 6-8-10 offset puts tangency inside two arcs.
    let tangent = OPPOSED
        .replace("(25.,20.125,", "(31.,18.,")
        .replace("(20.,20.125,", "(26.,18.,");
    // A smaller concentric bore leaves no boundary intersections.
    let nested = OPPOSED
        .replace("(25.,20.125,", "(22.,10.,")
        .replace("20.125", "10.")
        .replace("#114,5.", "#114,2.")
        .replace("#202,5.", "#202,2.")
        .replace("#208,5.", "#208,2.");
    for bad in [tangent, nested] {
        assert!(Design::import_step(&bad)
            .unwrap_err()
            .contains("Self-intersecting STEP caps"));
    }
    assert!(Design::import_step(&OPPOSED.replace("20.125", "20.001")).is_ok());
}

#[test]
fn step_rational_roof_fold_between_quadrature_nodes() {
    let bad = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/step179/invalid/fold.step"
    ));
    let source = bad.replace("5.615962", "5.61595");
    let nodes = decode(&source);
    let Kind::Nurbs { mut patch } = nodes[0].feature.clone() else {
        panic!("expected roof")
    };
    let jac = |p: &crate::workbench::spline::Patch| {
        let [_, u, v] = p.jet(0.33200286, 0.57428553);
        cross(u, v)[2]
    };
    // The result must survive a change of knot representation.
    let refined = |mut p: crate::workbench::spline::Patch| {
        use crate::workbench::spline::Direction;
        p.refine_clamped(Direction::U, 0.25).unwrap();
        p.refine_clamped(Direction::V, 0.5).unwrap();
        p.check_projection()
    };
    assert!(jac(&patch) > 0.);
    refined(patch.clone()).unwrap();
    for p in patch.net.iter_mut().flatten() {
        if p[3] > 1. {
            p[3] = 5.615962;
        }
    }
    patch.validate().unwrap();
    assert!(jac(&patch) < 0.);
    assert!(refined(patch).is_err());
    let err = Design::import_step(bad).expect_err("accepted a folded roof");
    assert!(err.contains("Folded STEP roof projection"), "{err}");
}

#[test]
fn step_ap203_and_ap242_surface_bindings() {
    let block = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/step179/ap203.step"
    ));
    let pin = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/step179/ap242.step"
    ));
    for (file, volume) in [(block, 0.096 * 25.4_f64.powi(3)), (pin, 36. * PI)] {
        for scene in round_trip(file, 0) {
            assert_eq!(scene.bodies.len(), 4);
            for body in scene.bodies {
                assert!((body.shape.as_ref().unwrap().volume() - volume).abs() < 1e-6);
            }
        }
    }
    // Associated geometry may be listed in the opposite order, or use a
    // direct support when the 3D representation is preferred.
    for refs in [
        "(#144,#132),.PCURVE_S2.",
        "(#133,#145),.CURVE_3D.",
        "(#132),.PCURVE_S1.",
    ] {
        let changed = block.replace("(#132,#144),.PCURVE_S1.", refs);
        assert_ne!(changed, block);
        Design::import_step(&changed).unwrap();
    }
    for (file, old, new) in [
        (block, "#133,#138", "#173,#138"),
        (pin, "#112,#119", "#112,#112"),
        (pin, "#80,#120", "#92,#120"),
        (pin, "#80,#120", "#80,#113"),
        (pin, "#112,#119", "#112"),
        (pin, "#79,#91", "#79,#79"),
        (pin, "#79,#91", "#80,#91"),
        (block, "(#132,#144),.PCURVE_S1.", "(#132),.PCURVE_S2."),
        (block, "(#139),#143", "(#139),#23"),
    ] {
        assert!(file.contains(old));
        let err = Design::import_step(&file.replace(old, new))
            .expect_err("accepted mismatched face parameterization");
        assert!(err.contains("STEP surface curve"), "{err}");
    }
}
