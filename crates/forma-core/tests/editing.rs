//! Exercise the authoritative command boundary, not just individual field setters.
use forma_core::{
    edit::{Command, Editor, Operation},
    oi, Region, Scene, Transform, SCHEMA_VERSION,
};
use serde_json::json;
fn editor() -> Editor {
    Editor::new(
        oi::import(
            include_str!("../../../fixtures/room-table.oi.json"),
            "room-table",
        )
        .unwrap(),
    )
    .unwrap()
}
fn command(id: &str, revision: u64, action: Operation) -> Command {
    Command {
        schema_version: SCHEMA_VERSION.into(),
        command_id: id.into(),
        scene_id: "room-table".into(),
        expected_scene_revision: revision,
        action,
    }
}
fn pose(x: f64) -> Transform {
    Transform {
        translation_m: [x, 0.0, 1.0],
        rotation_xyz_deg: [0.0; 3],
    }
}
fn move_to(x: f64) -> Operation {
    Operation::SetInstanceTransform {
        instance_id: "table-01".into(),
        transform: pose(x),
    }
}
fn zone() -> Region {
    Region {
        id: "zone".into(),
        name: "Assembly".into(),
        parent_id: Some("table-01".into()),
        transform: Transform {
            translation_m: [1.0, 0.9, 0.0],
            rotation_xyz_deg: [0.0; 3],
        },
        size_xz_m: [0.6, 0.4],
    }
}
fn close(a: [f64; 3], b: [f64; 3]) {
    for i in 0..3 {
        assert!((a[i] - b[i]).abs() < 1e-10, "{a:?} != {b:?}");
    }
}
#[test]
fn serialized_demo_is_deterministic_and_undo_redo_uses_new_revisions() {
    let actions: Vec<Command> =
        serde_json::from_str(include_str!("../../../fixtures/edit-commands.json")).unwrap();
    let mut first = editor();
    let source = first.scene().source_oi.clone();
    let assets = first.scene().assets.clone();
    for (i, cmd) in actions.iter().enumerate() {
        let receipt = first.apply(cmd.clone()).unwrap();
        assert_eq!(receipt.scene_revision, i as u64 + 1);
    }
    assert_eq!(first.scene().revision, 5);
    assert_eq!(first.scene().regions[0].size_xz_m, [1.0, 0.5]);
    assert_eq!(first.scene().assets, assets);
    assert_eq!(first.scene().source_oi, source);
    let mut second = editor();
    for cmd in actions {
        second.apply(cmd).unwrap();
    }
    assert_eq!(
        first.scene().to_json().unwrap(),
        second.scene().to_json().unwrap()
    );
}
#[test]
fn a_region_follows_parent_translation_and_rotation_without_changing_local_bounds() {
    let mut e = editor();
    e.apply(command("move", 0, move_to(2.0))).unwrap();
    e.apply(command(
        "zone",
        1,
        Operation::CreateRegion { region: zone() },
    ))
    .unwrap();
    close(
        e.scene().world_point("zone", [0.0; 3]).unwrap(),
        [3.0, 0.9, 1.0],
    );
    let local = e.scene().regions[0].clone();
    e.apply(command(
        "rotate",
        2,
        Operation::SetInstanceTransform {
            instance_id: "table-01".into(),
            transform: Transform {
                translation_m: [5.0, 0.0, 2.0],
                rotation_xyz_deg: [0.0, 90.0, 0.0],
            },
        },
    ))
    .unwrap();
    close(
        e.scene().world_point("zone", [0.0; 3]).unwrap(),
        [5.0, 0.9, 1.0],
    );
    close(
        e.scene().region_world_corners("zone").unwrap()[0],
        [4.8, 0.9, 1.3],
    );
    assert_eq!(e.scene().regions[0], local);
    e.apply(command("undo", 3, Operation::Undo {})).unwrap();
    close(
        e.scene().world_point("zone", [0.0; 3]).unwrap(),
        [3.0, 0.9, 1.0],
    );
}
#[test]
fn nested_frames_match_independently_computed_threejs_golden() {
    let mut e = editor();
    let data: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/parent-frame-golden.json")).unwrap();
    let parent: Transform = serde_json::from_value(data["parent"].clone()).unwrap();
    let child: Transform = serde_json::from_value(data["child"].clone()).unwrap();
    let point: [f64; 3] = serde_json::from_value(data["point"].clone()).unwrap();
    let expected: [f64; 3] = serde_json::from_value(data["world"].clone()).unwrap();
    e.apply(command(
        "parent",
        0,
        Operation::SetInstanceTransform {
            instance_id: "table-01".into(),
            transform: parent,
        },
    ))
    .unwrap();
    let mut r = zone();
    r.transform = child;
    e.apply(command("child", 1, Operation::CreateRegion { region: r }))
        .unwrap();
    close(e.scene().world_point("zone", point).unwrap(), expected);
}
#[test]
fn stale_client_cannot_overwrite_and_can_retry_with_a_new_precondition() {
    let mut e = editor();
    e.apply(command("client-a", 0, move_to(3.0))).unwrap();
    let before = e.scene().clone();
    assert_eq!(
        e.apply(command("client-b", 0, move_to(4.0)))
            .unwrap_err()
            .code,
        "REVISION_CONFLICT"
    );
    assert_eq!(e.scene(), &before);
    e.apply(command("client-b", 1, move_to(4.0))).unwrap();
    assert_eq!(e.scene().revision, 2);
}
#[test]
fn retries_return_original_receipts_even_after_later_edits_and_undo() {
    let mut e = editor();
    let cmd = command("once", 0, move_to(3.0));
    let receipt = e.apply(cmd.clone()).unwrap();
    e.apply(command("later", 1, move_to(4.0))).unwrap();
    e.apply(command("undo-later", 2, Operation::Undo {}))
        .unwrap();
    let before = e.scene().clone();
    assert_eq!(e.apply(cmd.clone()).unwrap(), receipt);
    assert_eq!(e.scene(), &before);
    assert_eq!(
        e.apply(command("once", 3, move_to(8.0))).unwrap_err().code,
        "COMMAND_ID_REUSED"
    );
    let undo = command("undo-once", 3, Operation::Undo {});
    let undone = e.apply(undo.clone()).unwrap();
    assert_eq!(e.apply(undo).unwrap(), undone);
    assert_eq!(e.scene().revision, 4);
    assert_eq!(e.apply(cmd).unwrap(), receipt);
    assert_eq!(e.scene().revision, 4);
}
#[test]
fn redo_branch_survives_failed_edits_but_is_cleared_by_successful_edits() {
    let mut e = editor();
    e.apply(command("a", 0, move_to(3.0))).unwrap();
    e.apply(command("b", 1, move_to(4.0))).unwrap();
    e.apply(command("undo", 2, Operation::Undo {})).unwrap();
    assert!(e.apply(command("invalid", 3, move_to(f64::NAN))).is_err());
    e.apply(command("redo", 3, Operation::Redo {})).unwrap();
    assert_eq!(e.scene().instances[0].transform, pose(4.0));
    e.apply(command("undo2", 4, Operation::Undo {})).unwrap();
    e.apply(command("branch", 5, move_to(7.0))).unwrap();
    assert_eq!(
        e.apply(command("redo2", 6, Operation::Redo {}))
            .unwrap_err()
            .code,
        "NOTHING_TO_REDO"
    );
    assert_eq!(e.scene().revision, 6);
}
#[test]
fn invalid_candidates_are_atomic_and_do_not_pollute_history() {
    let cases = [
        Operation::SetInstanceTransform {
            instance_id: "missing".into(),
            transform: pose(3.0),
        },
        Operation::SetRegionBounds {
            region_id: "missing".into(),
            transform: pose(3.0),
            size_xz_m: [1.0, 1.0],
        },
        Operation::CreateRegion {
            region: Region {
                parent_id: Some("missing".into()),
                ..zone()
            },
        },
        Operation::CreateRegion {
            region: Region {
                parent_id: Some("zone".into()),
                ..zone()
            },
        },
        Operation::CreateRegion {
            region: Region {
                id: "table-01".into(),
                ..zone()
            },
        },
        Operation::CreateRegion {
            region: Region {
                size_xz_m: [-1.0, 1.0],
                ..zone()
            },
        },
        move_to(f64::INFINITY),
    ];
    for op in cases {
        let mut e = editor();
        let before = e.scene().clone();
        assert!(e.apply(command("bad", 0, op)).is_err());
        assert_eq!(e.scene(), &before);
        assert_eq!(
            e.apply(command("undo", 0, Operation::Undo {}))
                .unwrap_err()
                .code,
            "NOTHING_TO_UNDO"
        );
    }
    let mut e = editor();
    e.apply(command(
        "zone",
        0,
        Operation::CreateRegion { region: zone() },
    ))
    .unwrap();
    let before = e.scene().clone();
    assert!(e
        .apply(command(
            "resize",
            1,
            Operation::SetRegionBounds {
                region_id: "zone".into(),
                transform: pose(100.0),
                size_xz_m: [0.0, 1.0]
            }
        ))
        .is_err());
    assert_eq!(e.scene(), &before);
}
#[test]
fn unsupported_commands_and_fields_fail_closed() {
    for action in [
        json!({"operation":"edit_cad"}),
        json!({"operation":"undo","surprise":true}),
        json!({"operation":"create_region","region":{"frame":"surface"}}),
    ] {
        let raw = json!({"schema_version":SCHEMA_VERSION,"command_id":"x","scene_id":"room-table","expected_scene_revision":0,"action":action});
        assert_eq!(
            Command::from_json(&raw.to_string()).unwrap_err().code,
            "COMMAND_DECODE"
        );
    }
    let mut e = editor();
    let mut cmd = command("x", 0, move_to(1.0));
    cmd.schema_version = "99".into();
    assert_eq!(e.apply(cmd).unwrap_err().code, "SCHEMA");
    let mut cmd = command("x", 0, move_to(1.0));
    cmd.scene_id = "other".into();
    assert_eq!(e.apply(cmd).unwrap_err().code, "SCENE");
    assert_eq!(e.scene().revision, 0);
}
#[test]
fn simulation_gate_blocks_new_mutations_and_capabilities_are_explicit() {
    let mut e = editor();
    let cmd = command("once", 0, move_to(3.0));
    let receipt = e.apply(cmd.clone()).unwrap();
    e.set_simulation_active(true);
    assert!(!e.capabilities().edits_enabled);
    assert!(!e.capabilities().physical_geometry_edits);
    assert!(!e.capabilities().surface_relative_regions);
    assert_eq!(
        e.apply(command("undo", 1, Operation::Undo {}))
            .unwrap_err()
            .code,
        "SIMULATION_ACTIVE"
    );
    assert_eq!(e.apply(cmd).unwrap(), receipt); // No mutation, original receipt only.
    e.set_simulation_active(false);
    e.apply(command("undo", 1, Operation::Undo {})).unwrap();
}
#[test]
fn revision_and_world_arithmetic_overflow_do_not_commit() {
    let mut scene = editor().scene().clone();
    scene.revision = u64::MAX;
    let mut e = Editor::new(scene).unwrap();
    assert_eq!(
        e.apply(command("x", u64::MAX, move_to(3.0)))
            .unwrap_err()
            .code,
        "REVISION_OVERFLOW"
    );
    let mut e = editor();
    e.apply(command("large", 0, move_to(f64::MAX))).unwrap();
    let mut r = zone();
    r.transform = pose(f64::MAX);
    let before = e.scene().clone();
    assert_eq!(
        e.apply(command(
            "overflow",
            1,
            Operation::CreateRegion { region: r }
        ))
        .unwrap_err()
        .code,
        "NON_FINITE"
    );
    assert_eq!(e.scene(), &before);
}
#[test]
fn native_snapshot_reopen_starts_a_new_history_session() {
    let mut e = editor();
    e.apply(command("move", 0, move_to(3.0))).unwrap();
    let reloaded = Scene::from_json(&e.scene().to_json().unwrap()).unwrap();
    let mut other = Editor::new(reloaded).unwrap();
    assert_eq!(
        other
            .apply(command("undo", 1, Operation::Undo {}))
            .unwrap_err()
            .code,
        "NOTHING_TO_UNDO"
    );
}

#[test]
fn item_inventory_edits_are_revision_checked_atomic_and_undoable() {
    let mut e = editor();
    let instances = e.scene().instances.clone();
    let action = Operation::SetItems {
        items: vec![forma_core::SceneItem {
            id: "table-item".into(),
            name: "table_1".into(),
            instance_ids: vec!["table-01".into()],
        }],
    };
    let request = command("items", 0, action.clone());
    let receipt = e.apply(request.clone()).unwrap();
    assert_eq!(e.apply(request).unwrap(), receipt);
    assert_eq!(e.scene().instances, instances);
    let grouped = e.scene().clone();
    assert!(e.apply(command("stale", 0, action)).is_err());
    assert!(e
        .apply(command(
            "invalid",
            1,
            Operation::SetItems {
                items: vec![forma_core::SceneItem {
                    id: "bad".into(),
                    name: "bad".into(),
                    instance_ids: vec!["unknown".into()]
                }]
            }
        ))
        .is_err());
    assert_eq!(e.scene(), &grouped);
    e.apply(command("undo", 1, Operation::Undo {})).unwrap();
    assert!(e.scene().items.is_empty());
    e.apply(command("redo", 2, Operation::Redo {})).unwrap();
    assert_eq!(e.scene().items, grouped.items);
    assert_eq!(e.scene().instances, instances);
}
