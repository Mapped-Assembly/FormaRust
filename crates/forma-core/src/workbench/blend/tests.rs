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
        "river",
        "weave",
        "return-fold",
        "notch",
        "quartic",
        "fork",
        "pinch",
        "fold",
        "fold-contact",
        "mixed",
        "mixed-l",
        "angled-tee",
        "equal-tee",
        "equal-cross",
        "reentrant",
        "loop",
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
            matches!(name, "corner" | "oblique" | "network" | "mixed")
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
        ("notch", 6),
        ("return-fold", 1),
        ("weave", 3),
        ("mixed", 3),
        ("mixed-l", 3),
        ("fork", 3),
        ("pinch", 3),
        ("fold", 1),
        ("ring-chain", 5),
        ("rail-chain", 1),
        ("split", 3),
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
fn section_and_member_overruns_leave_the_prior_solid_untouched() {
    for name in [
        "notch",
        "return-fold",
        "weave",
        "mixed",
        "mixed-l",
        "fold",
        "fold-contact",
        "fork",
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
    load(&mut doc, fixture("mixed")).unwrap();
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

    let mut fork = fixture("fork");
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
        ("mixed", 3, 410000, 12),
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
    let mut data = fixture("mixed");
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
    load(&mut doc, fixture("notch")).unwrap();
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
    let mut data = fixture("notch");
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
