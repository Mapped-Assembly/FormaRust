//! Authored scene boundary for #264. The two asset manifests are synthetic pins.
use forma_core::{
    dependencies::{Dependency, DependencyKind},
    edit::{Command, Editor, Operation},
    jobs::AssetVersion,
    publication::{check_dependencies, prepare, Placement},
    AssetReference, Instance, Scene, Transform, SCHEMA_VERSION,
};
use std::{
    io::Write,
    process::{Command as Process, Stdio},
};

fn pin(version: u64) -> AssetReference {
    AssetReference {
        id: "press".into(),
        filesystem_version: Some(version),
        manifest_path: Some(format!("assets/press/v{version}/manifest.json")),
        source_digest: format!("test-manifest-{version}"),
        dimensions_xyz_m: [0.4, 1.0, if version == 1 { 0.5 } else { 0.6 }],
        color_rgb: None,
        semantics: None,
        project_revision: None,
    }
}

fn pair() -> Scene {
    let mut scene = Scene {
        id: "cell".into(),
        revision: 0,
        schema_version: "0.3.0".into(),
        coordinates: Default::default(),
        room_width_depth_height_m: [8., 6., 3.],
        assets: vec![],
        instances: vec![],
        regions: vec![],
        dependencies: vec![],
        animation: None,
        non_penetration: None,
        source_oi: None,
    };
    for (id, x) in [("west", -1.), ("east", 1.)] {
        let instance = Instance {
            id: id.into(),
            name: id.into(),
            asset_id: "press".into(),
            asset_version: Some(1),
            cloud_version_id: None,
            parent_id: None,
            visible: true,
            transform: Transform {
                translation_m: [x, 0., 0.],
                ..Default::default()
            },
        };
        scene = prepare(
            &scene,
            scene.revision,
            pin(1),
            &Placement::Insert { instance },
            check_dependencies,
        )
        .unwrap();
    }
    scene
}

fn replace(scene: &Scene) -> Result<Scene, forma_core::Error> {
    prepare(
        scene,
        scene.revision,
        pin(2),
        &Placement::Replace {
            instance_ids: vec!["east".into()],
            base: AssetVersion {
                asset_id: "press".into(),
                version: 1,
            },
        },
        check_dependencies,
    )
}

fn edit(scene: &Scene) -> Command {
    Command {
        schema_version: SCHEMA_VERSION.into(),
        command_id: "place-east".into(),
        scene_id: scene.id.clone(),
        expected_scene_revision: scene.revision,
        action: Operation::SetInstanceTransform {
            instance_id: "east".into(),
            transform: Transform {
                translation_m: [1.5, 0., 0.],
                ..Default::default()
            },
        },
    }
}

#[test]
fn publication_is_scoped_and_cannot_override_a_runtime_guard() {
    let mut original = pair();
    let mut editor = Editor::new(original.clone()).unwrap();
    let updated = replace(&original).unwrap();
    let mut expected = original.clone();
    expected.revision += 1;
    expected.assets.push(pin(2));
    expected.instances[1].asset_version = Some(2);
    assert_eq!(updated, expected);
    editor.set_simulation_active(true);
    let probe = r#"{"schema_id":"forma.capability-request/1","operation":"scene.apply"}"#;
    use forma_core::capabilities::Host;
    for host in [Host::Native(None), Host::Wasm, Host::Http(true)] {
        let report = host.report(Some(&editor));
        assert_eq!(report["scene"]["capabilities"]["edits_enabled"], false);
        assert_eq!(report["operations"]["scene.apply"]["available"], false);
        let rejected = host.negotiate(probe, Some(&editor));
        assert_eq!(rejected["error"]["code"], "SIMULATION_ACTIVE");
        assert_eq!(editor.scene(), &original);
    }
    assert!(
        matches!(editor.publication_checkpoint(updated.clone()),Err(e) if e.code=="SIMULATION_ACTIVE")
    );
    assert_eq!(editor.scene(), &original);
    editor.set_simulation_active(false);
    let mut next = editor.publication_checkpoint(updated).unwrap();
    assert_eq!(
        next.apply(edit(&original)).unwrap_err().code,
        "REVISION_CONFLICT"
    );
    assert_eq!(next.scene(), &expected);
    original.dependencies.push(Dependency {
        id: "east-body".into(),
        instance_id: "east".into(),
        entity_id: "east".into(),
        kind: DependencyKind::Runtime,
        reference_id: None,
        runtime_owner: None,
    });
    original.validate().unwrap();
    assert_eq!(replace(&original).unwrap_err().code, "DEPENDENCY_BLOCKED");
}

#[test]
fn reopen_requires_the_requested_scene_and_exact_pin() {
    let mut scene = pair();
    let raw = scene.to_json().unwrap();
    assert_eq!(Scene::reopen(&raw, "other").unwrap_err().code, "SCENE");
    assert_eq!(Scene::reopen(&raw, "cell").unwrap(), scene);
    scene.instances[1].asset_version = Some(9);
    assert_eq!(
        Scene::reopen(&serde_json::to_string(&scene).unwrap(), "cell")
            .unwrap_err()
            .code,
        "REFERENCE"
    );
}

#[test]
#[ignore = "requires generated no-modules WASM bindings and Playwright, see docs/world-ownership.md"]
fn offline_scene_handoff() {
    let scene = pair();
    let command = edit(&scene);
    let mut control = Editor::new(scene.clone()).unwrap();
    let receipt = control.apply(command.clone()).unwrap();
    let mut child = Process::new("python3")
        .arg("../../scripts/portability/world_scene.py")
        .arg(std::env::var("FORMA_WORLD_BINDINGS").unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({"snapshot":scene.to_json().unwrap(),"command":command});
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["receipt"], serde_json::to_value(receipt).unwrap());
    let restored = Scene::reopen(result["snapshot"].as_str().unwrap(), &scene.id).unwrap();
    assert_eq!(&restored, control.scene());
    assert_eq!(restored.instances[0], scene.instances[0]);
    assert_eq!(restored.instances[1].transform.translation_m, [1.5, 0., 0.]);
    assert_eq!(
        replace(&restored).unwrap(),
        replace(control.scene()).unwrap()
    );
    println!("{result}");
}
