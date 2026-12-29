//! Publication changes only the selected pin. The host must explicitly supply
//! the replacement surface, and the final candidate must pass the same fit test.
use forma_core::{
    jobs::AssetVersion,
    non_penetration::Surface,
    publication::{check_dependencies, prepare, Placement},
    AssetReference, Scene, Transform,
};
use serde_json::{from_value, json};
use sha2::{Digest, Sha256};

// The authored edit offsets a face locally, keeping both instance frames fixed.
fn panel(instance: &str, version: u64, z_mm: f64) -> (AssetReference, Surface) {
    let face = [[0., 0., z_mm], [10., 0., z_mm], [0., 10., z_mm]];
    let hash = Sha256::digest(serde_json::to_vec(&face).unwrap());
    let asset: AssetReference = from_value(json!({
        "id":"panel", "filesystem_version":version,
        "manifest_path":format!("assets/panel/v{version}/manifest.json"),
        "source_digest":format!("sha256:{hash:x}"), "dimensions_xyz_m":[0.01,0.01,0.001]
    }))
    .unwrap();
    let surface = from_value(json!({
        "id":format!("{instance}-surface"),"instance_id":instance,"asset_id":asset.id,
        "asset_version":version,"source_digest":asset.source_digest,
        "units":"mm","frame":"instance_y_up","geometry":{"kind":"shell","thickness_mm":1.0},
        "features":[{"id":format!("{instance}-face"),"triangles":[face]}]
    }))
    .unwrap();
    (asset, surface)
}

fn original() -> Scene {
    let (asset, a) = panel("fixed", 1, 0.);
    let (_, b) = panel("selected", 1, 0.);
    let mut scene = Scene::from_json(&json!({
        "schema_version":"0.3.0","id":"publication","revision":0,
        "coordinates":{"units":"m","up_axis":"Y","handedness":"right"},
        "room_width_depth_height_m":[1.,1.,1.],"regions":[], "assets":[asset],
        "instances":[
            {"id":"fixed","name":"Fixed","asset_id":"panel","asset_version":1,
                "visible":true,"transform":Transform::default()},
            {"id":"selected","name":"Selected","asset_id":"panel","asset_version":1,
                "visible":true,"transform":{"translation_m":[0.,0.,0.005],"rotation_xyz_deg":[0.,0.,0.]}}
        ]
    }).to_string()).unwrap();
    scene.non_penetration = Some(from_value(json!({
        "phase":"installed","phases":["installed"],"surfaces":[a,b],
        "rules":[{"id":"panel-gap","a":{"surface_id":a.id,"revision":a.revision()},
            "b":{"surface_id":b.id,"revision":b.revision()},"required_gap_mm":2.,
            "active_phases":["installed"],"motion_model":"rigid","response":"block","contacts":[]}]
    })).unwrap());
    scene.validate().unwrap();
    scene
}

fn replacement() -> Placement {
    Placement::Replace {
        instance_ids: vec!["selected".into()],
        base: AssetVersion {
            asset_id: "panel".into(),
            version: 1,
        },
    }
}

#[test]
fn candidate_rejects_stale_filesystem_version_digest_and_rule_revision() {
    let before = original();
    let snapshot = before.to_json().unwrap();
    // Identical mesh bytes do not make a new filesystem pin interchangeable.
    let (same, _) = panel("selected", 2, 0.);
    let err = prepare(&before, 0, same, &replacement(), check_dependencies).unwrap_err();
    assert_eq!(err.code, "NON_PENETRATION_STALE", "{err:?}");

    let (edited, updated) = panel("selected", 2, -1.);
    for stale_digest in [true, false] {
        let err = prepare(
            &before,
            0,
            edited.clone(),
            &replacement(),
            |old, candidate| {
                check_dependencies(old, candidate)?;
                let policy = candidate.non_penetration.as_mut().unwrap();
                policy.surfaces[1] = updated.clone();
                if stale_digest {
                    // Even a matching rule revision cannot legitimize an old source digest.
                    policy.surfaces[1]
                        .source_digest
                        .clone_from(&old.assets[0].source_digest);
                    policy.rules[0].b.revision = policy.surfaces[1].revision();
                }
                // Otherwise leave only the rule pinned to the previous surface.
                Ok(())
            },
        )
        .unwrap_err();
        assert_eq!(err.code, "NON_PENETRATION_STALE", "{err:?}");
    }
    assert_eq!(before.to_json().unwrap(), snapshot);
}

#[test]
fn explicit_rebind_checks_candidate_fit_before_publication_returns() {
    let before = original();
    let snapshot = before.to_json().unwrap();
    let publish = |z_mm| {
        let (asset, surface) = panel("selected", 2, z_mm);
        prepare(&before, 0, asset, &replacement(), |old, candidate| {
            check_dependencies(old, candidate)?;
            let policy = candidate.non_penetration.as_mut().unwrap();
            policy.rules[0].b.revision = surface.revision();
            policy.surfaces[1] = surface;
            // No validation in the hook. The final publication gate must enforce it.
            Ok(())
        })
    };
    // Two 1 mm shells at 5 mm initial separation. A 2.5 mm inward offset
    // leaves only 1.5 mm of free space despite disjoint central triangles.
    let err = publish(-2.5).unwrap_err();
    assert_eq!(err.code, "NON_PENETRATION", "{err:?}");
    assert_eq!(err.details.unwrap()["rule_id"], "panel-gap");
    assert_eq!(before.to_json().unwrap(), snapshot);

    let after = publish(-1.).unwrap();
    assert_eq!(after.revision, 1);
    assert_eq!(after.instances[0], before.instances[0]);
    assert_eq!(after.instances[1].asset_version, Some(2));
    assert_eq!(after.instances[1].transform, before.instances[1].transform);
    assert_eq!(Scene::from_json(&after.to_json().unwrap()).unwrap(), after);
    assert_eq!(before.to_json().unwrap(), snapshot);
}

#[test]
fn publication_cannot_drop_rules_or_weaken_clearance() {
    let before = original();
    let (asset, _) = panel("selected", 2, 0.);
    for remove in [true, false] {
        let change = |candidate: &mut Scene| {
            if remove {
                candidate.non_penetration = None;
            } else {
                candidate.non_penetration.as_mut().unwrap().rules[0].required_gap_mm = 0.;
            }
        };
        let err = prepare(&before, 0, asset.clone(), &replacement(), |_, candidate| {
            change(candidate);
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err.code, "NON_PENETRATION_BINDING");
        let editor = forma_core::edit::Editor::new(before.clone()).unwrap();
        let mut unchecked = before.clone();
        unchecked.revision += 1;
        change(&mut unchecked);
        assert!(editor.publication_checkpoint(unchecked).is_err());
    }
}
