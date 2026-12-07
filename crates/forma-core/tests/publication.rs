//! Pin migration and precommit policy tests independent of HTTP and artifact IO.
use forma_core::{
    jobs::AssetVersion,
    oi,
    publication::{check_dependencies, prepare, Placement},
    AssetReference, Error, Instance, Scene, Transform,
};
fn scene() -> Scene {
    oi::import(include_str!("../../../fixtures/room-table.oi.json"), "room").unwrap()
}
fn asset(version: u64) -> AssetReference {
    AssetReference {
        color_rgb: None,
        semantics: None,
        id: "generated".into(),
        filesystem_version: Some(version),
        manifest_path: Some(format!("assets/generated/v{version}/manifest.json")),
        source_digest: format!("digest-{version}"),
        project_revision: None,
        dimensions_xyz_m: [1.0, 0.75, 0.6],
    }
}
fn insertion(id: &str) -> Placement {
    Placement::Insert {
        instance: Instance {
            id: id.into(),
            name: id.into(),
            asset_id: "generated".into(),
            asset_version: Some(0),
            cloud_version_id: None,
            parent_id: None,
            transform: Transform::default(),
            visible: true,
        },
    }
}
fn replacement(ids: &[&str]) -> Placement {
    Placement::Replace {
        instance_ids: ids.iter().map(|s| s.to_string()).collect(),
        base: AssetVersion {
            asset_id: "generated".into(),
            version: 0,
        },
    }
}
#[test]
fn legacy_unknown_versions_remain_unknown_and_upgrade_is_explicit() {
    let original = scene();
    let legacy = original.to_json().unwrap();
    assert!(!legacy.contains("filesystem_version"));
    assert!(!legacy.contains("asset_version"));
    let updated = prepare(&original, 0, asset(0), &insertion("a"), check_dependencies).unwrap();
    assert_eq!(updated.schema_version, "0.2.0");
    assert_eq!(updated.assets[0], original.assets[0]);
    assert_eq!(
        Scene::from_json(&updated.to_json().unwrap()).unwrap(),
        updated
    );
    let mut invalid = updated.clone();
    invalid.schema_version = "0.1.0".into();
    assert_eq!(invalid.validate().unwrap_err().code, "SCHEMA");
    invalid = updated.clone();
    invalid.instances.last_mut().unwrap().asset_version = Some(100);
    assert_eq!(invalid.validate().unwrap_err().code, "REFERENCE");
    assert_eq!(original.to_json().unwrap(), legacy);
}
#[test]
fn explicit_group_replacement_is_atomic_and_keeps_all_versions() {
    let one = prepare(&scene(), 0, asset(0), &insertion("a"), check_dependencies).unwrap();
    let two = prepare(&one, 1, asset(0), &insertion("b"), check_dependencies).unwrap();
    let updated = prepare(
        &two,
        2,
        asset(1),
        &replacement(&["a", "b"]),
        check_dependencies,
    )
    .unwrap();
    for item in updated
        .instances
        .iter()
        .filter(|i| i.asset_id == "generated")
    {
        assert_eq!(item.asset_version, Some(1));
    }
    assert_eq!(
        updated
            .assets
            .iter()
            .filter(|a| a.id == "generated")
            .count(),
        2
    );
    for ids in [vec!["a", "absent"], vec!["a", "a"], vec![]] {
        assert!(prepare(&two, 2, asset(1), &replacement(&ids), check_dependencies).is_err());
    }
    assert!(two
        .instances
        .iter()
        .filter(|i| i.asset_id == "generated")
        .all(|i| i.asset_version == Some(0)));
}
#[test]
fn dependency_hook_can_reject_without_mutating_scene_and_versions_are_immutable() {
    let before = prepare(&scene(), 0, asset(0), &insertion("a"), check_dependencies).unwrap();
    let snapshot = before.to_json().unwrap();
    let error = prepare(&before, 1, asset(1), &replacement(&["a"]), |old, new| {
        assert_eq!(old.revision, 1);
        assert_eq!(new.revision, 2);
        Err(Error::new(
            "RUNTIME_BOUND",
            "a",
            "Detach runtime body first",
        ))
    })
    .unwrap_err();
    assert_eq!(error.code, "RUNTIME_BOUND");
    assert_eq!(before.to_json().unwrap(), snapshot);
    let mut changed = asset(0);
    changed.source_digest = "altered".into();
    assert_eq!(
        prepare(&before, 1, changed, &insertion("b"), check_dependencies)
            .unwrap_err()
            .code,
        "ASSET_IMMUTABLE"
    );
}

#[test]
fn publication_preserves_logical_items_and_schema() {
    let mut original = scene();
    original.schema_version = "0.4.0".into();
    original.items = vec![forma_core::SceneItem {
        id: "table-item".into(),
        name: "table_1".into(),
        instance_ids: vec!["table-01".into()],
    }];
    let updated = prepare(&original, 0, asset(0), &insertion("a"), check_dependencies).unwrap();
    assert_eq!(updated.schema_version, "0.4.0");
    assert_eq!(updated.items, original.items);
    updated.validate().unwrap();
}
