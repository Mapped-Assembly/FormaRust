use super::*;

fn fixture(name: &str) -> Value {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/blends178");
    let text = std::fs::read_to_string(root.join(format!("{name}.json"))).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["nodes"].clone()
}
fn apply(doc: &mut Design, cmd: Value) -> R<Value> {
    let data = doc.edit(doc.revision, &cmd.to_string(), false)?;
    Ok(serde_json::from_str(&data).unwrap())
}
fn load(doc: &mut Design, nodes: Value) -> R<Value> {
    apply(doc, json!({"op":"load","nodes":nodes}))
}
fn saved(doc: &Design) -> Value {
    json!(doc.nodes)
}
fn binding(doc: &Design) -> String {
    saved(doc).as_array().unwrap().last().unwrap()["feature"]["edge_ref"]
        .as_str()
        .unwrap()
        .into()
}
#[test]
fn closed_sewn_rims_corners_and_rails() {
    for name in [
        "fold-stations",
        "twin-forks",
        "twin-valleys",
        "obtuse-loop",
        "uneven-tree",
        "pentagon-valley",
        "mixed-forks",
        "mixed-valleys",
        "double-four",
        "five-spoke",
        "six-spoke",
        "curved-loop",
        "curved-valley",
        "curved-tree",
        "curved-five",
        "curved-six",
        "dense-11p5deg",
        "dense-12p5deg",
        "dense-13p5deg",
        "dense-14p5deg",
        "dense-12deg",
        "dense-14deg",
        "dense-union",
        "dense-inward",
        "repeat-four",
        "repeat-inward",
        "repeat-chain",
        "repeat-oblique",
        "repeat-offset",
        "fold-contact",
        "fold",
        "saddle-fork",
        "loft-all",
        "mixed-l",
        "mixed-members",
        "independent-notch",
        "pinch",
        "quartic",
        "section-return",
        "river",
        "weave",
        "terrace",
        "fork",
        "linked-forks",
        "fork-chain",
        "bowed-bridge",
        "return-fold",
        "warped-fold",
        "multispan-fold",
        "smooth-fold",
        "rational-fork",
        "cubic-fork",
        "skew-notch",
        "skew-plinth",
        "notch",
        "plinth",
        "duo",
        "cross-crest",
        "cross-valley",
        "three-roofs",
        "tapered-l",
        "angled-tee",
        "equal-tee",
        "equal-cross",
        "reentrant",
        "loop",
        "offset-loop",
        "offset-valley",
        "twin-loops",
        "split",
        "network",
        "crown",
        "trough",
        "tee",
        "cross",
        "passage",
        "boss",
        "variable",
        "bore",
        "junction",
        "corner",
        "rail",
        "oblique",
        "ring-chain",
        "rail-chain",
        "ridge",
        "valley",
    ] {
        let mut doc = Design::default();
        let reply = load(&mut doc, fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let bodies = reply["scene"]["bodies"].as_array().unwrap();
        assert_eq!(bodies.len(), 1);
        let mesh: Mesh = serde_json::from_value(bodies[0]["mesh"].clone()).unwrap();
        assert!(mesh.len() <= 20_000, "{name}");
        let mut edges = BTreeMap::new();
        let mut pts = BTreeSet::new();
        for face in &mesh {
            assert_eq!(face.len(), 3);
            for (a, b) in face.iter().zip(face.iter().cycle().skip(1)) {
                let (a, b) = (a.map(f64::to_bits), b.map(f64::to_bits));
                pts.insert(a);
                assert!(edges.insert((a, b), ()).is_none())
            }
        }
        assert!(edges.keys().all(|&(a, b)| edges.contains_key(&(b, a))));
        assert_eq!(
            (pts.len() + mesh.len()) as isize - (edges.len() / 2) as isize,
            if name == "passage" {
                -2
            } else if matches!(name, "bore" | "ring-chain") {
                0
            } else {
                2
            }
        );
        let step = doc.step().unwrap();
        assert!(step.contains("RATIONAL_B_SPLINE_SURFACE") && step.contains("MANIFOLD_SOLID_BREP"));
        assert_eq!(
            step.contains("SPHERICAL_SURFACE"),
            matches!(
                name,
                "corner"
                    | "loft-all"
                    | "mixed-members"
                    | "oblique"
                    | "network"
                    | "tapered-l"
                    | "terrace"
                    | "duo"
                    | "fork"
                    | "linked-forks"
                    | "twin-forks"
                    | "twin-valleys"
                    | "obtuse-loop"
                    | "uneven-tree"
                    | "pentagon-valley"
                    | "mixed-forks"
                    | "mixed-valleys"
                    | "double-four"
                    | "five-spoke"
                    | "six-spoke"
                    | "curved-loop"
                    | "curved-valley"
                    | "curved-tree"
                    | "curved-five"
                    | "curved-six"
                    | "dense-11p5deg"
                    | "dense-12p5deg"
                    | "dense-13p5deg"
                    | "dense-14p5deg"
                    | "dense-12deg"
                    | "dense-14deg"
                    | "dense-union"
                    | "dense-inward"
                    | "repeat-four"
                    | "repeat-inward"
                    | "repeat-chain"
                    | "repeat-oblique"
                    | "repeat-offset"
                    | "fork-chain"
                    | "bowed-bridge"
                    | "rational-fork"
                    | "cubic-fork"
                    | "skew-notch"
                    | "skew-plinth"
                    | "notch"
                    | "plinth"
            )
        );
        let mut restored = Design::default();
        load(&mut restored, saved(&doc)).unwrap();
        assert_eq!(restored.step().unwrap(), step);
        println!(
            "blend178 {name} {} {} {}",
            binding(&doc),
            mesh.len(),
            volume(&mesh)
        );
    }
}
#[test]
fn stable_binding_reorder_recovery_and_reselection() {
    let mut doc = Design::default();
    let mut data = fixture("corner");
    data.as_array_mut().unwrap().insert(
        0,
        json!({"id":40,"feature":{"kind":"circle","x":110,"y":0,"radius":2}}),
    );
    load(&mut doc, data).unwrap();
    let key = binding(&doc);
    let old = doc.step().unwrap();
    apply(
        &mut doc,
        json!({"op":"set","id":1,"field":"/feature/width","value":46}),
    )
    .unwrap();
    assert_eq!(binding(&doc), key);
    let edited = doc.step().unwrap();
    assert_ne!(old, edited);
    let mut data = saved(&doc);
    data.as_array_mut().unwrap().swap(0, 1);
    load(&mut doc, data).unwrap();
    assert_eq!(doc.step().unwrap(), edited);
    let revision = doc.revision;
    let invalid = json!({"op":"set","id":3,"field":"/feature/radius","value":21});
    for preview in [true, false] {
        let error = doc
            .edit(revision, &invalid.to_string(), preview)
            .unwrap_err();
        assert!(error.contains("Edge 200007"), "{error}");
        assert_eq!(doc.revision, revision);
        assert_eq!(doc.step().unwrap(), edited);
    }
    apply(
        &mut doc,
        json!({"op":"set","id":3,"field":"/feature/radius","value":4}),
    )
    .unwrap();
    let recovered = doc.step().unwrap();
    assert_ne!(edited, recovered);
    apply(&mut doc, json!({"op":"undo"})).unwrap();
    assert_eq!(doc.step().unwrap(), edited);
    apply(&mut doc, json!({"op":"redo"})).unwrap();
    assert_eq!(doc.step().unwrap(), recovered);

    // The source ID survives merging two steps into a single cylinder.
    // Its old top rim must not jump to the shoulder at the same numeric index.
    load(&mut doc, fixture("junction")).unwrap();
    let before = doc.step().unwrap();
    let err = apply(
        &mut doc,
        json!({"op":"set","id":3,"field":"/feature/radius","value":20}),
    )
    .unwrap_err();
    assert!(err.contains("Reselect"), "{err}");
    assert_eq!(doc.step().unwrap(), before);
    let err = apply(
        &mut doc,
        json!({"op":"set","id":3,"field":"/feature/radius","value":18}),
    )
    .unwrap_err();
    assert!(err.contains("Edge 100002"), "{err}");
    assert_eq!(doc.step().unwrap(), before);
}
#[test]
fn variable_section_radii_and_flank_tangency() {
    let nodes: Vec<Node> = serde_json::from_value(fixture("rail")).unwrap();
    let scene = super::super::build(&nodes).unwrap();
    let (Skin::Blend(shell), _) = scene.bodies[0].patch.as_ref().unwrap() else {
        panic!()
    };
    let patch = |i: usize| match &shell.0[i].support {
        Support::Patch(s) => s,
        _ => panic!(),
    };
    let fillet = patch(3);
    for i in 0..=16 {
        let t = i as f64 / 16.;
        let [x, y, z] = fillet.at(t, 0.);
        let u = x / 60.;
        let v = 1. - u;
        let h = 12. * v * v * v + 75. * v * v * u + 30. * v * u * u + 18. * u * u * u;
        let r = 2. + 4. * u;
        assert!((y - r).abs() < 1e-9 && (h - z).abs() < 1e-9);
        for j in 0..=8 {
            let p = fillet.at(t, j as f64 / 8.);
            assert!(((p[1] - r).hypot(p[2] - h + r) - r).abs() < 1e-9);
        }
        for (a, b, k) in [(0., 1e-7, 2), (1., 1. - 1e-7, 1)] {
            let tangent = unit(sub(fillet.at(t, b), fillet.at(t, a)));
            assert!(tangent[k].abs() < 2e-7)
        }
    }
}
#[test]
fn all_octants_survive_rigid_placement() {
    for (name, i) in ["corner", "oblique"]
        .into_iter()
        .flat_map(|n| (0..8).map(move |i| (n, i)))
    {
        let mut nodes = fixture(name);
        nodes[2]["feature"]["corner"] = json!(BALL + i);
        nodes[2]["feature"]["radius"] = json!(2.68);
        let mut doc = Design::default();
        load(&mut doc, nodes).unwrap();
        assert_eq!(doc.step().unwrap().matches("SPHERICAL_SURFACE").count(), 1);
    }
}

#[test]
fn chain_rebuild_is_independent_of_fillet_order() {
    for (name, first) in [
        ("independent-notch", 6),
        ("section-return", 1),
        ("weave", 3),
        ("mixed-members", 3),
        ("mixed-l", 3),
        ("saddle-fork", 3),
        ("pinch", 3),
        ("fold", 1),
        ("ring-chain", 5),
        ("rail-chain", 1),
        ("split", 3),
        ("twin-loops", 3),
        ("ridge", 3),
        ("valley", 3),
    ] {
        let mut data = fixture(name);
        let mut doc = Design::default();
        let scene = load(&mut doc, data.clone()).unwrap();
        let output = doc.step().unwrap();
        let refs = &scene["scene"]["bodies"][0]["blend_refs"];
        let last = data.as_array().unwrap().len() - 1;
        for i in first..=last {
            let k = data[i]["feature"]["corner"].to_string();
            assert!(refs.get(k).is_none());
        }
        for k in ["corner", "radius", "end_radius"] {
            let a = data[first]["feature"][k].take();
            data[first]["feature"][k] = data[last]["feature"][k].take();
            data[last]["feature"][k] = a;
        }
        load(&mut doc, data).unwrap();
        assert_eq!(doc.step().unwrap(), output, "{name}");
    }
}
#[test]
fn detached_loops_reject_consumed_space_and_changed_topology() {
    let mut doc = Design::default();
    load(&mut doc, fixture("twin-loops")).unwrap();
    let step = doc.step().unwrap();
    let rev = doc.revision;
    let refs = saved(&doc);
    assert_eq!(refs[3]["feature"]["edge_ref"], "3/free/islands-0-2-0/1/2");
    assert_eq!(refs[4]["feature"]["edge_ref"], "4/free/islands-0-2-1/1/2");
    let err = apply(
        &mut doc,
        json!({"op":"set","id":5,"field":"/feature/radius","value":80}),
    )
    .unwrap_err();
    assert!(err.contains("Edge 600001"), "{err}");
    let mut single = fixture("offset-loop");
    single[3]["feature"]["edge_ref"] = refs[3]["feature"]["edge_ref"].clone();
    assert!(load(&mut doc, single).unwrap_err().contains("Reselect"));
    assert_eq!(doc.revision, rev);
    assert_eq!(doc.step().unwrap(), step);
    apply(
        &mut doc,
        json!({"op":"set","id":5,"field":"/feature/radius","value":2}),
    )
    .unwrap();
    assert_eq!(binding(&doc), refs[4]["feature"]["edge_ref"]);
    assert_ne!(doc.step().unwrap(), step);
}

#[test]
fn chain_overlap_and_consumed_targets_are_atomic() {
    let mut doc = Design::default();
    load(&mut doc, fixture("ring-chain")).unwrap();
    let before = doc.step().unwrap();
    let rev = doc.revision;
    let cmd = json!({"op":"set","id":7,"field":"/feature/end_radius","value":10});
    for preview in [true, false] {
        let e = doc.edit(rev, &cmd.to_string(), preview).unwrap_err();
        assert!(
            e.contains("Overlapping trims") && e.contains("100001") && e.contains("100002"),
            "{e}"
        );
    }
    let err=apply(&mut doc,json!({"op":"add","node":{"id":9,"feature":{"kind":"fillet","body":8,"corner":100002,"radius":1}}})).unwrap_err();
    assert!(err.contains("Reselect"), "{err}");
    assert_eq!(doc.revision, rev);
    assert_eq!(doc.step().unwrap(), before);
}
#[test]
fn seam_refs_follow_the_retained_faces() {
    let mut doc = Design::default();
    load(&mut doc, fixture("ridge")).unwrap();
    let original = saved(&doc);
    let mut changed = original.clone();
    changed[2]["feature"]["mode"] = json!("union");
    let error = load(&mut doc, changed).unwrap_err();
    assert!(error.contains("Reselect"), "{error}");
    assert_eq!(saved(&doc), original);
}

#[test]
fn network_and_junction_edits_recover_without_rebinding() {
    for (name, source, field, value) in [("network", 1, "width", 43.), ("tee", 3, "radius", 4.5)] {
        let mut doc = Design::default();
        load(&mut doc, fixture(name)).unwrap();
        let key = binding(&doc);
        let old = doc.step().unwrap();
        apply(
            &mut doc,
            json!({"op":"set","id":source,"field":format!("/feature/{field}"),"value":value}),
        )
        .unwrap();
        assert_eq!(binding(&doc), key);
        let before = doc.step().unwrap();
        assert_ne!(old, before);
        let id = doc.nodes.last().unwrap().id;
        let error = apply(
            &mut doc,
            json!({"op":"set","id":id,"field":"/feature/radius","value":40}),
        )
        .unwrap_err();
        assert!(error.contains("Edge"), "{error}");
        assert_eq!(doc.step().unwrap(), before);
        apply(&mut doc, json!({"op":"undo"})).unwrap();
        assert_eq!(doc.step().unwrap(), old);
        apply(&mut doc, json!({"op":"redo"})).unwrap();
        assert_eq!(doc.step().unwrap(), before);
    }
}

#[test]
fn graph_blends_reject_excessive_radius_and_changed_owners() {
    let mut doc = Design::default();
    load(&mut doc, fixture("crown")).unwrap();
    let step = doc.step().unwrap();
    let mut data = saved(&doc);
    data[2]["feature"]["mode"] = json!("union");
    assert!(load(&mut doc, data).unwrap_err().contains("Reselect"));
    let cmd = json!({"op":"set","id":4,"field":"/feature/end_radius","value":100});
    assert!(apply(&mut doc, cmd).unwrap_err().contains("Edge 600000"));
    assert_eq!(doc.step().unwrap(), step);
}

#[test]
fn four_incident_edges_share_one_spherical_patch() {
    // Octahedron with six four-way junctions.
    let mut faces = vec![];
    for i in 0..8 {
        faces.push(
            (0..3)
                .map(|k| mul(BASIS[k], if i & (1 << k) == 0 { 10. } else { -10. }))
                .collect(),
        )
    }
    let network = network::Network::read(&faces).unwrap();
    let shell = network.blend(1.).unwrap();
    let balls: Vec<_> = shell
        .0
        .iter()
        .filter(|f| matches!(f.support, Support::Sphere { .. }))
        .collect();
    assert_eq!(balls.len(), 6);
    assert!(balls.iter().all(|b| b.edges.len() == 4));
    assert_eq!(shell.0.len(), 8 + 12 + 6);
    let stock = Solid {
        origin: [0.; 3],
        axes: BASIS,
        layers: vec![],
    };
    shell.mesh(&stock).unwrap();
    let mixed = network
        .mixed(&NetworkRadii {
            edges: (0..12).map(|i| 0.8 + i as f64 * 0.04).collect(),
            vertices: vec![0.9, 1., 1.1, 1.2, 1.3, 1.4],
        })
        .unwrap();
    assert_eq!(
        mixed
            .0
            .iter()
            .filter(|f| matches!(f.support, Support::Sphere { .. }) && f.edges.len() == 4)
            .count(),
        6
    );
    mixed.mesh(&stock).unwrap();
}

#[test]
fn prism_network_rejects_overrun_and_preserves_mixed_radii() {
    let mut doc = Design::default();
    load(&mut doc, fixture("reentrant")).unwrap();
    let step = doc.step().unwrap();
    let revision = doc.revision;
    let err = apply(
        &mut doc,
        json!({"op":"set","id":3,"field":"/feature/end_radius","value":5}),
    )
    .unwrap_err();
    assert!(err.contains("Edge 400001"), "{err}");
    assert_eq!(doc.revision, revision);
    assert_eq!(doc.step().unwrap(), step);
    // At equal radii convex toroidal corners reduce to spheres.
    apply(
        &mut doc,
        json!({"op":"set","id":3,"field":"/feature/end_radius","value":4}),
    )
    .unwrap();
    assert_eq!(doc.step().unwrap().matches("SPHERICAL_SURFACE").count(), 10);
    apply(&mut doc, json!({"op":"undo"})).unwrap();
    assert_eq!(doc.step().unwrap(), step);
}
#[test]
fn branch_poles_and_split_owners_require_reselection() {
    let mut doc = Design::default();
    load(&mut doc, fixture("equal-tee")).unwrap();
    let before = doc.step().unwrap();
    let error = apply(
        &mut doc,
        json!({"op":"set","id":3,"field":"/feature/radius","value":5}),
    )
    .unwrap_err();
    assert!(error.contains("Reselect"), "{error}");
    assert_eq!(doc.step().unwrap(), before);
    let mut split = fixture("split");
    split.as_array_mut().unwrap().pop();
    load(&mut doc, split).unwrap();
    let before = doc.step().unwrap();
    let mut single = fixture("crown");
    single[3]["feature"]["edge_ref"] = json!(binding(&doc));
    let error = load(&mut doc, single).unwrap_err();
    assert!(error.contains("Reselect"), "{error}");
    assert_eq!(doc.step().unwrap(), before);
}

#[test]
fn acute_saddle_checks_the_longer_bisector_before_editing() {
    let mut doc = Design::default();
    load(&mut doc, fixture("angled-tee")).unwrap();
    let step = doc.step().unwrap();
    let revision = doc.revision;
    // At 60 degrees the long contact reaches (12 + 3) sqrt(3) > 25.
    let error = apply(
        &mut doc,
        json!({"op":"set","id":6,"field":"/feature/radius","value":3}),
    )
    .unwrap_err();
    assert!(
        error.contains("Edge 500000") && error.contains("end cap"),
        "{error}"
    );
    assert_eq!(doc.revision, revision);
    assert_eq!(doc.step().unwrap(), step);
}

#[test]
fn asymmetric_prism_edits_are_transactional() {
    let mut doc = Design::default();
    load(&mut doc, fixture("asymmetric")).unwrap();
    let original = doc.step().unwrap();
    let key = binding(&doc);
    let revision = doc.revision;
    assert_eq!(original.matches("SPHERICAL_SURFACE").count(), 1);
    for (id, field, value) in [
        (3, "lower_rim_radius", -1.),
        (3, "lower_rim_radius", 3.),
        (2, "height", 3.5),
    ] {
        apply(
            &mut doc,
            json!({"op":"set","id":id,"field":format!("/feature/{field}"),"value":value}),
        )
        .unwrap_err();
        assert_eq!(doc.revision, revision);
        assert_eq!(doc.step().unwrap(), original);
    }
    apply(
        &mut doc,
        json!({"op":"set","id":3,"field":"/feature/lower_rim_radius","value":2}),
    )
    .unwrap();
    let equal = doc.step().unwrap();
    assert_eq!(equal.matches("SPHERICAL_SURFACE").count(), 2);
    apply(&mut doc, json!({"op":"undo"})).unwrap();
    assert_eq!(doc.step().unwrap(), original);
    apply(&mut doc, json!({"op":"redo"})).unwrap();
    assert_eq!(doc.step().unwrap(), equal);
    apply(
        &mut doc,
        json!({"op":"set","id":2,"field":"/feature/height","value":20}),
    )
    .unwrap();
    assert_eq!(binding(&doc), key);
}

#[test]
fn independent_network_controls_recover_and_reject_invalid_laws() {
    let mut doc = Design::default();
    load(&mut doc, fixture("mixed")).unwrap();
    let key = binding(&doc);
    let old = doc.step().unwrap();
    for (field, value) in [
        ("edges/3", json!(80.)),
        ("vertices/0", json!(50.)),
        ("edges/0", json!(0.)),
    ] {
        let rev = doc.revision;
        let e=apply(&mut doc,json!({"op":"set","id":4,"field":format!("/feature/network_radii/{field}"),"value":value})).unwrap_err();
        assert!(e.contains("Edge 400000"), "{e}");
        assert_eq!(rev, doc.revision);
        assert_eq!(doc.step().unwrap(), old);
    }
    apply(
        &mut doc,
        json!({"op":"set","id":4,"field":"/feature/network_radii/vertices/1","value":2.25}),
    )
    .unwrap();
    let edited = doc.step().unwrap();
    assert_ne!(edited, old);
    apply(&mut doc, json!({"op":"undo"})).unwrap();
    assert_eq!(doc.step().unwrap(), old);
    apply(&mut doc, json!({"op":"redo"})).unwrap();
    assert_eq!(doc.step().unwrap(), edited);
    apply(
        &mut doc,
        json!({"op":"set","id":3,"field":"/feature/height","value":23}),
    )
    .unwrap();
    assert_eq!(binding(&doc), key);
    let mut wrong = saved(&doc);
    wrong[3]["feature"]["network_radii"]["edges"] = json!([2.]);
    assert!(load(&mut doc, wrong).unwrap_err().contains("count"));
    let mut stale = saved(&doc);
    stale[3]["feature"]["edge_ref"] = json!(format!("{key}.1"));
    assert!(load(&mut doc, stale).unwrap_err().contains("Reselect"));
}

#[test]
fn mixed_network_splits_non_tangent_four_way_corner() {
    // Shear only the upper apex. Some equatorial vertices can no longer
    // support a single ball tangent to all four inclined faces.
    let mut faces = vec![];
    for i in 0..8 {
        let top = if i & 4 == 0 {
            [3., 1., 10.]
        } else {
            [0., 0., -10.]
        };
        faces.push(vec![
            mul(BASIS[0], if i & 1 == 0 { 10. } else { -10. }),
            mul(BASIS[1], if i & 2 == 0 { 10. } else { -10. }),
            top,
        ]);
    }
    let network = network::Network::read(&faces).unwrap();
    let result = network.mixed(&NetworkRadii {
        edges: vec![1.; 12],
        vertices: vec![1.; 6],
    });
    let shell = result.unwrap();
    let count = shell
        .0
        .iter()
        .filter(|p| matches!(p.support, Support::Sphere { .. }))
        .count();
    assert!(count > 6 && count <= 12);
    shell
        .mesh(&Solid {
            origin: [0.; 3],
            axes: BASIS,
            layers: vec![],
        })
        .unwrap();
}

#[test]
fn old_uniform_network_keys_upgrade_without_geometry_changes() {
    let mut doc = Design::default();
    load(&mut doc, fixture("network")).unwrap();
    let step = doc.step().unwrap();
    let key = binding(&doc);
    let mut legacy = saved(&doc);
    legacy[3]["feature"]["edge_ref"] = json!("3/network/6/12");
    load(&mut doc, legacy).unwrap();
    assert_eq!(binding(&doc), key);
    assert_eq!(doc.step().unwrap(), step);
}

#[test]
fn tapered_reflex_network_keeps_its_vertex_and_rejects_overrun() {
    let mut doc = Design::default();
    load(&mut doc, fixture("tapered-l")).unwrap();
    let key = binding(&doc);
    assert!(key.contains("/reflex/"));
    let before = doc.step().unwrap();
    let revision = doc.revision;
    // The fourth and fifth walls meet on edge 14 in support-pair order.
    let bad = apply(
        &mut doc,
        json!({"op":"set","id":4,"field":"/feature/network_radii/edges/13","value":45}),
    )
    .unwrap_err();
    assert!(bad.contains("Network edge 14"), "{bad}");
    assert_eq!(doc.revision, revision);
    assert_eq!(doc.step().unwrap(), before);
    for (id, field, value) in [
        (4, "network_radii/edges/13", 1.3),
        (4, "network_radii/vertices/4", 1.4),
        (3, "height", 18.),
    ] {
        apply(
            &mut doc,
            json!({"op":"set","id":id,"field":format!("/feature/{field}"),"value":value}),
        )
        .unwrap();
        assert_eq!(binding(&doc), key);
    }
    let updated = doc.step().unwrap();
    assert_ne!(updated, before);
    let mut restored = Design::default();
    load(&mut restored, saved(&doc)).unwrap();
    assert_eq!(restored.step().unwrap(), updated);
}

#[test]
fn freeform_network_binds_real_owners() {
    let mut doc = Design::default();
    load(&mut doc, fixture("three-roofs")).unwrap();
    let nodes = saved(&doc);
    assert!(nodes[5]["feature"]["edge_ref"]
        .as_str()
        .unwrap()
        .ends_with("/1/4"));
    assert!(binding(&doc).ends_with("/4/2"));
    let step = doc.step().unwrap();
    let mut stale = nodes;
    stale[3]["id"] = json!(44);
    stale[4]["feature"]["right"] = json!(44);
    assert!(load(&mut doc, stale).unwrap_err().contains("Reselect"));
    assert_eq!(doc.step().unwrap(), step);
}

#[test]
fn rounding_neighbors_do_not_hide_open_or_duplicate_faces() {
    let stock = Solid {
        origin: [0.; 3],
        axes: BASIS,
        layers: vec![],
    };
    let build = |gap: f64, duplicate: bool| {
        let [x, y, z] = BASIS;
        let p = [5e-9 - 1e-13, 0., 0.];
        let mut shell = Shell::default();
        shell.polygon(&[p, y, x], mul(z, -1.));
        shell.polygon(&[p, x, z], mul(y, -1.));
        shell.polygon(&[add(p, [gap, 0., 0.]), z, y], mul(x, -1.));
        shell.polygon(&[x, y, z], [1.; 3]);
        if duplicate {
            shell.polygon(&[x, y, z], [1.; 3]);
        }
        shell.mesh(&stock)
    };
    assert!(build(2e-13, false).is_ok());
    assert!(build(2e-8, false).unwrap_err().contains("Open blend seam"));
    assert!(build(0., true).unwrap_err().contains("overlapping"));
}

#[test]
fn crossing_chains_are_commutative_and_fail_atomically() {
    for name in ["cross-crest", "cross-valley"] {
        let mut doc = Design::default();
        let nodes = fixture(name);
        load(&mut doc, nodes.clone()).unwrap();
        let step = doc.step().unwrap();
        let key = binding(&doc);
        assert!(key.contains("/free/grid/"));
        let rev = doc.revision;
        let err = apply(
            &mut doc,
            json!({"op":"set","id":9,"field":"/feature/radius","value":200}),
        )
        .unwrap_err();
        assert!(err.contains("Edge 600001"), "{err}");
        assert_eq!(doc.revision, rev);
        assert_eq!(doc.step().unwrap(), step);
        let mut swapped = nodes;
        for (i, j) in [(7, 8), (8, 7)] {
            swapped[i]["feature"]["corner"] = json!(600000 + j - 7);
            swapped[i]["feature"]["radius"] = json!(if j == 7 { 3 } else { 5 });
        }
        load(&mut doc, swapped).unwrap();
        assert_eq!(doc.step().unwrap(), step);
        let mut stale = saved(&doc);
        stale[4]["id"] = json!(55);
        stale[5]["feature"]["right"] = json!(55);
        assert!(load(&mut doc, stale).unwrap_err().contains("Reselect"));
        assert_eq!(doc.step().unwrap(), step);
    }
}

#[test]
fn terrace_has_independent_horizontal_and_vertical_reflex_edges() {
    let mut doc = Design::default();
    load(&mut doc, fixture("terrace")).unwrap();
    let key = binding(&doc);
    assert!(key.ends_with("/inside/[[4, 7], [10, 11]]"));
    let step = doc.step().unwrap();
    apply(
        &mut doc,
        json!({"op":"set","id":4,"field":"/feature/height","value":32}),
    )
    .unwrap();
    assert_eq!(binding(&doc), key);
    assert_ne!(doc.step().unwrap(), step);
    let valid = doc.step().unwrap();
    let mut invalid = saved(&doc);
    invalid[5]["feature"]["network_radii"]["edges"][0] = json!(60);
    assert!(load(&mut doc, invalid)
        .unwrap_err()
        .contains("Network edge"));
    assert_eq!(doc.step().unwrap(), valid);
}

#[test]
fn joined_inside_edges_regenerate_and_reject_overlapping_setbacks() {
    for (name, vertex) in [("notch", 7), ("plinth", 9)] {
        let mut doc = Design::default();
        load(&mut doc, fixture(name)).unwrap();
        let key = binding(&doc);
        if name == "plinth" {
            // Same incidence order as the independent volume integral.
            let topology = "network/9/21/49.43.83.89.46.86.94.4c.a8.b0.114.130.10c.128/inside/";
            assert!(key.contains(topology), "{key}");
        }
        let before = doc.step().unwrap();
        let mut nodes = saved(&doc);
        nodes[5]["feature"]["network_radii"]["vertices"][vertex] = json!(1.9);
        load(&mut doc, nodes).unwrap();
        assert_eq!(binding(&doc), key);
        let changed = doc.step().unwrap();
        assert_ne!(before, changed);
        let mut nodes = saved(&doc);
        nodes[5]["feature"]["network_radii"]["vertices"][vertex] = json!(30);
        assert!(load(&mut doc, nodes).is_err());
        assert_eq!(doc.step().unwrap(), changed);
    }
}

#[test]
fn fork_keeps_three_contacts_and_rejects_a_broken_radius_law() {
    let mut doc = Design::default();
    let mut nodes = fixture("fork");
    load(&mut doc, nodes.clone()).unwrap();
    let key = binding(&doc);
    assert!(key.contains("/free/fork/"));
    let before = doc.step().unwrap();
    nodes[5]["feature"]["end_radius"] = json!(80.);
    assert!(load(&mut doc, nodes.clone()).is_err());
    assert_eq!(doc.step().unwrap(), before);
    nodes[5]["feature"]["end_radius"] = json!(1.5);
    load(&mut doc, nodes).unwrap();
    assert_eq!(binding(&doc), key);
    assert_ne!(doc.step().unwrap(), before);
}

#[test]
fn unequal_roofs_keep_independent_arm_radii_across_edits() {
    let mut doc = Design::default();
    let mut nodes = fixture("rational-fork");
    load(&mut doc, nodes.clone()).unwrap();
    let key = binding(&doc);
    assert!(key.contains("/free/fork/"));
    for i in 0..3 {
        let step = doc.step().unwrap();
        nodes[5]["feature"]["network_radii"]["edges"][i] = json!(1.05);
        load(&mut doc, nodes.clone()).unwrap();
        assert_ne!(doc.step().unwrap(), step);
        assert_eq!(binding(&doc), key);
    }
    let step = doc.step().unwrap();
    nodes[5]["feature"]["network_radii"]["edges"][1] = json!(80.);
    assert!(load(&mut doc, nodes).is_err());
    assert_eq!(doc.step().unwrap(), step);
}

#[test]
fn inward_fans_meet_mixed_saddles() {
    for n in [4, 5, 7] {
        let ring = |i: usize, z| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            [30. * a.cos(), 30. * a.sin(), z]
        };
        let apex = [0., 0., 10.];
        let valley = |i| {
            let p = mul(add(ring(i, 0.), ring((i + 1) % n, 0.)), 0.5);
            [p[0], p[1], 10. + dot(p, ring(i, 0.)) / 45.]
        };
        let mut mesh: Mesh = vec![(0..n).rev().map(|i| ring(i, 0.)).collect()];
        for i in 0..n {
            let j = (i + 1) % n;
            mesh.push(vec![
                ring(i, 0.),
                ring(j, 0.),
                ring(j, 30.),
                valley(i),
                ring(i, 30.),
            ]);
            mesh.push(vec![apex, valley((i + n - 1) % n), ring(i, 30.), valley(i)]);
        }
        let net = reflex::Loft::panels(&mesh).unwrap();
        let law = NetworkRadii {
            edges: (0..net.edges.len())
                .map(|k| 0.55 + 0.005 * k as f64)
                .collect(),
            vertices: vec![0.45; net.vertices.len()],
        };
        // A short carrier radius pulls the saddle behind its rim endpoint.
        if n == 7 {
            let short = NetworkRadii {
                edges: vec![0.35; net.edges.len()],
                vertices: law.vertices.clone(),
            };
            assert!(matches!(net.mixed(&short), Err(e) if e.contains("setbacks")));
        }
        let shell = net.mixed(&law).unwrap_or_else(|e| panic!("Fan {n}: {e}"));
        assert!(shell.0.iter().any(
            |p| p.edges.len() == n && matches!(p.support, Support::Sphere { inward: true, .. })
        ));
        shell
            .mesh(&Solid {
                origin: [0.; 3],
                axes: BASIS,
                layers: vec![],
            })
            .unwrap();
    }
}

#[test]
fn linked_and_folded_radius_edits_are_atomic() {
    for (name, feature, count) in [
        ("linked-forks", 7usize, 5usize),
        ("return-fold", 1, 2),
        ("warped-fold", 1, 2),
        ("multispan-fold", 1, 2),
        ("smooth-fold", 1, 2),
        ("bowed-bridge", 7, 5),
        ("fork-chain", 9, 7),
    ] {
        let mut doc = Design::default();
        let mut nodes = fixture(name);
        load(&mut doc, nodes.clone()).unwrap();
        let key = binding(&doc);
        for i in 0..count {
            let before = doc.step().unwrap();
            nodes[feature]["feature"]["network_radii"]["edges"][i] = json!(1.01);
            load(&mut doc, nodes.clone()).unwrap();
            assert_ne!(doc.step().unwrap(), before);
            assert_eq!(binding(&doc), key);
        }
        let before = doc.step().unwrap();
        nodes[feature]["feature"]["network_radii"]["edges"][count - 1] = json!(100.);
        assert!(load(&mut doc, nodes.clone()).is_err());
        nodes[feature]["feature"]["network_radii"]["edges"] = json!([1.]);
        assert!(load(&mut doc, nodes).is_err());
        assert_eq!(doc.step().unwrap(), before);
    }
}

#[test]
fn crossing_saddle_with_two_valleys_and_two_ridges() {
    let height = |x: f64, y: f64| [x, y, 22. + 0.4 * x.abs() - 0.25 * y.abs()];
    let corners = [
        height(25., 18.),
        height(-25., 18.),
        height(-25., -18.),
        height(25., -18.),
    ];
    let floor = corners.map(|[x, y, _]| [x, y, 0.]);
    let mid = [
        height(0., 18.),
        height(-25., 0.),
        height(0., -18.),
        height(25., 0.),
    ];
    let mut mesh: Mesh = vec![floor.into_iter().rev().collect()];
    for i in 0..4 {
        let j = (i + 1) % 4;
        mesh.push(vec![floor[i], floor[j], corners[j], mid[i], corners[i]]);
        mesh.push(vec![height(0., 0.), mid[(i + 3) % 4], corners[i], mid[i]]);
    }
    let net = reflex::Loft::panels(&mesh).unwrap();
    let law = NetworkRadii {
        edges: (0..net.edges.len())
            .map(|i| 0.55 + 0.005 * i as f64)
            .collect(),
        vertices: vec![0.36; net.vertices.len()],
    };
    let shell = net.mixed(&law).unwrap();
    let stock = Solid {
        origin: [0.; 3],
        axes: BASIS,
        layers: vec![],
    };
    shell.mesh(&stock).unwrap();
    let saddle = shell
        .0
        .iter()
        .find_map(|piece| match &piece.support {
            Support::Patch(s) if s.net.len() == 3 && s.net[0].len() == 3 => Some(s),
            _ => None,
        })
        .unwrap();
    let point = saddle.at(0.5, 0.5);
    let du = sub(saddle.at(0.55, 0.5), point);
    let dv = sub(saddle.at(0.5, 0.55), point);
    assert!(du[2] * dv[2] < 0.);
}

#[test]
fn smooth_fold_knots_preserve_crease_identity_and_authored_controls() {
    let mut doc = Design::default();
    load(&mut doc, fixture("multispan-fold")).unwrap();
    let key = binding(&doc);
    let mut nodes = saved(&doc);
    nodes[0]["feature"] = fixture("smooth-fold")[0]["feature"].clone();
    load(&mut doc, nodes).unwrap();
    assert_eq!(binding(&doc), key);
    let before = doc.step().unwrap();
    let mut nodes = saved(&doc);
    let patch = &mut nodes[0]["feature"]["patch"];
    assert_eq!(patch["net"].as_array().unwrap().len(), 9);
    assert_eq!(
        patch["u"]["knots"],
        json!([0., 0., 0., 0.14, 0.3, 0.3, 0.7, 0.7, 0.84, 1., 1., 1.])
    );
    patch["net"][1][1][2] = json!(9.1);
    load(&mut doc, nodes).unwrap();
    assert_eq!(binding(&doc), key);
    assert_ne!(doc.step().unwrap(), before);
}

#[test]
fn cubic_fold_with_simple_and_double_knots_keeps_two_radii() {
    let mut nodes = fixture("return-fold");
    let patch = &mut nodes[0]["feature"]["patch"];
    // Fifteen authored rows become 22 only in the working chart.
    patch["u"] = json!({"degree":3, "knots":[0.,0.,0.,0.,0.1,0.2,0.3,0.3,0.3,
        0.7,0.7,0.7,0.82,0.82,0.9,1.,1.,1.,1.]});
    let profile = [
        (0., 8.),
        (3., 8.2),
        (7., 9.),
        (10., 9.5),
        (15., 10.5),
        (22., 12.),
        (18., 15.),
        (15., 20.),
        (13., 24.),
        (19., 26.),
        (23., 27.),
        (26., 28.),
        (31., 29.5),
        (35., 31.),
        (40., 32.),
    ];
    patch["net"] = json!(profile.map(|(x, z)| [[x, 0., z, 1.], [x, 25., z, 1.]]));
    let mut doc = Design::default();
    load(&mut doc, nodes).unwrap();
    assert_eq!(binding(&doc), "1/fold/[1, -1]");
    let before = doc.step().unwrap();
    let mut nodes = saved(&doc);
    assert_eq!(
        nodes[0]["feature"]["patch"]["net"]
            .as_array()
            .unwrap()
            .len(),
        15
    );
    nodes[1]["feature"]["network_radii"]["edges"] = json!([1.3, 2.1, 1.]);
    assert!(load(&mut doc, nodes).is_err());
    assert_eq!(doc.step().unwrap(), before);
}

#[test]
fn warped_fold_rejects_crease_reversal() {
    let mut doc = Design::default();
    let mut nodes = fixture("warped-fold");
    load(&mut doc, nodes.clone()).unwrap();
    let before = doc.step().unwrap();
    let net = &mut nodes[0]["feature"]["patch"]["net"];
    net[1][2][0] = json!(15.);
    net[2][2][0] = json!(15.);
    assert!(load(&mut doc, nodes).is_err());
    assert_eq!(doc.step().unwrap(), before);
}

#[test]
fn paired_valley_caps_meet_two_convex_end_planes() {
    let ring = [
        [-15., -15.],
        [0., -20.],
        [15., -15.],
        [15., 15.],
        [0., 20.],
        [-15., 15.],
    ];
    let base = ring.map(|[x, y]| [x, y, 0.]);
    let top = ring.map(|[x, y]| [x, y, 10. + 0.5 * f64::abs(x)]);
    let mut mesh: Mesh = vec![base.into_iter().rev().collect()];
    for i in 0..6 {
        let j = (i + 1) % 6;
        mesh.push(vec![base[i], base[j], top[j], top[i]]);
    }
    mesh.push(vec![top[0], top[1], top[4], top[5]]);
    mesh.push(vec![top[1], top[2], top[3], top[4]]);
    let net = reflex::Loft::panels(&mesh).unwrap();
    let law = NetworkRadii {
        edges: (0..net.edges.len())
            .map(|i| 0.7 + 0.005 * i as f64)
            .collect(),
        vertices: vec![0.4; net.vertices.len()],
    };
    let shell = net.mixed(&law).unwrap();
    let stock = Solid {
        origin: [0.; 3],
        axes: BASIS,
        layers: vec![],
    };
    shell.mesh(&stock).unwrap();
    assert_eq!(
        shell
            .0
            .iter()
            .filter(|piece| matches!(piece.support, Support::Sphere { .. }))
            .count(),
        net.vertices.len()
    );
}

#[test]
fn valley_with_three_and_four_way_ends() {
    let ring = [
        [-15., -15.],
        [0., -20.],
        [15., -15.],
        [15., 15.],
        [-15., 15.],
    ];
    let base = ring.map(|[x, y]| [x, y, 0.]);
    let t = ring.map(|[x, y]| [x, y, 10. + 0.5 * f64::abs(x)]);
    let m = [0., 15., 10.];
    let mut mesh: Mesh = vec![base.into_iter().rev().collect()];
    for i in 0..5 {
        let j = (i + 1) % 5;
        let mut face = vec![base[i], base[j], t[j]];
        if i == 3 {
            face.push(m);
        }
        face.push(t[i]);
        mesh.push(face);
    }
    mesh.push(vec![t[0], t[1], m, t[4]]);
    mesh.push(vec![t[1], t[2], t[3], m]);
    let net = reflex::Loft::panels(&mesh).unwrap();
    let mut law = NetworkRadii {
        edges: (0..net.edges.len())
            .map(|i| 0.7 + 0.005 * i as f64)
            .collect(),
        vertices: vec![0.4; net.vertices.len()],
    };
    let shell = net.mixed(&law).unwrap();
    shell
        .mesh(&Solid {
            origin: [0.; 3],
            axes: BASIS,
            layers: vec![],
        })
        .unwrap();
    law.edges.fill(30.);
    assert!(net.mixed(&law).is_err());
}

#[test]
fn fold_with_reversals_in_both_coordinates() {
    let mut nodes = fixture("return-fold");
    let net = &mut nodes[0]["feature"]["patch"]["net"];
    for j in 0..2 {
        net[1][j][2] = json!(7.);
    }
    let mut doc = Design::default();
    load(&mut doc, nodes.clone()).unwrap();
    let step = doc.step().unwrap();
    load(&mut doc, nodes.clone()).unwrap();
    assert_eq!(step, doc.step().unwrap());
    for j in 0..2 {
        nodes[0]["feature"]["patch"]["net"][3][j][2] = json!(9.);
    }
    assert!(load(&mut doc, nodes).is_err());
    assert_eq!(step, doc.step().unwrap());
}

#[test]
fn four_forks_close_a_loop() {
    let mut nodes = fixture("fork-chain");
    for (i, dx, dy, h) in [
        (3, 0., 0., 40.),
        (1, 0.45, 0., 34.),
        (0, 0., 0.3, 36.),
        (5, -0.45, 0., 34.),
        (7, 0., -0.3, 36.),
    ] {
        for row in nodes[i]["feature"]["patch"]["net"].as_array_mut().unwrap() {
            for q in row.as_array_mut().unwrap() {
                let (x, y) = (q[0].as_f64().unwrap(), q[1].as_f64().unwrap());
                // Common quadratic crown keeps each splice stationary.
                let crown = |v: f64| if v == 0. { 1. } else { 0. };
                q[2] = json!(h + crown(x) + crown(y) + dx * x + dy * y);
            }
        }
    }
    nodes[9]["feature"]["network_radii"] =
        json!({"edges":[0.65,0.8,0.92,0.95,0.83,0.79,0.87,0.72],"vertices":[0.7,0.9,0.75,0.81]});
    let mut doc = Design::default();
    load(&mut doc, nodes.clone()).unwrap();
    let key = binding(&doc);
    let before = doc.step().unwrap();
    nodes[9]["feature"]["network_radii"]["edges"][7] = json!(0.87);
    load(&mut doc, nodes.clone()).unwrap();
    assert_eq!(binding(&doc), key);
    let edited = doc.step().unwrap();
    assert_ne!(edited, before);
    let mut reopened = Design::default();
    load(&mut reopened, saved(&doc)).unwrap();
    assert_eq!(reopened.step().unwrap(), edited);
    nodes[9]["feature"]["network_radii"]["edges"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(load(&mut doc, nodes).is_err());
    assert_eq!(doc.step().unwrap(), edited);
}

#[test]
fn separated_fold_spans_have_no_global_projection() {
    let mut nodes = fixture("return-fold");
    for (i, z) in [8., 10., 12., 17., 26., 17., 14.].into_iter().enumerate() {
        for j in 0..2 {
            nodes[0]["feature"]["patch"]["net"][i][j][2] = json!(z);
        }
    }
    nodes[1]["feature"]["network_radii"]["edges"] = json!([0.35, 0.3]);
    let mut doc = Design::default();
    load(&mut doc, nodes.clone()).unwrap();
    let step = doc.step().unwrap();
    // The final span now crosses the first one.
    for j in 0..2 {
        nodes[0]["feature"]["patch"]["net"][5][j][0] = json!(15.);
        nodes[0]["feature"]["patch"]["net"][5][j][2] = json!(1.);
        nodes[0]["feature"]["patch"]["net"][6][j][2] = json!(2.);
    }
    assert!(load(&mut doc, nodes).is_err());
    assert_eq!(doc.step().unwrap(), step);
}

#[test]
fn two_branches_link_six_forks() {
    let mut doc = Design::default();
    let nodes = fixture("fork-ladder");
    for n in [5, 7, 9, 11] {
        let mut subset = nodes.as_array().unwrap()[..n].to_vec();
        subset.push(
            json!({"id":n+1,"feature":{"kind":"fillet","corner":600000,"body":n,"radius":0.5}}),
        );
        load(&mut doc, json!(subset)).unwrap_or_else(|e| panic!("node {n}: {e}"));
    }
    load(&mut doc, nodes).unwrap();
    doc.step().unwrap();
}

#[test]
fn mixed_fork_requires_one_ball_and_reselects_a_split() {
    let mut doc = Design::default();
    load(&mut doc, fixture("mixed-forks")).unwrap();
    let reference = binding(&doc);
    assert!(reference.contains("/free/linked/1/5/"));
    let original = doc.step().unwrap();
    let edit = |mut nodes: Value, index: usize, shift: f64, tilt: f64| {
        let net = &mut nodes[index]["feature"]["patch"]["net"];
        for row in net.as_array_mut().unwrap() {
            for q in row.as_array_mut().unwrap() {
                q[2] = json!(q[2].as_f64().unwrap() + shift + tilt * q[0].as_f64().unwrap());
            }
        }
        nodes
    };

    // Move the three-way site without changing its connection to the four-way ball.
    let shifted = edit(saved(&doc), 7, 0.12, 0.);
    load(&mut doc, shifted).unwrap();
    assert_eq!(binding(&doc), reference);
    let step = doc.step().unwrap();
    assert_ne!(step, original);
    let revision = doc.revision;

    // Keep the four-way intersection but break tangency at just the fourth roof.
    let tilted = edit(saved(&doc), 5, 0., -0.01);
    let err = load(&mut doc, tilted).unwrap_err();
    assert!(
        err.contains("Edge 600000") && err.contains("No common rolling ball at roof #6"),
        "{err}"
    );
    let split = edit(saved(&doc), 5, 1.2, 0.);
    assert!(load(&mut doc, split).unwrap_err().contains("Reselect"));
    let ball = |value: f64| json!({"op":"set","id":10,"field":"/feature/network_radii/vertices/0","value":value});
    let err = apply(&mut doc, ball(80.)).unwrap_err();
    assert!(
        err.contains("Edge 600000") && err.contains("Junction 1"),
        "{err}"
    );
    assert_eq!(doc.revision, revision);
    assert_eq!(doc.step().unwrap(), step);

    apply(&mut doc, ball(0.45)).unwrap();
    assert_ne!(doc.step().unwrap(), step);
    assert_eq!(binding(&doc), reference);
}

#[test]
fn uneven_branch_keeps_radii_on_rebuild_and_rejects_repartition() {
    check_branch_edit("uneven-tree", 4, "oblique-tree");
}

#[test]
fn collapsed_fan_edge_keeps_one_exact_apex() {
    // The two lower fans of the translated four-way pair close at these
    // corners. Even a sub-picometer loop can fail a STEP self-intersection check.
    for x in [-20., 20.] {
        let apex = [x, -20., 46.45471875, 1.];
        assert_eq!(fit::interpolate([apex; 7]).unwrap(), [apex; 7]);
    }
    assert!(fit::interpolate([[0.; 4]; 7]).is_err());
}

#[test]
fn polynomial_fans_keep_unit_weights_beside_a_rational_fillet() {
    let mut shell = Shell::default();
    let mut rows = vec![];
    for i in 0..=12 {
        let y = i as f64 / 12.;
        let roof = fit::interpolate(std::array::from_fn(|j| {
            let x = j as f64 / 6.;
            [x, y, x * x + y * y, 1.]
        }))
        .unwrap();
        let fillet = arc([1., y, 0.], [2., y, 0.], [2., y, 1.]);
        rows.push(vec![(roof, BASIS[2]), (fillet, BASIS[2])]);
    }
    assert!(fit::strip_with_roofs(&mut shell, &rows, 1).unwrap() < 1e-10);
    let Support::Patch(roof) = &shell.0[0].support else {
        panic!("expected a polynomial roof")
    };
    assert!(roof.net.iter().flatten().all(|p| p[3] == 1.));
    let Support::Patch(fillet) = &shell.0[1].support else {
        panic!("expected a rational fillet")
    };
    assert!(fillet.net.iter().all(|row| (row[1][3] - W).abs() < 1e-12));
}

#[test]
fn rotated_chains_reopen_across_tangent_and_shared_anchor_cases() {
    // The first strip turns back at 3 degrees. At 8 and 10 degrees
    // both corners of a wall use the same interior anchor.
    // The 11 and 12 degree exits also need a setback based on the fillet contact.
    for name in [
        "chain-3deg",
        "chain-8deg",
        "chain-10deg",
        "chain-11deg",
        "chain-12deg",
        "chain-7p5deg",
        "chain-8p5deg",
        "chain-11p5deg",
        "chain-12p5deg",
    ] {
        let mut doc = Design::default();
        load(&mut doc, fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let key = binding(&doc);
        let step = doc.step().unwrap();
        let mut reopened = Design::default();
        load(&mut reopened, saved(&doc)).unwrap();
        assert_eq!(binding(&reopened), key, "{name}");
        assert!(reopened.step().unwrap() == step, "{name}");
    }
}

#[test]
fn shifted_wall_overrun_keeps_the_last_valid_chain() {
    let mut doc = Design::default();
    let mut nodes = fixture("chain-clearance");
    load(&mut doc, nodes.clone()).unwrap();
    let revision = doc.revision;
    let original = doc.step().unwrap();
    let key = binding(&doc);
    // The third arm hits the positive X wall just 0.0593 mm from the corner.
    let tip = &mut nodes[9]["feature"]["network_radii"]["edges"][2];
    *tip = json!(0.36);
    let err = load(&mut doc, nodes.clone()).unwrap_err();
    assert!(
        err.contains("Edge 600000 on #9") && err.contains("Junction 2"),
        "{err}"
    );
    assert_eq!(doc.revision, revision);
    assert_eq!(binding(&doc), key);
    assert!(doc.step().unwrap() == original);
    nodes[9]["feature"]["network_radii"]["edges"][2] = json!(0.04);
    load(&mut doc, nodes).unwrap();
    assert_eq!(binding(&doc), key);
    assert!(doc.step().unwrap() != original);
}

#[test]
fn tilted_chain_keeps_its_pick_until_the_wall_crossings_change() {
    let mut doc = Design::default();
    load(&mut doc, fixture("tilted-center")).unwrap();
    let key = binding(&doc);
    let original = doc.step().unwrap();
    let with_pick = |name| {
        let mut nodes = fixture(name);
        nodes[9]["feature"]["edge_ref"] = json!(key);
        nodes
    };
    load(&mut doc, with_pick("tilted-chain")).unwrap();
    assert_eq!(binding(&doc), key);
    let moved = doc.step().unwrap();
    assert_ne!(moved, original);
    let mut reopened = Design::default();
    load(&mut reopened, saved(&doc)).unwrap();
    assert_eq!(reopened.step().unwrap(), moved);

    // At 2 degrees the outer trims leave through different stock sides.
    let revision = doc.revision;
    let err = load(&mut doc, with_pick("shifted-chain")).unwrap_err();
    assert!(err.contains(&key) && err.contains("Reselect"), "{err}");
    assert_eq!(doc.revision, revision);
    assert_eq!(doc.step().unwrap(), moved);
    load(&mut doc, fixture("shifted-chain")).unwrap();
    assert_ne!(binding(&doc), key);
}

#[test]
fn repeated_fours_move_together_and_reject_a_split() {
    let mut doc = Design::default();
    load(&mut doc, fixture("repeat-four")).unwrap();
    let key = binding(&doc);
    assert!(key.contains("/free/linked/1/7/"));
    let original = doc.step().unwrap();

    // Move both four-way sites by 0.75 mm. The shared anchor is at
    // z = 39.56766875, exactly on a STEP vertex rounding boundary.
    let mut nodes = saved(&doc);
    for i in [3, 5] {
        for row in nodes[i]["feature"]["patch"]["net"].as_array_mut().unwrap() {
            for q in row.as_array_mut().unwrap() {
                let z =
                    q[2].as_f64().unwrap() + 0.0235 * (0.75 * 0.75 - 1.5 * q[1].as_f64().unwrap());
                q[2] = json!((z * 1e12).round() / 1e12);
            }
        }
    }
    load(&mut doc, nodes).unwrap();
    assert_eq!(binding(&doc), key);
    let moved = doc.step().unwrap();
    assert_ne!(moved, original);
    let mut reopened = Design::default();
    load(&mut reopened, saved(&doc)).unwrap();
    assert_eq!(reopened.step().unwrap(), moved);

    // Lowering just one of the four roofs splits each ball in two.
    let revision = doc.revision;
    let mut split = fixture("repeat-offset");
    split[7]["feature"]["edge_ref"] = json!(key);
    let err = load(&mut doc, split).unwrap_err();
    assert!(err.contains(&key) && err.contains("Reselect"), "{err}");
    assert_eq!(doc.revision, revision);
    assert_eq!(doc.step().unwrap(), moved);
}

#[test]
fn split_wall_trims_survive_later_roofs_and_independent_outer_bridge_edits() {
    for name in ["long-four", "long-seven", "long-inward", "dense-12p5deg"] {
        let mut doc = Design::default();
        load(&mut doc, fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let key = binding(&doc);
        let original = doc.step().unwrap();
        let mut reopened = Design::default();
        load(&mut reopened, saved(&doc)).unwrap();
        assert_eq!(binding(&reopened), key);
        assert!(reopened.step().unwrap() == original, "{name}");
        if name == "long-four" {
            continue;
        }

        // The last two bridges use the same pair of roofs on opposite
        // sides of the stock. Edit only the positive side.
        let revision = doc.revision;
        let edit = |r: f64| json!({"op":"set","id":14,"field":"/feature/network_radii/edges/16","value":r});
        let error = apply(&mut doc, edit(800.)).unwrap_err();
        assert!(
            error.contains("Edge 600000") && error.contains("Junction"),
            "{error}"
        );
        assert_eq!(doc.revision, revision);
        assert!(doc.step().unwrap() == original);
        apply(&mut doc, edit(0.39)).unwrap();
        assert_eq!(binding(&doc), key);
        let recovered = doc.step().unwrap();
        assert!(recovered != original);
        let mut expected = saved(&reopened);
        expected[13]["feature"]["network_radii"]["edges"][16] = json!(0.39);
        assert_eq!(saved(&doc), expected);
        apply(&mut doc, json!({"op":"undo"})).unwrap();
        assert_eq!(saved(&doc), saved(&reopened));
        assert!(doc.step().unwrap() == original, "{name}");
        apply(&mut doc, json!({"op":"redo"})).unwrap();
        assert_eq!(saved(&doc), expected);
        assert!(doc.step().unwrap() == recovered, "{name}");
    }
}

#[test]
fn repeated_owner_pair_keeps_two_independent_splice_radii() {
    let mut doc = Design::default();
    load(&mut doc, fixture("repeat-chain")).unwrap();
    let key = binding(&doc);
    let previous = doc.step().unwrap();
    let rev = doc.revision;
    let radius =
        |r: f64| json!({"op":"set","id":10,"field":"/feature/network_radii/edges/9","value":r});
    let err = apply(&mut doc, radius(80.)).unwrap_err();
    assert!(
        err.contains("Edge 600000") && err.contains("Junction"),
        "{err}"
    );
    assert_eq!(doc.revision, rev);
    assert_eq!(doc.step().unwrap(), previous);
    apply(&mut doc, radius(0.42)).unwrap();
    assert_eq!(binding(&doc), key);
    assert_ne!(doc.step().unwrap(), previous);
    let nodes = saved(&doc);
    let radii = &nodes[9]["feature"]["network_radii"]["edges"];
    assert_eq!(radii[9], json!(0.42));
    assert_eq!(radii[10], json!(0.48));
}

#[test]
fn curved_valley_rejects_a_new_perimeter_interval() {
    let mut doc = Design::default();
    load(&mut doc, fixture("curved-valley")).unwrap();
    let reference = binding(&doc);
    let step = doc.step().unwrap();
    let revision = doc.revision;
    let mut changed = saved(&doc);
    // The central patch gains an exit at X = -20 between Y = 10.4
    // and 10.9. Its old five-bridge loop cannot keep the same binding.
    for row in changed[3]["feature"]["patch"]["net"]
        .as_array_mut()
        .unwrap()
    {
        for pole in row.as_array_mut().unwrap() {
            let x = pole[0].as_f64().unwrap();
            let y = pole[1].as_f64().unwrap();
            // Quadratic Bernstein coefficients of -0.0006 (x² + y²).
            pole[2] = json!(pole[2].as_f64().unwrap() - 0.0006 * (2. * (x * x + y * y) - 800.));
        }
    }
    let err = load(&mut doc, changed).unwrap_err();
    assert!(
        err.contains(&reference) && err.contains("Reselect"),
        "{err}"
    );
    assert_eq!(doc.revision, revision);
    assert_eq!(doc.step().unwrap(), step);
}

#[test]
fn curved_branch_rebuilds_and_rejects_a_straight_partition() {
    check_branch_edit("curved-tree", 6, "uneven-tree");
}

fn check_branch_edit(name: &str, layout: usize, alternate: &str) {
    let mut doc = Design::default();
    load(&mut doc, fixture(name)).unwrap();
    let reference = binding(&doc);
    assert!(reference.contains(&format!("/free/linked/1/{layout}/")));
    let original = doc.step().unwrap();

    // Shift one of the peripheral roofs. The short bridge moves but
    // its incidence and the saved order of the nine arm radii survive.
    let mut shifted = saved(&doc);
    for row in shifted[5]["feature"]["patch"]["net"]
        .as_array_mut()
        .unwrap()
    {
        for q in row.as_array_mut().unwrap() {
            q[2] = json!(q[2].as_f64().unwrap() - 0.035);
        }
    }
    load(&mut doc, shifted).unwrap();
    assert_eq!(binding(&doc), reference);
    let step = doc.step().unwrap();
    assert_ne!(step, original);
    let revision = doc.revision;

    // Same counts and body IDs, different partition and ordering.
    let mut other = fixture(alternate);
    other[11]["feature"]["edge_ref"] = json!(reference);
    assert!(load(&mut doc, other).unwrap_err().contains("Reselect"));
    let radius =
        |r: f64| json!({"op":"set","id":12,"field":"/feature/network_radii/edges/8","value":r});
    let error = apply(&mut doc, radius(80.)).unwrap_err();
    assert!(
        error.contains("Edge 600000") && error.contains("Junction"),
        "{error}"
    );
    assert_eq!(doc.revision, revision);
    assert_eq!(doc.step().unwrap(), step);
    apply(&mut doc, radius(0.65)).unwrap();
    assert_eq!(binding(&doc), reference);
    assert_ne!(doc.step().unwrap(), step);
}

#[test]
fn oblique_loop_keeps_all_three_bridges() {
    let mut doc = Design::default();
    let mut nodes = fixture("oblique-loop");
    load(&mut doc, nodes.clone()).unwrap();
    let key = binding(&doc);
    assert!(key.contains("free/linked/1/3/"));
    let mut step = doc.step().unwrap();
    for i in 3..6 {
        nodes[7]["feature"]["network_radii"]["edges"][i] = json!(0.94);
        load(&mut doc, nodes.clone()).unwrap();
        assert_eq!(binding(&doc), key);
        let edited = doc.step().unwrap();
        assert_ne!(edited, step);
        step = edited;
    }
    nodes[7]["feature"]["network_radii"]["edges"][4] = json!(100.);
    assert!(load(&mut doc, nodes).is_err());
    assert_eq!(step, doc.step().unwrap());
}

#[test]
fn central_fork_sews_to_three_peripheral_junctions() {
    let mut doc = Design::default();
    load(&mut doc, fixture("oblique-tree")).unwrap();
    assert!(binding(&doc).contains("/[[7, 8, 9],"));
    let mut reopened = Design::default();
    load(&mut reopened, saved(&doc)).unwrap();
    assert_eq!(binding(&reopened), binding(&doc));
    assert_eq!(reopened.step().unwrap(), doc.step().unwrap());
}

#[test]
fn two_arms_can_exit_one_stock_side() {
    let mut doc = Design::default();
    let mut nodes = fixture("oblique-double-exit");
    load(&mut doc, nodes.clone()).unwrap();
    let step = doc.step().unwrap();
    nodes[11]["feature"]["network_radii"]["edges"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(load(&mut doc, nodes).is_err());
    assert_eq!(doc.step().unwrap(), step);
}

#[test]
fn section_and_member_overruns_leave_the_prior_solid_untouched() {
    for name in [
        "independent-notch",
        "section-return",
        "weave",
        "mixed-members",
        "mixed-l",
        "fold",
        "fold-contact",
        "saddle-fork",
        "pinch",
    ] {
        let mut doc = Design::default();
        let data = fixture(name);
        let last = data.as_array().unwrap().last().unwrap();
        let edge = last["feature"]["corner"].as_u64().unwrap();
        load(&mut doc, data.clone()).unwrap();
        let before = doc.step().unwrap();
        let revision = doc.revision;
        let edit = json!({"op":"set","id":last["id"],"field":"/feature/radius","value":1000});
        let err = apply(&mut doc, edit).unwrap_err();
        assert!(err.contains(&format!("Edge {edge}")), "{name}: {err}");
        assert_eq!(doc.revision, revision);
        assert_eq!(doc.step().unwrap(), before);
    }
}

#[test]
fn stable_network_resize_and_tangent_reselection() {
    let mut doc = Design::default();
    load(&mut doc, fixture("mixed-members")).unwrap();
    let refs = saved(&doc);
    let before = doc.step().unwrap();
    apply(
        &mut doc,
        json!({"op":"set","id":1,"field":"/feature/width","value":48}),
    )
    .unwrap();
    let after = doc.step().unwrap();
    assert_ne!(before, after);
    assert_eq!(
        refs.as_array().unwrap()[2..],
        saved(&doc).as_array().unwrap()[2..]
    );
    apply(&mut doc, json!({"op":"undo"})).unwrap();
    assert_eq!(doc.step().unwrap(), before);
    apply(&mut doc, json!({"op":"redo"})).unwrap();
    assert_eq!(doc.step().unwrap(), after);

    let mut fork = fixture("saddle-fork");
    fork.as_array_mut().unwrap().truncate(4);
    load(&mut doc, fork).unwrap();
    let mut pinch = fixture("pinch");
    pinch[3]["feature"]["edge_ref"] = json!(binding(&doc));
    let before = doc.step().unwrap();
    assert!(load(&mut doc, pinch).unwrap_err().contains("Reselect"));
    assert_eq!(doc.step().unwrap(), before);
}

#[test]
fn every_network_member_can_have_a_distinct_radius() {
    for (name, keep, base, n) in [
        ("mixed-members", 3, 410000, 12),
        ("network", 4, 410000, 12),
        ("mixed-l", 3, 420000, 18),
    ] {
        let mut data = fixture(name);
        let nodes = data.as_array_mut().unwrap();
        nodes.truncate(keep);
        for i in 0..n {
            let radius = if name == "mixed-l" {
                (if i % 3 == 0 { 3. } else { 1. }) + i as f64 / 16.
            } else {
                1.25 + i as f64 / 8.
            };
            let body = nodes.len();
            nodes.push(json!({"id":body+1,"feature":{"kind":"fillet","body":body,"corner":base+i,"radius":radius}}));
        }
        let mut doc = Design::default();
        let reply = load(&mut doc, data).unwrap_or_else(|e| panic!("{name}: {e}"));
        let bodies = reply["scene"]["bodies"].as_array().unwrap();
        assert_eq!(bodies.len(), 1);
        assert!(bodies[0]["blend_refs"]
            .as_object()
            .is_none_or(|r| r.is_empty()));
        assert!(doc.step().unwrap().contains("MANIFOLD_SOLID_BREP"));
    }
}

#[test]
fn a_consumed_network_remains_available_to_a_second_child() {
    let mut data = fixture("mixed-members");
    let nodes = data.as_array_mut().unwrap();
    nodes.truncate(4);
    nodes.push(json!({"id":5,"feature":{"kind":"fillet","body":3,"corner":410001,"radius":2.5},"pose":{"x":80}}));
    let reply = load(&mut Design::default(), data).unwrap();
    assert_eq!(reply["scene"]["bodies"].as_array().unwrap().len(), 2);
}

#[test]
fn split_contacts_and_lost_multiplicity_invalidate_branch_picks() {
    let mut doc = Design::default();
    let mut river = fixture("river");
    river.as_array_mut().unwrap().truncate(4);
    load(&mut doc, river).unwrap();
    let step = doc.step().unwrap();
    let revision = doc.revision;
    for name in ["weave", "quartic"] {
        let mut next = fixture(name);
        next[3]["feature"]["edge_ref"] = json!(binding(&doc));
        let err = load(&mut doc, next).unwrap_err();
        assert!(err.contains("Reselect"), "{err}");
        assert_eq!(doc.revision, revision);
        assert_eq!(doc.step().unwrap(), step);
    }
}

#[test]
fn corner_graph_survives_resize_but_rejects_removed_notch() {
    let mut doc = Design::default();
    load(&mut doc, fixture("independent-notch")).unwrap();
    let old = doc.step().unwrap();
    let key = binding(&doc);
    apply(
        &mut doc,
        json!({"op":"set","id":1,"field":"/feature/width","value":50}),
    )
    .unwrap();
    assert_eq!(binding(&doc), key);
    assert_ne!(doc.step().unwrap(), old);
    apply(&mut doc, json!({"op":"undo"})).unwrap();
    assert_eq!(doc.step().unwrap(), old);
    let mut data = saved(&doc);
    data[3]["pose"]["z"] = json!(0);
    let err = load(&mut doc, data).unwrap_err();
    assert!(err.contains("Reselect"), "{err}");
    assert_eq!(doc.step().unwrap(), old);
}

#[test]
fn every_edge_of_a_notched_block_can_keep_its_own_radius() {
    let mut data = fixture("independent-notch");
    let nodes = data.as_array_mut().unwrap();
    nodes.truncate(6);
    for k in 0..21 {
        nodes.push(json!({"id":k+7,"feature":{"body":k+6,"kind":"fillet","corner":430000+k,"radius":1.25+0.0625*k as f64}}));
    }
    let mut doc = Design::default();
    let state = load(&mut doc, data).unwrap();
    assert!(state["scene"]["bodies"][0]["blend_refs"]
        .as_object()
        .is_none_or(|r| r.is_empty()));
    let step = doc.step().unwrap();
    assert_eq!(step.matches("B_SPLINE_SURFACE(1,6,").count(), 21);
    assert!(!step.contains("SPHERICAL_SURFACE"));
}

#[test]
fn paired_ridge_caps_inside_an_open_pocket() {
    // Cut a V-bottomed pocket through the left wall. The ridge at X=0
    // meets three reflex edges at each end, unlike the exterior valley.
    let ring = [
        [-15., -15.],
        [0., -20.],
        [15., -15.],
        [15., 15.],
        [0., 20.],
        [-15., 15.],
    ];
    let lip = ring.map(|[x, y]| [x, y, 35.]);
    let bed = ring.map(|[x, y]| [x, y, 10. + 0.5 * f64::abs(x)]);
    let top = [
        [-11., -35., 35.],
        [30., -35., 35.],
        [30., 35., 35.],
        [-11., 35., 35.],
    ];
    let base = top.map(|[x, y, _]| [x, y, 0.]);
    let toe = [-18., 0., 0.];
    let sill = [-18., 0., 19.];
    let mut mesh: Mesh = vec![base.into_iter().chain([toe]).rev().collect()];
    for i in 0..3 {
        mesh.push(vec![base[i], base[i + 1], top[i + 1], top[i]]);
    }
    mesh.push(vec![base[3], toe, sill, bed[5], lip[5], top[3]]);
    mesh.push(vec![toe, base[0], top[0], lip[0], bed[0], sill]);
    mesh.push(top.into_iter().chain(lip.into_iter().rev()).collect());
    for i in 0..5 {
        mesh.push(vec![lip[i], lip[i + 1], bed[i + 1], bed[i]]);
    }
    mesh.push(vec![bed[0], bed[1], bed[4], bed[5], sill]);
    mesh.push(vec![bed[1], bed[2], bed[3], bed[4]]);
    let net = reflex::Loft::panels(&mesh).unwrap();
    let mut law = NetworkRadii {
        edges: (0..net.edges.len())
            .map(|i| 0.5 + 0.005 * i as f64)
            .collect(),
        vertices: vec![0.27; net.vertices.len()],
    };
    let shell = net.mixed(&law).unwrap();
    let stock = Solid {
        origin: [0.; 3],
        axes: BASIS,
        layers: vec![],
    };
    let rounded = shell.mesh(&stock).unwrap();
    assert!((volume(&rounded) / volume(&mesh) - 1.).abs() < 0.01);
    assert!(
        shell
            .0
            .iter()
            .filter(|p| matches!(p.support, Support::Sphere { inward: true, .. }))
            .count()
            >= 2
    );
    law.edges.fill(30.);
    assert!(net.mixed(&law).is_err());
}

#[test]
fn repeated_roof_triple_keeps_both_sites_and_rejects_a_lost_bridge() {
    let mut doc = Design::default();
    load(&mut doc, fixture("twin-forks")).unwrap();
    let key = binding(&doc);
    assert_eq!(
        key,
        "5/free/linked/1/3/[[1, 1, 2, 2, 4], [1, 1, 4, 2, 2]]/[[0, 5, 0, 1, 2], [0, 3, 4, 0, 5]]"
    );
    let before = doc.step().unwrap();
    assert_eq!(before.matches("SPHERICAL_SURFACE").count(), 2);
    let mut edited = saved(&doc);
    edited[5]["feature"]["network_radii"]["edges"][4] = json!(1.23);
    load(&mut doc, edited).unwrap();
    assert_eq!(binding(&doc), key);
    let after = doc.step().unwrap();
    assert_ne!(before, after);
    // Drop the third graph below the entire ridge. Its previous
    // bridge cannot bind to the ordinary two-roof seam.
    let mut missing = saved(&doc);
    for row in missing[3]["feature"]["patch"]["net"]
        .as_array_mut()
        .unwrap()
    {
        for pt in row.as_array_mut().unwrap() {
            pt[2] = json!(pt[2].as_f64().unwrap() - 6.);
        }
    }
    let rev = doc.revision;
    let err = load(&mut doc, missing).unwrap_err();
    assert!(err.contains("Reselect"), "{err}");
    assert_eq!(doc.revision, rev);
    assert_eq!(doc.step().unwrap(), after);
}

#[test]
fn independent_fold_stations_preserve_selection_and_reject_a_crease() {
    let mut doc = Design::default();
    load(&mut doc, fixture("fold-contact")).unwrap();
    let key = binding(&doc);
    let mut nodes = fixture("fold-stations");
    nodes[3]["feature"]["edge_ref"] = json!(key);
    load(&mut doc, nodes).unwrap();
    assert_eq!(binding(&doc), key);
    let step = doc.step().unwrap();
    let mut changed = saved(&doc);
    let patch = &mut changed[0]["feature"]["patch"];
    patch["u"]["knots"] = json!([0., 0., 0., 0.375, 0.375, 1., 1., 1.]);
    let rows = patch["net"].as_array_mut().unwrap();
    let mut extra = rows[1].clone();
    for point in extra.as_array_mut().unwrap() {
        point[0] = json!(-5.);
        point[2] = json!(point[2].as_f64().unwrap() + 2.);
    }
    rows.insert(2, extra);
    assert!(load(&mut doc, changed).is_err());
    assert_eq!(doc.step().unwrap(), step);
}

#[test]
fn grid_pick_follows_the_inside_upright_after_resize_and_renumbering() {
    let mut doc = Design::default();
    let mut data = fixture("inside-upright");
    data.as_array_mut().unwrap().insert(
        0,
        json!({"id":40,"feature":{"kind":"circle","x":110,"y":0,"radius":2}}),
    );
    load(&mut doc, data).unwrap();
    let key = binding(&doc);
    let before = doc.step().unwrap();
    // Move only the inner wall from y=14 to y=16. The stock bounds stay fixed.
    apply(
        &mut doc,
        json!({"op":"set","id":1,"field":"/feature/segments/3/length","value":16}),
    )
    .unwrap();
    assert_eq!(binding(&doc), key);
    let resized = doc.step().unwrap();
    assert_ne!(resized, before);
    let mut data = saved(&doc);
    data.as_array_mut().unwrap().swap(0, 1);
    // Start the same contour one vertex later. Pick 5 now belongs to a different wall.
    let path = &mut data[0]["feature"];
    path["x"] = json!(44);
    let segments = path["segments"].as_array_mut().unwrap();
    segments.remove(0);
    segments.push(json!({"length":16,"angle":270,"sweep":0}));
    let mut reopened = Design::default();
    load(&mut reopened, data.clone()).unwrap();
    assert_eq!(binding(&reopened), key);
    assert_eq!(saved(&reopened)[3]["feature"]["corner"], 4);
    let mut explicit = Design::default();
    data[3]["feature"]
        .as_object_mut()
        .unwrap()
        .remove("edge_ref");
    data[3]["feature"]["corner"] = json!(4);
    load(&mut explicit, data).unwrap();
    assert_eq!(reopened.step().unwrap(), explicit.step().unwrap());
    let mut restored = Design::default();
    load(&mut restored, saved(&reopened)).unwrap();
    assert_eq!(binding(&restored), key);
    assert_eq!(restored.step().unwrap(), reopened.step().unwrap());
}

#[test]
fn grid_pick_requires_reselection_after_rim_split_and_merge() {
    let mut doc = Design::default();
    let mut base = fixture("inside-upright");
    base[2]["feature"]["corner"] = json!(17);
    load(&mut doc, base.clone()).unwrap();
    let mut split = saved(&doc);
    // A six millimetre notch divides the upper rim at y=14 into two spans.
    let segments = split[0]["feature"]["segments"].as_array_mut().unwrap();
    segments.pop();
    for angle in [180, 270, 180, 90, 180] {
        segments.push(json!({"length":6,"angle":angle,"sweep":0}));
    }
    let reject = |doc: &mut Design, data: &Value| {
        let previous = saved(doc);
        let step = doc.step().unwrap();
        let revision = doc.revision;
        for preview in [true, false] {
            let cmd = json!({"op":"load","nodes":data});
            let err = doc.edit(revision, &cmd.to_string(), preview).unwrap_err();
            assert!(err.contains("Reselect"), "{err}");
            assert_eq!(doc.revision, revision);
            assert_eq!(saved(doc), previous);
            assert_eq!(doc.step().unwrap(), step);
        }
    };
    reject(&mut doc, &split);
    split[2]["feature"]
        .as_object_mut()
        .unwrap()
        .remove("edge_ref");
    split[2]["feature"]["corner"] = json!(25);
    load(&mut doc, split).unwrap();
    base[2]["feature"]["edge_ref"] = json!(binding(&doc));
    reject(&mut doc, &base);
}

#[test]
fn grid_pick_upgrades_only_an_exact_legacy_match() {
    let mut data = fixture("inside-upright");
    data[2]["feature"]["edge_ref"] =
        json!("2/edge/18/[40909091, 43750000, 0]/[40909091, 43750000, 100000000]");
    data[2]["feature"]["corner"] = json!(1);
    let mut doc = Design::default();
    load(&mut doc, data.clone()).unwrap();
    assert_eq!(saved(&doc)[2]["feature"]["corner"], 5);
    assert!(binding(&doc).starts_with("2/edge/grid/"));
    data[0]["feature"]["segments"][3]["length"] = json!(16);
    assert!(load(&mut doc, data).unwrap_err().contains("Reselect"));
}

#[test]
fn curved_picks_follow_the_same_supports_across_renumbering() {
    for (base, edited, old, new, legacy) in [
        ("rim-flush", "rim-stepped", 100002, 100004, "8/rim/u<d>/2"),
        (
            "seam-hidden",
            "seam-exposed",
            600000,
            600001,
            "5/free/0/1/2",
        ),
    ] {
        let mut doc = Design::default();
        load(&mut doc, fixture(base)).unwrap();
        let original = doc.step().unwrap();
        let key = binding(&doc);
        let mut migrated = fixture(base);
        let last = migrated.as_array().unwrap().len() - 1;
        migrated[last]["feature"]["edge_ref"] = json!(legacy);
        load(&mut doc, migrated).unwrap();
        assert_eq!(binding(&doc), key);
        assert!(doc.step().unwrap() == original);
        let mut explicit = Design::default();
        load(&mut explicit, fixture(edited)).unwrap();
        let expected = explicit.step().unwrap();
        assert!(expected != original);
        let mut data = fixture(edited);
        data[last] = saved(&doc)[last].clone();
        assert_eq!(data[last]["feature"]["corner"], old);
        // Reorder independent sketches or roof definitions as well.
        if base == "rim-flush" {
            let sketch = data.as_array_mut().unwrap().remove(2);
            data.as_array_mut().unwrap().insert(0, sketch);
        } else {
            data.as_array_mut().unwrap().swap(0, 1);
        }
        load(&mut doc, data).unwrap();
        assert_eq!(binding(&doc), key);
        assert_eq!(saved(&doc)[last]["feature"]["corner"], new);
        assert!(doc.step().unwrap() == expected);
        let mut reopened = Design::default();
        load(&mut reopened, saved(&doc)).unwrap();
        assert_eq!(binding(&reopened), key);
        assert!(reopened.step().unwrap() == expected);
        apply(&mut doc, json!({"op":"undo"})).unwrap();
        assert!(doc.step().unwrap() == original);
        apply(&mut doc, json!({"op":"redo"})).unwrap();
        assert!(doc.step().unwrap() == expected);
    }
}

#[test]
fn curved_picks_reject_lost_shoulders_and_replaced_seams_atomically() {
    for (mut initial, mut changed) in [
        (fixture("rim-stepped"), fixture("rim-flush")),
        (fixture("seam-hidden"), fixture("three-roofs")),
    ] {
        let last = initial.as_array().unwrap().len() - 1;
        if last == 8 {
            // Remove the outside shoulder while the bore reuses its handle.
            initial[last]["feature"]["corner"] = json!(100002);
        } else {
            // The middle roof separates faces 1 and 2.
            changed.as_array_mut().unwrap().pop();
        }
        let mut doc = Design::default();
        load(&mut doc, initial).unwrap();
        let prior = saved(&doc);
        let revision = doc.revision;
        let step = doc.step().unwrap();
        changed[last] = prior[last].clone();
        let cmd = json!({"op":"load","nodes":changed}).to_string();
        for preview in [true, false] {
            let error = doc.edit(revision, &cmd, preview).unwrap_err();
            assert!(error.contains("Reselect"), "{error}");
            assert_eq!(doc.revision, revision);
            assert_eq!(saved(&doc), prior);
            assert!(doc.step().unwrap() == step);
        }
        changed[last]["feature"]
            .as_object_mut()
            .unwrap()
            .remove("edge_ref");
        load(&mut doc, changed).unwrap();
        assert_ne!(binding(&doc), prior[last]["feature"]["edge_ref"]);
    }
}

#[test]
fn crossing_picks_follow_physical_radius_ends_in_both_directions() {
    for (from, to, legacy) in [
        ("branch-straight", "branch-bent", "3/fork/0/1/2"),
        (
            "branch-bent",
            "branch-straight",
            "3/graph/0/1/0/[0, 1, 0]/[0, 1, 0]/1/2",
        ),
    ] {
        let mut doc = Design::default();
        load(&mut doc, fixture(from)).unwrap();
        let before = saved(&doc);
        let original = doc.step().unwrap();
        let mut old = before.clone();
        old[3]["feature"]["edge_ref"] = json!(legacy);
        load(&mut doc, old).unwrap();
        assert_eq!(saved(&doc), before);

        let mut reference = Design::default();
        load(&mut reference, fixture(to)).unwrap();
        let expected = reference.step().unwrap();
        let mut next = before.clone();
        let sources = fixture(to);
        next[0] = sources[1].clone();
        next[1] = sources[0].clone();
        let revision = doc.revision;
        doc.edit(
            revision,
            &json!({"op":"load","nodes":next}).to_string(),
            true,
        )
        .unwrap();
        assert_eq!(doc.revision, revision);
        assert_eq!(saved(&doc), before);
        load(&mut doc, next).unwrap();
        let after = saved(&doc);
        assert_eq!(
            after.as_array().unwrap()[3..],
            saved(&reference).as_array().unwrap()[3..]
        );
        assert!(doc.step().unwrap() == expected);
        let mut reopened = Design::default();
        load(&mut reopened, after.clone()).unwrap();
        assert_eq!(saved(&reopened), after);
        assert!(reopened.step().unwrap() == expected);
        apply(&mut doc, json!({"op":"undo"})).unwrap();
        assert!(doc.step().unwrap() == original);
        apply(&mut doc, json!({"op":"redo"})).unwrap();
        assert!(doc.step().unwrap() == expected);
    }
}

#[test]
fn crossing_picks_reject_changed_envelope_or_lost_crossing_atomically() {
    for name in ["branch-straight", "branch-bent"] {
        let mut doc = Design::default();
        load(&mut doc, fixture(name)).unwrap();
        let before = saved(&doc);
        let revision = doc.revision;
        let step = doc.step().unwrap();
        let mut flipped = before.clone();
        flipped[0]["feature"] = before[1]["feature"].clone();
        flipped[1]["feature"] = before[0]["feature"].clone();
        flipped[2]["feature"]["mode"] = json!("intersect");
        let mut removed = fixture("river");
        removed.as_array_mut().unwrap().truncate(4);
        removed[3] = before[3].clone();
        for nodes in [flipped, removed] {
            let command = json!({"op":"load","nodes":nodes}).to_string();
            for preview in [true, false] {
                let err = doc.edit(revision, &command, preview).unwrap_err();
                assert!(err.contains("Reselect"), "{err}");
                assert_eq!(doc.revision, revision);
                assert_eq!(saved(&doc), before);
                assert!(doc.step().unwrap() == step);
            }
        }
    }
}

#[test]
fn grid_chains_survive_transposed_boolean_pairs_and_reopen() {
    for name in ["grid-repeat", "cross-valley", "cross-crest"] {
        let mut doc = Design::default();
        load(&mut doc, fixture(name)).unwrap();
        let original = saved(&doc);
        let step = doc.step().unwrap();
        let mut next = original.clone();
        // (A union B) union (C union D) -> (A union C) union (B union D).
        // Keep all four roof IDs and every saved downstream fillet.
        next.as_array_mut().unwrap().swap(1, 3);
        next[2]["feature"]["right"] = json!(4);
        next[5]["feature"]["left"] = json!(2);
        let revision = doc.revision;
        doc.edit(
            revision,
            &json!({"op":"load","nodes":next}).to_string(),
            true,
        )
        .unwrap();
        assert_eq!(doc.revision, revision);
        assert_eq!(saved(&doc), original);
        load(&mut doc, next).unwrap();
        let rebound = saved(&doc);
        let count = rebound.as_array().unwrap().len() - 7;
        for i in 0..count {
            let mut expected = original[7 + i]["feature"].clone();
            expected["corner"] = json!(600000 + (i + count / 2) % count);
            assert_eq!(rebound[7 + i]["feature"], expected);
        }
        assert!(doc.step().unwrap() == step);
        let mut reopened = Design::default();
        load(&mut reopened, rebound.clone()).unwrap();
        assert_eq!(saved(&reopened), rebound);
        assert!(reopened.step().unwrap() == step);
        apply(&mut doc, json!({"op":"undo"})).unwrap();
        assert_eq!(saved(&doc), original);
        apply(&mut doc, json!({"op":"redo"})).unwrap();
        assert_eq!(saved(&doc), rebound);
    }
}

#[test]
fn grid_chains_upgrade_exact_keys_and_reject_changed_cell_layout() {
    let mut doc = Design::default();
    load(&mut doc, fixture("grid-repeat")).unwrap();
    let original = saved(&doc);
    let step = doc.step().unwrap();
    let mut old = original.clone();
    for i in 0..4 {
        old[i + 7]["feature"]["edge_ref"] = json!(format!(
            "{}/free/grid/Linear(1)/1/[1, 2]/[4, 5]/[0, 1, 0]/[0, 1, 0]/{i}",
            7 + i
        ));
    }
    load(&mut doc, old).unwrap();
    assert_eq!(saved(&doc), original);
    let revision = doc.revision;
    let mut merged = fixture("cross-valley");
    merged[7] = original[7].clone();
    let mut changed = original.clone();
    changed[4]["id"] = json!(55);
    changed[5]["feature"]["right"] = json!(55);
    for nodes in [merged, changed] {
        let command = json!({"op":"load","nodes":nodes}).to_string();
        for preview in [true, false] {
            let err = doc.edit(revision, &command, preview).unwrap_err();
            assert!(err.contains("Reselect"), "{err}");
            assert_eq!(doc.revision, revision);
            assert_eq!(saved(&doc), original);
            assert!(doc.step().unwrap() == step);
        }
    }
}

#[test]
fn grid_chains_track_moving_roots_on_a_rectangular_layout() {
    // Two X creases and just one Y crease. Transposing the solver shifts
    // the X handles by one and the Y handle by two.
    let mut nodes = fixture("grid-repeat");
    nodes.as_array_mut().unwrap().pop();
    let mut doc = Design::default();
    for root in [8., 9.] {
        for i in [0, 1, 3, 4] {
            let a = if i == 0 || i == 3 { 0.015 } else { -0.015 };
            let b = if i < 2 { -0.3 } else { 0.3 };
            for row in nodes[i]["feature"]["patch"]["net"].as_array_mut().unwrap() {
                for q in row.as_array_mut().unwrap() {
                    let square = if q[0].as_f64().unwrap() == 0. {
                        -400.
                    } else {
                        400.
                    };
                    q[2] = json!(20. + a * (square - root * root) + b * q[1].as_f64().unwrap());
                }
            }
        }
        load(&mut doc, nodes).unwrap();
        nodes = saved(&doc);
    }
    let step = doc.step().unwrap();
    nodes.as_array_mut().unwrap().swap(1, 3);
    nodes[2]["feature"]["right"] = json!(4);
    nodes[5]["feature"]["left"] = json!(2);
    load(&mut doc, nodes).unwrap();
    let after = saved(&doc);
    for (i, handle) in [600001, 600002, 600000].iter().enumerate() {
        assert_eq!(after[7 + i]["feature"]["corner"], json!(handle));
    }
    assert!(doc.step().unwrap() == step);
}

fn swap_linked_roofs(nodes: &mut Value) {
    nodes.as_array_mut().unwrap().swap(1, 3);
    for i in [1, 3] {
        nodes[i + 1]["feature"]["right"] = nodes[i]["id"].clone();
    }
}

#[test]
fn linked_picks_move_balls_exits_and_both_halves_of_bridges() {
    let mut doc = Design::default();
    load(&mut doc, fixture("curved-tree")).unwrap();
    let original = saved(&doc);
    let mut changed = original.clone();
    swap_linked_roofs(&mut changed);
    let revision = doc.revision;
    doc.edit(
        revision,
        &json!({"op":"load","nodes":changed}).to_string(),
        true,
    )
    .unwrap();
    assert_eq!(doc.revision, revision);
    assert_eq!(saved(&doc), original);
    load(&mut doc, changed).unwrap();
    let moved = saved(&doc);
    let mut explicit = fixture("curved-tree");
    swap_linked_roofs(&mut explicit);
    let old = &original[11]["feature"]["network_radii"];
    // The peripheral sites for roofs 6 and 10 trade places. The two
    // exterior arms at each move together, as does their common bridge.
    explicit[11]["feature"]["network_radii"] = json!({
        "vertices": ([0,3,2,1].map(|i:usize| old["vertices"][i].clone())),
        "edges": ([4,5,2,3,0,1,8,7,6].map(|i:usize| old["edges"][i].clone())),
    });
    let mut reference = Design::default();
    load(&mut reference, explicit).unwrap();
    assert_eq!(moved, saved(&reference));
    let step = reference.step().unwrap();
    assert!(doc.step().unwrap() == step);
    let mut fresh = Design::default();
    load(&mut fresh, moved.clone()).unwrap();
    assert_eq!(saved(&fresh), moved);
    assert!(fresh.step().unwrap() == step);
    apply(&mut doc, json!({"op":"undo"})).unwrap();
    assert_eq!(saved(&doc), original);
    apply(&mut doc, json!({"op":"redo"})).unwrap();
    assert_eq!(saved(&doc), moved);
    let mut back = moved;
    swap_linked_roofs(&mut back);
    load(&mut doc, back).unwrap();
    assert_eq!(saved(&doc), original);
}

#[test]
fn linked_picks_reject_conflicting_bridge_slots_and_bad_laws() {
    let mut doc = Design::default();
    load(&mut doc, fixture("oblique-loop")).unwrap();
    let original = saved(&doc);
    let step = doc.step().unwrap();
    let revision = doc.revision;
    let mut moved = original.clone();
    swap_linked_roofs(&mut moved);
    let mut broken = moved.clone();
    let key = binding(&doc);
    // Change just one half of bridge 4 to claim bridge 5 instead.
    let corrupt = key.replacen("[0, 1, 4, 5]", "[0, 1, 5, 5]", 1);
    assert_ne!(corrupt, key);
    broken[7]["feature"]["edge_ref"] = json!(corrupt);
    let mut missing = moved.clone();
    missing[7]["feature"]["network_radii"]["edges"]
        .as_array_mut()
        .unwrap()
        .pop();
    for bad in [broken, missing] {
        for preview in [true, false] {
            let err = doc
                .edit(
                    revision,
                    &json!({"op":"load","nodes":bad}).to_string(),
                    preview,
                )
                .unwrap_err();
            assert!(err.contains("Reselect"), "{err}");
            assert_eq!(doc.revision, revision);
            assert_eq!(saved(&doc), original);
        }
    }
    assert!(doc.step().unwrap() == step);
    load(&mut doc, moved).unwrap();
    let law = &saved(&doc)[7]["feature"]["network_radii"];
    assert_eq!(law["vertices"], json!([0.52, 0.60, 0.56]));
    assert_eq!(law["edges"], json!([0.71, 0.79, 0.75, 0.87, 0.91, 0.83]));
}

fn swap_repeated_roofs(nodes: &mut Value) {
    nodes.as_array_mut().unwrap().swap(1, 5);
    for i in [1, 5] {
        nodes[i + 1]["feature"]["right"] = nodes[i]["id"].clone();
    }
}

#[test]
fn repeated_picks_keep_each_root_and_bridge_after_reordering() {
    let mut doc = Design::default();
    load(&mut doc, fixture("repeat-chain")).unwrap();
    let original = saved(&doc);
    let mut changed = original.clone();
    swap_repeated_roofs(&mut changed);
    let revision = doc.revision;
    doc.edit(
        revision,
        &json!({"op":"load","nodes":changed}).to_string(),
        true,
    )
    .unwrap();
    assert_eq!(doc.revision, revision);
    assert_eq!(saved(&doc), original);
    load(&mut doc, changed).unwrap();
    let moved = saved(&doc);
    let mut explicit = fixture("repeat-chain");
    swap_repeated_roofs(&mut explicit);
    let edges = explicit[9]["feature"]["network_radii"]["edges"]
        .as_array_mut()
        .unwrap();
    edges.swap(0, 1);
    edges.swap(2, 3);
    let mut reference = Design::default();
    load(&mut reference, explicit).unwrap();
    assert_eq!(moved, saved(&reference));
    let step = reference.step().unwrap();
    assert!(doc.step().unwrap() == step);
    let mut fresh = Design::default();
    load(&mut fresh, moved.clone()).unwrap();
    assert!(fresh.step().unwrap() == step);
    assert_eq!(saved(&fresh), moved);
    apply(&mut doc, json!({"op":"undo"})).unwrap();
    assert_eq!(saved(&doc), original);
    apply(&mut doc, json!({"op":"redo"})).unwrap();
    assert_eq!(saved(&doc), moved);
    let mut back = moved;
    swap_repeated_roofs(&mut back);
    load(&mut doc, back).unwrap();
    assert_eq!(saved(&doc), original);
}

#[test]
fn repeated_picks_reject_swapped_roots_even_when_both_bridge_halves_match() {
    let mut doc = Design::default();
    load(&mut doc, fixture("repeat-four")).unwrap();
    let original = saved(&doc);
    let step = doc.step().unwrap();
    let revision = doc.revision;
    let key = binding(&doc);
    let (head, slots) = key.rsplit_once('/').unwrap();
    let (prefix, rings) = head.rsplit_once('/').unwrap();
    let mut rings: Vec<Vec<Id>> = serde_json::from_str(rings).unwrap();
    let mut slots: Vec<Vec<usize>> = serde_json::from_str(slots).unwrap();
    rings.swap(0, 1);
    slots.swap(0, 1);
    let mut changed = original.clone();
    changed[7]["feature"]["edge_ref"] = json!(format!("{prefix}/{rings:?}/{slots:?}"));
    let command = json!({"op":"load","nodes":changed}).to_string();
    for preview in [true, false] {
        let error = doc.edit(revision, &command, preview).unwrap_err();
        assert!(error.contains("Reselect"), "{error}");
        assert_eq!(doc.revision, revision);
        assert_eq!(saved(&doc), original);
    }
    assert!(doc.step().unwrap() == step);
}
