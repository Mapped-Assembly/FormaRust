use forma_core::jobs::*;
use serde_json::json;
use std::sync::{Arc, Barrier, Mutex};

fn request(id: &str) -> JobRequest {
    serde_json::from_value(json!({"job_version":"1","job_id":id,"scene_id":"room","expected_scene_revision":4,
        "scope":{"kind":"insert","instance_id":"table"},"request":{"operation":"generate","input":{"kind":"declarative","specification":{"type":"table","width_m":2}}}})).unwrap()
}
fn result() -> AssetResult {
    AssetResult {
        asset: AssetVersion {
            asset_id: "table-asset".into(),
            version: 1,
        },
        manifest_path: "assets/table-asset/v1/manifest.json".into(),
        source_digest: "sha256:test-output".into(),
    }
}
fn failure() -> JobFailure {
    JobFailure {
        details: None,
        code: "AUTHORING_FAILED".into(),
        path: "adapter".into(),
        message: "Fixture executor failed".into(),
        retryable: true,
    }
}
fn running() -> Jobs {
    let mut jobs = Jobs::default();
    jobs.submit(request("job")).unwrap();
    jobs.start("job").unwrap();
    jobs
}

#[test]
fn generation_and_pinned_edits_round_trip_and_validate() {
    let generation = request("job");
    generation.validate().unwrap();
    assert_eq!(
        serde_json::from_str::<JobRequest>(&serde_json::to_string(&generation).unwrap()).unwrap(),
        generation
    );
    let mut edit = generation.clone();
    edit.request = AuthoringRequest::Edit {
        base: AssetVersion {
            asset_id: "table-asset".into(),
            version: 0,
        },
        input: AuthoringInput::Prompt {
            text: "Make the table wider".into(),
        },
    };
    edit.scope = SceneScope::Replace {
        instance_ids: vec!["table".into()],
    };
    edit.validate().unwrap();
    assert_eq!(
        serde_json::from_value::<JobRequest>(serde_json::to_value(&edit).unwrap()).unwrap(),
        edit
    );
    let mut jobs = Jobs::default();
    jobs.submit(edit).unwrap();
    jobs.start("job").unwrap();
    let mut invalid = result();
    invalid.asset.version = 0;
    assert!(jobs.succeed("job", invalid).is_err());
    let mut invalid = result();
    invalid.asset.asset_id = "other".into();
    assert!(jobs.succeed("job", invalid).is_err());
    jobs.succeed("job", result()).unwrap();
}
#[test]
fn unsupported_inputs_fail_before_reserving_an_id() {
    let value = serde_json::to_value(request("job")).unwrap();
    for (field, replacement) in [
        ("job_version", json!("99")),
        ("scope", json!({"kind":"replace","instance_ids":["x","x"]})),
        (
            "request",
            json!({"operation":"generate","input":{"kind":"prompt","text":"  "}}),
        ),
    ] {
        let mut invalid = value.clone();
        invalid[field] = replacement;
        let mut jobs = Jobs::default();
        assert!(jobs
            .submit(serde_json::from_value(invalid).unwrap())
            .is_err());
        assert_eq!(jobs.get("job").unwrap_err().code, "JOB_NOT_FOUND");
        jobs.submit(request("job")).unwrap();
    }
    for request_value in [
        json!({"operation":"execute_shell","command":"anything"}),
        json!({"operation":"edit","input":{"kind":"prompt","text":"edit"}}),
        json!({"operation":"generate","input":{"kind":"prompt","text":"x","extra":true}}),
    ] {
        let mut invalid = value.clone();
        invalid["request"] = request_value;
        assert!(serde_json::from_value::<JobRequest>(invalid).is_err());
    }
}
#[test]
fn same_id_retries_preserve_all_states_and_changed_payloads_are_rejected() {
    let mut jobs = Jobs::default();
    let original = jobs.submit(request("job")).unwrap();
    assert_eq!(jobs.submit(request("job")).unwrap(), original);
    jobs.start("job").unwrap();
    jobs.progress("job", 42).unwrap();
    assert_eq!(
        jobs.submit(request("job")).unwrap().state,
        JobState::Running { progress: 42 }
    );
    let mut changed = request("job");
    changed.expected_scene_revision = 5;
    assert_eq!(jobs.submit(changed).unwrap_err().code, "JOB_ID_REUSED");
    let completed = jobs.succeed("job", result()).unwrap();
    assert_eq!(jobs.submit(request("job")).unwrap(), completed);
    assert_eq!(jobs.succeed("job", result()).unwrap(), completed);
    assert!(jobs.start("job").is_err());
}
#[test]
fn progress_and_terminal_transitions_are_atomic() {
    let mut jobs = Jobs::default();
    jobs.submit(request("job")).unwrap();
    assert!(jobs.succeed("job", result()).is_err());
    assert!(jobs.fail("job", failure()).is_err());
    jobs.start("job").unwrap();
    jobs.progress("job", 50).unwrap();
    let before = jobs.clone();
    assert!(jobs.progress("job", 49).is_err());
    assert!(jobs.progress("job", 100).is_err());
    assert!(jobs.start("job").is_err());
    let mut invalid = result();
    invalid.manifest_path = "../outside.json".into();
    assert!(jobs.succeed("job", invalid).is_err());
    assert_eq!(jobs, before);
    let failed = jobs.fail("job", failure()).unwrap();
    assert_eq!(jobs.fail("job", failure()).unwrap(), failed);
    assert!(jobs.cancel("job").is_err());
    assert!(jobs.succeed("job", result()).is_err());
    assert!(jobs.start("job").is_err());
}
#[test]
fn cancellation_wins_before_completion_and_completion_wins_before_cancellation() {
    for start in [false, true] {
        let mut jobs = Jobs::default();
        jobs.submit(request("job")).unwrap();
        if start {
            jobs.start("job").unwrap();
        }
        let cancelled = jobs.cancel("job").unwrap();
        assert_eq!(jobs.cancel("job").unwrap(), cancelled);
        assert!(jobs.succeed("job", result()).is_err());
        assert!(jobs.fail("job", failure()).is_err());
        assert!(jobs.start("job").is_err());
        assert_eq!(jobs.submit(request("job")).unwrap(), cancelled);
    }
    let mut jobs = running();
    jobs.succeed("job", result()).unwrap();
    assert!(jobs.cancel("job").is_err());
}
#[test]
fn concurrent_cancel_and_complete_have_exactly_one_winner() {
    for _ in 0..32 {
        let jobs = Arc::new(Mutex::new(running()));
        let barrier = Arc::new(Barrier::new(2));
        let a = jobs.clone();
        let b = barrier.clone();
        let completion = std::thread::spawn(move || {
            b.wait();
            a.lock().unwrap().succeed("job", result()).is_ok()
        });
        barrier.wait();
        let cancelled = jobs.lock().unwrap().cancel("job").is_ok();
        assert_ne!(completion.join().unwrap(), cancelled);
    }
}
#[test]
fn authored_output_is_not_a_scene_commit_and_conflict_does_not_lose_output() {
    let mut jobs = running();
    assert!(jobs
        .record_application("job", Application::Applied { scene_revision: 5 })
        .is_err());
    jobs.succeed("job", result()).unwrap();
    let mut conflict = failure();
    conflict.code = "REVISION_CONFLICT".into();
    jobs.record_application("job", Application::Blocked { error: conflict })
        .unwrap();
    assert!(matches!(
        jobs.get("job").unwrap().state,
        JobState::Succeeded {
            application: Application::Blocked { .. },
            ..
        }
    ));
    jobs.record_application("job", Application::Applied { scene_revision: 6 })
        .unwrap();
    let applied = jobs.get("job").unwrap().clone();
    assert_eq!(jobs.succeed("job", result()).unwrap(), applied);
    assert!(jobs
        .record_application("job", Application::Applied { scene_revision: 7 })
        .is_err());
    assert_eq!(jobs.get("job").unwrap(), &applied);
}
#[test]
fn recovery_retains_terminal_jobs_and_interrupts_running_jobs_without_reruns() {
    let mut jobs = Jobs::default();
    for id in [
        "queued",
        "running",
        "done",
        "cancelled",
        "failed",
        "applied",
    ] {
        jobs.submit(request(id)).unwrap();
    }
    for id in ["running", "done", "failed", "applied"] {
        jobs.start(id).unwrap();
    }
    jobs.succeed("done", result()).unwrap();
    jobs.succeed("applied", result()).unwrap();
    jobs.record_application("applied", Application::Applied { scene_revision: 5 })
        .unwrap();
    jobs.fail("failed", failure()).unwrap();
    jobs.cancel("cancelled").unwrap();
    let recovered = Jobs::recover(&jobs.to_json().unwrap()).unwrap();
    for id in ["queued", "done", "cancelled", "failed", "applied"] {
        assert_eq!(recovered.get(id).unwrap(), jobs.get(id).unwrap());
    }
    assert!(
        matches!(&recovered.get("running").unwrap().state,JobState::Failed {error} if error.code=="INTERRUPTED")
    );
    let mut again = Jobs::recover(&recovered.to_json().unwrap()).unwrap();
    assert_eq!(again, recovered);
    assert!(again.start("running").is_err());
    assert!(again.succeed("running", result()).is_err());
    assert_eq!(
        again.submit(request("done")).unwrap(),
        jobs.get("done").unwrap().clone()
    );
}
#[test]
fn corrupt_ledgers_unknown_fields_and_invalid_results_fail_closed() {
    let mut jobs = running();
    jobs.succeed("job", result()).unwrap();
    let good = jobs.to_json().unwrap();
    let value: serde_json::Value = serde_json::from_str(&good).unwrap();
    let mut duplicate = value.clone();
    duplicate["jobs"]
        .as_array_mut()
        .unwrap()
        .push(value["jobs"][0].clone());
    assert!(Jobs::recover(&duplicate.to_string()).is_err());
    for state in [
        json!({"status":"queued","result":{}}),
        json!({"status":"running","progress":100}),
        json!({"status":"succeeded","result":result(),"application":{"status":"applied","scene_revision":4}}),
        json!({"status":"cancelled","result":result()}),
    ] {
        let mut invalid = value.clone();
        invalid["jobs"][0]["state"] = state;
        assert!(Jobs::recover(&invalid.to_string()).is_err());
    }
    assert!(Jobs::recover("{}").is_err());
    assert_eq!(Jobs::recover(&good).unwrap(), jobs);
}
#[test]
fn ledger_limit_preserves_retry_identity_without_eviction() {
    let mut jobs = Jobs::default();
    for n in 0..MAX_JOBS {
        jobs.submit(request(&n.to_string())).unwrap();
    }
    assert_eq!(
        jobs.submit(request("overflow")).unwrap_err().code,
        "JOB_LIMIT"
    );
    jobs.submit(request("0")).unwrap();
    let mut too_big = request("big");
    too_big.request = AuthoringRequest::Generate {
        input: AuthoringInput::Prompt {
            text: "x".repeat(65536),
        },
    };
    assert_eq!(
        Jobs::default().submit(too_big).unwrap_err().code,
        "JOB_INVALID"
    );
}
