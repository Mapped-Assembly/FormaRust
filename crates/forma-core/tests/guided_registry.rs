//! Registry parity, dependency closure and isolated component journals.
use forma_core::guided::{registry::Registry, Outcome, Run};
use serde_json::{json, Value};

fn scope() -> Value {
    json!({"physical_structure":true,"mechanical_motion":false,"wiring":false,"electrical_control":false,
           "fluid_network":false,"biological_experiment":false})
}

#[test]
fn pinned_registry_and_decision_guards() {
    let reg = Registry::native();
    assert_eq!(
        reg.digest(),
        "bafcd4a98919d37084f88912bf681941df4aafe89ed8d4764a43c2bdb2d2de47"
    );
    let project = json!({"product_id":"sample","brief":"A plate."});
    let request = reg.prepare(&project).unwrap();
    assert_eq!(
        request["request_sha256"],
        "e2bc59107a4d7ae9de31b8172bb0baf700f2fda54b7f8b8a1eade022c38af837"
    );
    let mut d = json!({"scope":scope(),"request_sha256":request["request_sha256"],"reasons":{"mechanical":"plate"}});
    assert_eq!(
        reg.apply(&project, &d).unwrap()["tasks"][0]["status"],
        "blocked"
    );
    let mut changed = project.clone();
    changed["brief"] = json!("Changed");
    assert!(reg.apply(&changed, &d).is_err());
    d["scope"]["wiring"] = json!(1);
    assert!(reg.apply(&project, &d).is_err());
    d["scope"] = scope();
    d["reasons"]["electrical"] = json!("Unrequested");
    assert!(reg.apply(&project, &d).is_err());
    d["scope"]["domains"] = json!(["electrical"]);
    assert!(reg.apply(&project, &d).is_err());
    d["registry_sha256"] = json!(reg.digest());
    assert_eq!(
        reg.apply(&project, &d).unwrap()["tasks"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    d["scope"]["domains"] = json!(["oops"]);
    assert!(reg.apply(&project, &d).is_err());
    d["scope"]["domains"] = json!(["electrical"]);
    d["registry_sha256"] = json!("0".repeat(64));
    assert!(reg.apply(&project, &d).is_err());
}

#[test]
fn registry_dependency_closure_and_missing_owner() {
    let mut entries: Value =
        serde_json::from_str(include_str!("../src/guided/domains.json")).unwrap();
    entries[0]["dependencies"] = json!([{"domain":"electrical","relationship":"drive","required":true},
        {"domain":"thermal","relationship":"heat","required":false}]);
    entries[1]["dependencies"] = json!([{"domain":"space","relationship":"host","required":true},
        {"domain":"mechanical","relationship":"body","required":true}]);
    let reg = Registry::from_json(&entries.to_string()).unwrap();
    let p = json!({"product_id":"id","brief":"assembly"});
    let d = json!({"scope":scope(),"request_sha256":reg.prepare(&p).unwrap()["request_sha256"],
        "reasons":{"mechanical":"frame","electrical":"drive","space":"host"}});
    let plan = reg.apply(&p, &d).unwrap();
    let tasks = plan["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 3);
    assert_eq!(tasks[1]["domain"], "electrical");
    assert_eq!(tasks[2]["domain"], "space");
    assert!(tasks[1]["unresolved_dependencies"][0]
        .as_str()
        .unwrap()
        .contains("space"));
    assert_eq!(tasks[2]["status"], "blocked");
    entries[1] = entries[0].clone();
    assert!(Registry::from_json(&entries.to_string()).is_err());
}

fn answer(run: &mut Run, value: Value) {
    let key = run.begin("test").unwrap();
    run.finish(&key, Outcome::Answer(value)).unwrap();
}

#[test]
fn independent_tasks_preserve_progress_and_do_not_merge_incomplete_parts() {
    let brief="Component second on first: wood. Width: 4 mm. Height: 8 mm. Thickness: 5 mm.\nComponent first: glass. Width: 30 mm. Height: 40 mm. Thickness: 7 mm.";
    let mut run = Run::new("kit", brief, 2).unwrap();
    answer(
        &mut run,
        json!({"scope":scope(),"reasons":{"mechanical":"two parts"}}),
    );
    answer(
        &mut run,
        json!({"context":{"scope":"assembly","geometric_requirements":["parts"],"loads":["unknown"],"manufacturing_constraints":["unknown"]}}),
    );
    let good = json!({"material":"glass","dimensions_mm":{"width":30,"height":40,"thickness":7}});
    assert_eq!(run.turn()["next_action"]["task_id"], "component/first");
    answer(&mut run, good.clone());
    let before = run.turn();
    assert_eq!(before["next_action"]["task_id"], "component/second");
    answer(&mut run, good.clone());
    let mut restored = Run::restore(&run.turn()).unwrap();
    assert_eq!(restored.turn()["remaining_attempts"], 1);
    answer(&mut restored, good);
    let exhausted = Run::restore(&restored.turn()).unwrap().turn();
    assert_eq!(exhausted["status"], "exhausted");
    assert_eq!(exhausted["tasks"], before["tasks"]);
    assert_eq!(exhausted["accepted"], before["accepted"]);
    assert_eq!(
        exhausted["next_action"]["action_id"],
        before["next_action"]["action_id"]
    );
    assert!(exhausted["result"].is_null());
    assert!(Run::new("kit", "Component a on b: steel\nComponent b on a: steel", 2).is_err());
    assert!(Run::new("kit", "Component a on absent: steel", 2).is_err());
}

#[test]
fn explicit_domains_survive_missing_providers_without_a_mechanical_fallback() {
    let mut run = Run::new("room", "Thermal context and room", 2).unwrap();
    let mut s = scope();
    s["physical_structure"] = json!(false);
    s["domains"] = json!(["thermal", "space"]);
    answer(
        &mut run,
        json!({"scope":s,"reasons":{"thermal":"heat","space":"room"}}),
    );
    let t = run.turn();
    assert_eq!(t["next_action"]["task_id"], "context/thermal");
    assert_eq!(t["plan"]["tasks"][1]["domain"], "space");
    assert_eq!(t["blocked"].as_array().unwrap().len(), 2);
    answer(
        &mut run,
        json!({"context":{"scope":"room","thermal_requirements":["temperature"],"boundary_requirements":["unknown"],"evidence_requirements":["unknown"]}}),
    );
    assert!(run.completed());
    assert!(run.turn()["result"]["artifact"].is_null());
}

fn prose_run(brief: &str) -> Run {
    let mut run = Run::plan_only("prose", brief, 2).unwrap();
    answer(
        &mut run,
        json!({"scope":scope(),"reasons":{"mechanical":"assembly"}}),
    );
    answer(
        &mut run,
        json!({"context":{"scope":"assembly","geometric_requirements":["parts"],"loads":["unknown"],"manufacturing_constraints":["unknown"]}}),
    );
    assert_eq!(run.turn()["next_action"]["task_id"], "decompose/mechanical");
    run
}

#[test]
fn proposal_errors_retry_only_decomposition_and_persist_no_partial_graph() {
    let run = prose_run("Design a freestanding rack.");
    let original = run.turn();
    assert_eq!(
        original["plan"]["tasks"][0]["context"]["geometric_requirements"],
        json!(["unknown"])
    );
    assert_eq!(
        original["accepted"][1]["context"]["geometric_requirements"],
        json!(["parts"])
    );
    let proposal = json!({"components":[{"id":"foot","purpose":"support"},{"id":"pole","purpose":"carry"}],
        "mounts":[{"parent_id":"foot","supported_id":"pole"}]});
    for bad in [
        json!({"parent_id":"foot","supported_id":"foot"}),
        json!({"parent_id":"pole","supported_id":"foot"}),
        json!({"parent_id":"foot","supported_id":"missing"}),
        json!({"parent_id":"missing","supported_id":"pole"}),
        proposal["mounts"][0].clone(),
    ] {
        let mut graph = proposal.clone();
        graph["mounts"].as_array_mut().unwrap().push(bad);
        let mut run = Run::restore(&original).unwrap();
        answer(&mut run, graph);
        let mut restored = Run::restore(&run.turn()).unwrap();
        let rejected = restored.turn();
        assert_eq!(rejected["accepted"], original["accepted"]);
        assert_eq!(rejected["tasks"], original["tasks"]);
        assert_eq!(rejected["remaining_attempts"], 1);
        assert!(rejected["decomposition"].is_null());
        answer(&mut restored, proposal.clone());
        let done = restored.turn();
        assert_eq!(done["decomposition"], proposal);
        assert_eq!(done["blocked"].as_array().unwrap().len(), 2);
        assert!(done["result"]["artifact"].is_null());
    }
}

#[test]
fn supports_control_dispatch_even_when_model_lists_the_child_first() {
    let a = "A steel left leg 4 mm wide, 20 mm high and 3 mm thick";
    let b = "A steel right leg 5 mm wide, 20 mm high and 3 mm thick";
    let c = "A glass top 60 mm wide, 40 mm high and 6 mm thick";
    let mut run = prose_run(&format!("{a}. {b}. {c}"));
    let proposal = json!({"components":[{"id":"top","material":"glass","source":c},
        {"id":"left","material":"steel","source":a},{"id":"right","material":"steel","source":b}],
        "mounts":[{"parent_id":"left","supported_id":"top"},{"parent_id":"right","supported_id":"top"}]});
    for invalid in ["source", "material", "id", "omit"] {
        let mut wrong = proposal.clone();
        match invalid {
            "source" => wrong["components"][0]["source"] = json!("Fabricated requirement"),
            "material" => wrong["components"][0]["material"] = json!("gold"),
            "id" => wrong["components"][0]["id"] = json!("right"),
            _ => {
                wrong["components"].as_array_mut().unwrap().pop();
                wrong["mounts"] = json!([]);
            }
        }
        let mut check = Run::restore(&run.turn()).unwrap();
        answer(&mut check, wrong);
        assert_eq!(
            check.turn()["next_action"]["task_id"],
            "decompose/mechanical"
        );
    }
    answer(&mut run, proposal);
    let leg = |w| json!({"material":"steel","dimensions_mm":{"width":w,"height":20,"thickness":3}});
    assert_eq!(run.turn()["next_action"]["task_id"], "component/left");
    answer(&mut run, leg(4));
    let checkpoint = run.turn();
    assert_eq!(checkpoint["next_action"]["task_id"], "component/right");
    answer(&mut run, leg(4));
    let mut run = Run::restore(&run.turn()).unwrap();
    assert_eq!(run.turn()["tasks"], checkpoint["tasks"]);
    assert_eq!(run.turn()["accepted"], checkpoint["accepted"]);
    answer(&mut run, leg(5));
    let turn = run.turn();
    assert_eq!(turn["next_action"]["task_id"], "component/top");
    assert_eq!(
        turn["next_action"]["depends_on"],
        json!(["decompose/mechanical", "component/left", "component/right"])
    );
    answer(
        &mut run,
        json!({"material":"glass","dimensions_mm":{"width":60,"height":40,"thickness":6}}),
    );
    let components = run.cad_components().unwrap();
    assert_eq!(
        components.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["left", "right", "top"]
    );
    assert_eq!(components[2].supports, ["left", "right"]);
    let done = Run::restore(&run.turn()).unwrap().turn();
    assert_eq!(
        done["result"]["artifact"]["mechanical"]["spatial_relationships"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn missing_input_blocks_descendants_but_an_independent_part_can_finish() {
    let base = "Include a pedestal";
    let cap = "A glass cap 90 mm wide, 40 mm high and 6 mm thick";
    let foot = "A steel foot 5 mm wide, 20 mm tall and 3 mm thick";
    let mut run = prose_run(&format!("{base}. {cap}. {foot}"));
    answer(
        &mut run,
        json!({"components":[{"id":"pedestal","material":"unknown","source":base},
        {"id":"cap","material":"glass","source":cap},{"id":"foot","material":"steel","source":foot}],
        "mounts":[{"parent_id":"pedestal","supported_id":"cap"}]}),
    );
    let before = run.turn();
    assert_eq!(before["next_action"]["task_id"], "component/foot");
    assert_eq!(before["tasks"][3]["task_id"], "component/pedestal");
    assert_eq!(before["tasks"][4]["depends_on"][1], "component/pedestal");
    answer(
        &mut run,
        json!({"material":"steel","dimensions_mm":{"width":5,"height":20,"thickness":3}}),
    );
    assert!(run.cad_components().is_err());
    let after = Run::restore(&run.turn()).unwrap().turn();
    assert_eq!(after["status"], "completed");
    assert!(after["result"]["artifact"].is_null());
    assert_eq!(after["result"]["unresolved"].as_array().unwrap().len(), 2);
    assert_eq!(after["accepted"].as_array().unwrap().len(), 4);
}

fn refinement_run(brief: &str) -> Run {
    let mut run = Run::new("partial", brief, 2).unwrap();
    answer(
        &mut run,
        json!({"scope":scope(),"reasons":{"mechanical":"frame"}}),
    );
    answer(
        &mut run,
        json!({"context":{"scope":"frame","geometric_requirements":["invented width"],"loads":["unknown"],"manufacturing_constraints":["unknown"]}}),
    );
    run
}

#[test]
fn partial_brief_locks_material_and_one_axis_across_a_failed_override() {
    let source = "Make a steel tray 86 mm wide";
    let mut run = refinement_run(source);
    answer(
        &mut run,
        json!({"components":[{"id":"tray","material":"steel","source":source}],"mounts":[]}),
    );
    let pending = run.turn();
    assert_eq!(pending["next_action"]["kind"], "refine_specification");
    assert_eq!(
        pending["next_action"]["inputs"]["fixed"],
        json!({"width_mm":86.0,"material":"steel"})
    );
    let values = json!({"height_mm":60,"thickness_mm":4,"rationale":"Provisional tray dimensions"});
    let mut override_attempt = values.clone();
    override_attempt["width_mm"] = json!(300);
    answer(&mut run, override_attempt);
    let mut run = Run::restore(&run.turn()).unwrap();
    assert_eq!(
        run.turn()["next_action"]["action_id"],
        pending["next_action"]["action_id"]
    );
    assert_eq!(run.turn()["remaining_attempts"], 1);
    assert_eq!(run.turn()["assumptions"], json!({}));
    answer(&mut run, values);
    let tray = run.cad_components().unwrap().remove(0);
    assert_eq!(tray.material, "steel");
    assert_eq!(tray.step().unwrap().1.extents_mm, [86., 60., 4.]);
    let result = Run::restore(&run.turn()).unwrap().turn()["result"].clone();
    let record = &result["assumptions"]["tray"];
    assert_eq!(record["fixed"], pending["next_action"]["inputs"]["fixed"]);
    assert_eq!(record["proposed"], json!({"height_mm":60,"thickness_mm":4}));
    assert_eq!(record["checks"]["envelope_volume_mm3"], 20640.0);
    assert_eq!(
        result["artifact"]["parts"][0]["dimensions_mm"]["width"],
        86.0
    );
    assert_eq!(result["artifact"]["parts"][0]["material"], "steel");
    assert_eq!(result["design_status"], "provisional");
}

#[test]
fn refinement_respects_all_supports_and_exhaustion_preserves_previous_parts() {
    let mut run = refinement_run("Design a bench");
    answer(
        &mut run,
        json!({"components":[{"id":"top","purpose":"seat"},{"id":"left","purpose":"leg"},{"id":"right","purpose":"leg"}],
        "mounts":[{"parent_id":"left","supported_id":"top"},{"parent_id":"right","supported_id":"top"}]}),
    );
    for width in [54, 45] {
        answer(
            &mut run,
            json!({"material":"oak","width_mm":width,"height_mm":400,"thickness_mm":24,"rationale":"Initial section"}),
        );
    }
    let ready = run.turn();
    assert_eq!(ready["next_action"]["task_id"], "component/top");
    assert_eq!(
        ready["next_action"]["inputs"]["supports"]["right"]["dimensions_mm"]["width"],
        45
    );
    let mut proposal = json!({"width_mm":500,"height_mm":400,"thickness_mm":32,"material":"oak","mount_width_mm":46,"rationale":"Seat"});
    answer(&mut run, proposal.clone());
    let failed = run.turn();
    assert!(failed["next_action"]["findings"][0]
        .as_str()
        .unwrap()
        .contains("45 mm"));
    let mut recovered = Run::restore(&failed).unwrap();
    proposal["mount_width_mm"] = json!(45);
    answer(&mut recovered, proposal.clone());
    assert_eq!(
        recovered.turn()["result"]["assumptions"]["top"]["checks"]["max_mount_width_mm"],
        45.0
    );
    proposal["material"] = json!("unknown");
    answer(&mut run, proposal);
    let exhausted = Run::restore(&run.turn()).unwrap().turn();
    assert_eq!(exhausted["status"], "exhausted");
    assert_eq!(exhausted["assumptions"], ready["assumptions"]);
    assert_eq!(exhausted["accepted"], ready["accepted"]);
    assert!(exhausted["result"].is_null());
}

#[test]
fn declared_parts_only_request_missing_values_and_conflicting_dimensions_block() {
    let mut run = refinement_run("Component base: brass. Width: 60 mm. Thickness: 5 mm.");
    assert_eq!(
        run.turn()["next_action"]["inputs"]["fixed"],
        json!({"material":"brass","width_mm":60.0,"thickness_mm":5.0})
    );
    answer(
        &mut run,
        json!({"height_mm":50,"rationale":"Concept height"}),
    );
    assert_eq!(
        run.turn()["result"]["assumptions"]["base"]["proposed"],
        json!({"height_mm":50})
    );
    let run = refinement_run("Component shelf: wood. Width: 70 mm. Width: 80 mm.");
    assert!(run.completed());
    assert!(run.turn()["blocked"][0]
        .as_str()
        .unwrap()
        .contains("Conflicting"));
    assert!(run.turn()["result"]["artifact"].is_null());
}
