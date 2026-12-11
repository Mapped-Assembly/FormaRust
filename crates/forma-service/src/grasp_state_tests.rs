use super::*;
fn state(model: *const mjModel, data: *const mjData) -> Vec<f64> {
    unsafe {
        let spec = mjtState::mjSTATE_INTEGRATION as u32;
        let mut values = vec![0.0; mj_stateSize(model, spec) as usize];
        mj_getState(model, data, values.as_mut_ptr(), spec);
        values
    }
}
#[test]
fn complete_copy_includes_controls_velocity_activation_warmstart_and_auxiliary_state() {
    let mut vfs = Vfs::new();
    let xml = br#"<mujoco><size nuserdata="2"/><worldbody>
      <body name="marker" mocap="true" pos="0 0 1"/>
      <body name="body"><joint name="joint" type="slide"/><geom size=".02" mass="1"/></body>
      </worldbody><equality><weld body1="body" body2="marker" active="false"/></equality>
      <actuator><general joint="joint" dyntype="filter" dynprm=".1"/></actuator></mujoco>"#;
    vfs.add("state.xml", xml).unwrap();
    unsafe {
        let mut error = [0i8; 1024];
        let model = mj_loadXML(c"state.xml".as_ptr(), &vfs.0, error.as_mut_ptr(), 1024);
        assert!(!model.is_null(), "{:?}", CStr::from_ptr(error.as_ptr()));
        let live = Scratch(mj_makeData(model));
        let fork = Scratch(mj_makeData(model));
        (*live.0).time = 0.125;
        *(*live.0).qpos = 0.01;
        *(*live.0).qvel = 0.25;
        *(*live.0).ctrl = 0.37;
        *(*live.0).act = 0.41;
        *(*live.0).qacc_warmstart = 0.53;
        *(*live.0).qfrc_applied = 0.67;
        *(*live.0).xfrc_applied.add(6) = 0.73;
        *(*live.0).mocap_pos = 0.83;
        *(*live.0).userdata = 0.97;
        let before = state(model, live.0);
        mj_copyData(fork.0, model, live.0);
        assert_eq!(state(model, fork.0), before);
        mj_step(model, fork.0);
        assert_ne!(state(model, fork.0), before);
        assert_eq!(state(model, live.0), before);
        drop(fork);
        drop(live);
        mj_deleteModel(model);
    }
}
#[test]
fn repeated_real_preview_preserves_entire_live_integration_and_scheduler() {
    preview_isolation(false);
}
#[test]
fn regulated_preview_preserves_entire_live_integration_and_scheduler() {
    preview_isolation(true);
}
fn preview_isolation(regulated: bool) {
    use sha2::{Digest, Sha256};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/grasp-gantry");
    let mut config: Value =
        serde_json::from_slice(&std::fs::read(root.join("configuration.json")).unwrap()).unwrap();
    let mut package: Value =
        serde_json::from_slice(&std::fs::read(root.join("machine-package.json")).unwrap()).unwrap();
    let mut request: forma_core::observation::ObservationRequest =
        serde_json::from_slice(&std::fs::read(root.join("observation.json")).unwrap()).unwrap();
    if regulated {
        let opening = package["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["action_id"] == "open_gripper")
            .unwrap()["targets"]
            .clone();
        let policy = json!({"maximum_force_n":15,"approach_rate_fraction":0.4,
            "unload_rate_fraction":1,"penetration_stop_fraction":0.65,"opening_targets":opening});
        config["contact_control"] = json!({"close_gripper":policy});
        package["actions"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|a| a["action_id"] == "close_gripper")
            .unwrap()["completion"]["contact_control"] = policy;
        let pin = format!("{:x}", Sha256::digest(serde_json::to_vec(&config).unwrap()));
        package["adapter"]["configuration_sha256"] = json!(pin);
        request.identity.configuration_sha256 = pin;
    }
    let mut engine = Engine::new(&root, &config).unwrap();
    let allowed = config["interactive_actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect();
    let mut execution = Execution::interactive(
        &package,
        &config,
        0.002,
        engine.feedback(),
        request.identity.epoch.clone(),
        request.scope.axes.clone(),
        allowed,
    )
    .unwrap();
    execution.wait(0.02, &mut engine).unwrap();
    let revision = execution.snapshot()["runtime_revision"].as_u64().unwrap();
    let goal = serde_json::from_value(
        json!({"epoch":request.identity.epoch,"expected_revision":revision,
        "object_id":"cube","position_scene_m":[0.22,0.015,-0.025],"tool_z_scene":null,
        "open_action_id":"open_gripper","open_parameters":{},"close_action_id":"close_gripper",
        "close_parameters":{"position":0},"dynamic":true}),
    )
    .unwrap();
    let before = state(engine.model, engine.data);
    let scheduler = execution.snapshot();
    let first = grasp_feasibility(&engine, &config, &request, &execution, &goal).unwrap();
    let second = grasp_feasibility(&engine, &config, &request, &execution, &goal).unwrap();
    assert_eq!(first, second);
    assert_eq!(state(engine.model, engine.data), before);
    assert_eq!(execution.snapshot(), scheduler);
    assert_eq!(first["dynamic"]["integration_state_copy"], "mj_copyData");
    let trajectory_goal = serde_json::from_value(json!({
        "epoch": request.identity.epoch, "expected_revision": revision,
        "action_id":"arm_joints","parameters":{"u":220,"v":25,"w":15}
    }))
    .unwrap();
    let predict = || {
        let scratch = Scratch(unsafe { mj_makeData(engine.model) });
        unsafe {
            mj_copyData(scratch.0, engine.model, engine.data);
        }
        let mut physics = PreviewEngine {
            engine: &engine,
            scratch,
        };
        let result = forma_core::trajectory::preview(
            &execution,
            &config,
            &request,
            &trajectory_goal,
            None,
            &mut physics,
            &BTreeMap::new(),
        )
        .unwrap();
        (result, state(engine.model, physics.scratch.0))
    };
    let (trajectory, predicted_state) = predict();
    assert_eq!(predict().0, trajectory);
    assert_eq!(state(engine.model, engine.data), before);
    assert_eq!(execution.snapshot(), scheduler);
    // Execute exactly the resolved package proposal on the untouched live state.
    execution
        .dispatch(forma_core::execution::ActionRequest {
            request_id: "matched-trajectory".into(),
            epoch: request.identity.epoch.clone(),
            expected_revision: revision,
            action_id: "arm_joints".into(),
            parameters: serde_json::from_value(trajectory["resolved_parameters"].clone()).unwrap(),
        })
        .unwrap();
    while execution.is_running() {
        if execution.advance(0.002, &mut engine).is_err() {
            break;
        }
    }
    assert_eq!(state(engine.model, engine.data), predicted_state);
}
