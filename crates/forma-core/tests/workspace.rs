use forma_core::{
    edit::{Command, Editor},
    oi, Scene,
};
use serde_json::{json, Value};

fn apply(editor: &mut Editor, action: Value) -> Result<(), forma_core::Error> {
    let revision = editor.scene().revision;
    let command=Command::from_json(&json!({"schema_version":"0.1.0","command_id":format!("edit-{revision}"),"scene_id":"room","expected_scene_revision":revision,"action":action}).to_string())?;
    editor.apply(command).map(|_| ())
}

#[test]
fn timeline_and_document_edits_round_trip_and_reject_invalid_keys() {
    let mut doc: Value =
        serde_json::from_str(include_str!("../../../fixtures/room-table.oi.json")).unwrap();
    let id = doc["instances"][0]["id"].as_str().unwrap().to_owned();
    let mut editor = Editor::new(oi::import(&doc.to_string(), "room").unwrap()).unwrap();
    let key = json!({"id":"first","time":1,"position":[1,2,3],"rotation":[0,90,0],"visible":false});
    let timeline = json!({"duration":4,"loop":false,"tracks":[{"id":format!("{id}:instance"),"instanceId":id,"keys":[key]}]});
    apply(
        &mut editor,
        json!({"operation":"set_animation","animation":timeline}),
    )
    .unwrap();
    let saved = editor.scene().to_json().unwrap();
    assert_eq!(
        Scene::from_json(&saved).unwrap().animation,
        Some(timeline.clone())
    );
    for bad in [
        json!([key, key]),
        json!([]),
        json!([{"id":"late","time":9,"position":[0,0,0],"rotation":[0,0,0]}]),
    ] {
        let mut invalid = timeline.clone();
        invalid["tracks"][0]["keys"] = bad;
        assert!(apply(
            &mut editor,
            json!({"operation":"set_animation","animation":invalid})
        )
        .is_err());
        assert_eq!(editor.scene().to_json().unwrap(), saved);
    }
    doc["room"] = json!([11, 9, 4]);
    doc["animation"] = timeline.clone();
    apply(
        &mut editor,
        json!({"operation":"replace_oi","document":doc}),
    )
    .unwrap();
    assert_eq!(editor.scene().room_width_depth_height_m, [11., 9., 4.]);
    apply(&mut editor, json!({"operation":"undo"})).unwrap();
    assert_ne!(editor.scene().room_width_depth_height_m, [11., 9., 4.]);
    apply(&mut editor, json!({"operation":"undo"})).unwrap();
    assert_ne!(editor.scene().animation, Some(timeline.clone()));
    apply(&mut editor, json!({"operation":"redo"})).unwrap();
    apply(&mut editor, json!({"operation":"redo"})).unwrap();
    assert_eq!(editor.scene().animation, Some(timeline));
    assert_eq!(editor.scene().room_width_depth_height_m, [11., 9., 4.]);
}

#[test]
fn grouped_timeline_survives_history_and_rejects_lossy_replacement() {
    let doc: Value =
        serde_json::from_str(include_str!("../../../fixtures/room-table.oi.json")).unwrap();
    let mut editor = Editor::new(oi::import(&doc.to_string(), "room").unwrap()).unwrap();
    let items =
        json!([{"id":"assembly","name":"Assembly","instance_ids":[doc["instances"][0]["id"]]}]);
    apply(&mut editor, json!({"operation":"set_items","items":items})).unwrap();
    let animation = json!({"duration":7,"loop":false,"tracks":[]});
    apply(
        &mut editor,
        json!({"operation":"set_animation","animation":animation}),
    )
    .unwrap();
    let saved = editor.scene().clone();
    assert!(apply(
        &mut editor,
        json!({"operation":"replace_oi","document":doc})
    )
    .is_err());
    assert_eq!(editor.scene(), &saved);
    for op in ["undo", "undo", "redo", "redo"] {
        apply(&mut editor, json!({"operation":op})).unwrap();
    }
    assert_eq!(editor.scene().items, saved.items);
    assert_eq!(editor.scene().animation, Some(animation));
}
