//! Compatibility and rejection tests at the serialized contract boundary.
use forma_core::{oi, Coordinates, Region, Scene, SelectionTarget, Transform};
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../../../fixtures/room-table.oi.json");

fn scene() -> Scene {
    oi::import(FIXTURE, "room-table").unwrap()
}
fn region(id: &str, parent: Option<&str>) -> Region {
    Region {
        id: id.into(),
        name: "Assembly zone".into(),
        parent_id: parent.map(str::to_string),
        transform: Transform::default(),
        size_xz_m: [0.6, 0.4],
    }
}
fn assert_error(scene: &Scene, code: &str) {
    assert_eq!(scene.validate().unwrap_err().code, code);
}

#[test]
fn actual_oi_fixture_round_trip_preserves_geometry_and_source() {
    let scene = scene();
    let source: Value = serde_json::from_str(FIXTURE).unwrap();
    assert_eq!(scene.source_oi.as_ref().unwrap(), &source);
    assert!(!source["bundledAssets"][0]["parts"][0]["vertices"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(scene.room_width_depth_height_m, [6.0, 5.0, 3.0]);
    assert_eq!(scene.instances[0].transform.translation_m, [2.0, 0.0, 1.0]);
    assert_eq!(
        scene.instances[0].transform.rotation_xyz_deg,
        [0.0, 30.0, 0.0]
    );
    assert_eq!(Scene::from_json(&scene.to_json().unwrap()).unwrap(), scene);
}

#[test]
fn source_versions_and_extensions_survive_without_invented_versions() {
    let mut original: Value = serde_json::from_str(FIXTURE).unwrap();
    assert!(scene().assets[0].project_revision.is_none());
    original["assets"][0]["projectRevision"] = json!("v3");
    original["instances"][0]["cloudVersionId"] = json!("550e8400-e29b-41d4-a716-446655440000");
    original["vendor_extension"] = json!({"evidence": ["keep this"], "future": {"flag": true}});
    let imported = oi::import(&original.to_string(), "versions").unwrap();
    assert_eq!(imported.assets[0].project_revision.as_deref(), Some("v3"));
    assert_eq!(
        imported.instances[0].cloud_version_id.as_deref(),
        Some("550e8400-e29b-41d4-a716-446655440000")
    );
    assert_eq!(imported.source_oi, Some(original));
    assert_eq!(
        Scene::from_json(&imported.to_json().unwrap()).unwrap(),
        imported
    );
}

#[test]
fn coordinate_change_matches_independent_threejs_goldens() {
    let goldens: Vec<Value> =
        serde_json::from_str(include_str!("../../../fixtures/coordinate-golden.json")).unwrap();
    for golden in goldens {
        let source: [f64; 3] = serde_json::from_value(golden["forma_mm"].clone()).unwrap();
        let expected: [f64; 3] = serde_json::from_value(golden["oi_m"].clone()).unwrap();
        let actual = forma_core::forma_point_to_oi(source).unwrap();
        for i in 0..3 {
            assert!((actual[i] - expected[i]).abs() < 1e-12);
        }
        let inverse = forma_core::oi_point_to_forma(actual).unwrap();
        for i in 0..3 {
            assert!((inverse[i] - source[i]).abs() < 1e-9);
        }
    }
    assert!(forma_core::forma_point_to_oi([f64::NAN, 0.0, 0.0]).is_err());
    assert!(forma_core::oi_point_to_forma([f64::MAX, 0.0, 0.0]).is_err());
}

#[test]
fn duplicate_assets_and_cross_kind_entity_ids_are_rejected() {
    let mut s = scene();
    s.assets.push(s.assets[0].clone());
    assert_error(&s, "DUPLICATE_ID");
    let mut s = scene();
    s.instances.push(s.instances[0].clone());
    assert_error(&s, "DUPLICATE_ID");
    let mut s = scene();
    s.regions.push(region("table-01", None));
    assert_error(&s, "DUPLICATE_ID");
}

#[test]
fn dangling_assets_and_parents_are_rejected() {
    let mut s = scene();
    s.instances[0].asset_id = "missing".into();
    assert_error(&s, "REFERENCE");
    let mut s = scene();
    s.regions.push(region("zone", Some("missing")));
    assert_error(&s, "REFERENCE");
    let mut s = scene();
    s.instances[0].parent_id = Some("missing".into());
    assert_error(&s, "REFERENCE");
}

#[test]
fn cycles_across_instances_and_regions_are_rejected() {
    let mut s = scene();
    s.instances[0].parent_id = Some("table-01".into());
    assert_error(&s, "CYCLE");
    let mut s = scene();
    s.regions.push(region("zone", Some("table-01")));
    s.instances[0].parent_id = Some("zone".into());
    assert_error(&s, "CYCLE");
    s.instances[0].parent_id = None;
    s.validate().unwrap();
}

#[test]
fn dimensions_reject_negative_zero_and_non_finite_as_appropriate() {
    for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let mut s = scene();
        s.room_width_depth_height_m[0] = value;
        assert!(s.validate().is_err());
        let mut s = scene();
        let mut r = region("zone", None);
        r.size_xz_m[1] = value;
        s.regions.push(r);
        assert!(s.validate().is_err());
    }
    let mut s = scene();
    s.assets[0].dimensions_xyz_m[1] = 0.0;
    s.validate().unwrap();
    s.assets[0].dimensions_xyz_m[1] = -1.0;
    assert_error(&s, "DIMENSIONS");
}

#[test]
fn all_pose_components_are_checked_before_serialization() {
    for index in 0..3 {
        let mut s = scene();
        s.instances[0].transform.translation_m[index] = f64::NAN;
        assert_error(&s, "NON_FINITE");
        assert!(s.to_json().is_err());
        let mut s = scene();
        s.instances[0].transform.rotation_xyz_deg[index] = f64::INFINITY;
        assert_error(&s, "NON_FINITE");
        let mut s = scene();
        let mut r = region("zone", None);
        r.transform.rotation_xyz_deg[index] = f64::NEG_INFINITY;
        s.regions.push(r);
        assert!(s.to_json().is_err());
    }
}

#[test]
fn native_versions_coordinates_and_unknown_fields_fail_closed() {
    let mut s = scene();
    s.schema_version = "99".into();
    assert_error(&s, "SCHEMA");
    let mut s = scene();
    s.coordinates = Coordinates {
        units: "mm".into(),
        ..Coordinates::default()
    };
    assert_error(&s, "FRAME");
    let mut raw = serde_json::to_value(scene()).unwrap();
    raw["new_behavior"] = json!(true);
    assert!(Scene::from_json(&raw.to_string()).is_err());
    assert!(Scene::from_json("{").is_err());
}

#[test]
fn unsupported_oi_formats_axes_and_malformed_animation_are_explicit_errors() {
    for (key, value, code) in [
        ("version", json!(2), "SCHEMA"),
        ("upAxis", json!("Z"), "FRAME"),
        ("units", json!("mm"), "FRAME"),
        (
            "animation",
            json!({"duration":3,"loop":true,"tracks":[{}]}),
            "ANIMATION",
        ),
    ] {
        let mut raw: Value = serde_json::from_str(FIXTURE).unwrap();
        raw[key] = value;
        assert_eq!(oi::import(&raw.to_string(), "room").unwrap_err().code, code);
    }
    assert!(oi::import(
        r#"{"schema_id":"mapped-assembly.space-ir","schema_version":"0.1.0"}"#,
        "space"
    )
    .is_err());
}

#[test]
fn selection_is_resolved_without_changing_revision_or_serialized_state() {
    let mut s = scene();
    s.regions.push(region("zone", Some("table-01")));
    let before = s.to_json().unwrap();
    s.validate_selection(&SelectionTarget::Instance("table-01".into()))
        .unwrap();
    s.validate_selection(&SelectionTarget::Region("zone".into()))
        .unwrap();
    assert!(s
        .validate_selection(&SelectionTarget::Region("table-01".into()))
        .is_err());
    assert_eq!(s.to_json().unwrap(), before);
    assert_eq!(s.revision, 0);
}

#[test]
fn malformed_source_metadata_and_empty_identities_fail() {
    let mut raw: Value = serde_json::from_str(FIXTURE).unwrap();
    raw["assets"][0]["source"]["kind"] = json!("mystery");
    assert_eq!(
        oi::import(&raw.to_string(), "room").unwrap_err().code,
        "SOURCE"
    );
    assert!(oi::import(FIXTURE, " ").is_err());
    let mut s = scene();
    s.assets[0].source_digest.clear();
    assert_error(&s, "IDENTITY");
}

#[test]
fn logical_items_are_explicit_disjoint_and_round_trip_without_reparenting() {
    let mut value = serde_json::to_value(scene()).unwrap();
    value["schema_version"] = json!("0.4.0");
    value["items"] = json!([{ "id":"table-item", "name":"table_1", "instance_ids":["table-01"] }]);
    let grouped = Scene::from_json(&value.to_string()).unwrap();
    assert_eq!(grouped.instances, scene().instances);
    assert_eq!(
        Scene::from_json(&grouped.to_json().unwrap()).unwrap(),
        grouped
    );
    for members in [
        json!([]),
        json!(["missing"]),
        json!(["table-01", "table-01"]),
    ] {
        let mut invalid = value.clone();
        invalid["items"][0]["instance_ids"] = members;
        assert!(Scene::from_json(&invalid.to_string()).is_err());
    }
    let mut overlapping = value.clone();
    overlapping["items"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"other","name":"table_1","instance_ids":["table-01"]}));
    assert!(Scene::from_json(&overlapping.to_string()).is_err());
    value["schema_version"] = json!("0.3.0");
    assert!(Scene::from_json(&value.to_string()).is_err());
}

#[test]
fn large_inventory_membership_resolves_only_instance_ids() {
    let mut s = scene();
    s.schema_version = "0.4.0".into();
    let template = s.instances[0].clone();
    s.instances = (0..4096)
        .map(|index| {
            let mut instance = template.clone();
            instance.id = format!("component-{index}");
            instance
        })
        .collect();
    s.items = (0..512)
        .map(|index| forma_core::SceneItem {
            id: format!("assembly-{index}"),
            name: "Repeated assembly".into(),
            instance_ids: (index * 8..index * 8 + 8)
                .map(|member| format!("component-{member}"))
                .collect(),
        })
        .collect();
    assert_eq!(s.assets.len(), 1);
    s.validate().unwrap();
    s.regions.push(region("planning-only", None));
    s.items[511].instance_ids[7] = "planning-only".into();
    assert_error(&s, "REFERENCE");
    s.items[511].instance_ids[7] = "component-0".into();
    assert_error(&s, "DUPLICATE_ID");
}
