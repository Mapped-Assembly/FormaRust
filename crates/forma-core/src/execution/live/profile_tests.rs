//! Exercise archive decoding before any engine or replay is constructed.
//! Literal names are an independent wire contract, including the lab.
use super::*;

fn archive(tag: &str, inputs: Value, fields: Value) -> Vec<u8> {
    let mut config = json!({
        "instance_controls":{"run_id":"root"},
        "model":"model.xml",
        "artifacts":[{"path":"model.xml","sha256":format!("{:x}",Sha256::digest(b"<mujoco/>"))}]
    });
    config
        .as_object_mut()
        .unwrap()
        .extend(inputs.as_object().unwrap().clone());
    if config["instance_controls"].is_null() {
        config.as_object_mut().unwrap().remove("instance_controls");
    }
    let mut files = Files::from([
        ("model.xml".into(), b"<mujoco/>".to_vec()),
        ("machine-package.json".into(), b"{}".to_vec()),
        ("observation.json".into(), b"{}".to_vec()),
        (
            "configuration.json".into(),
            serde_json::to_vec(&config).unwrap(),
        ),
    ]);
    let mut run = json!({
        "profile":tag,"engine":"4.1.0","spec":32767,"target":{"run_id":"root"},
        "tick":0,"revision":0,"timestep":0.002,"remainder":0,"elapsed":0,
        "controls":{},"remaining":[],"integration":[0.0],"moves":[],
        "world_sha256":check_inputs(&files).unwrap()
    });
    run.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    files.insert("run.json".into(), serde_json::to_vec(&run).unwrap());
    crate::archive::encode(files, SCHEMA).unwrap()
}

#[test]
fn round_trip_profile_envelopes() {
    for (tag, inputs, fields) in [
        ("interactive-position/1", json!({}), json!({})),
        (
            "interactive-cartesian/1",
            json!({"cartesian":{"site":"tcp"},"instance_controls":null}),
            json!({"target":null}),
        ),
        (
            "interactive-program/1",
            json!({"cartesian":{"site":"tcp"},"live_program":{},"instance_controls":null}),
            json!({"target":null,"program":{}}),
        ),
        (
            "interactive-factory/1",
            json!({"live_factory":{}}),
            json!({"factory":{"tick":0}}),
        ),
        (
            "interactive-inventory/1",
            json!({"live_inventory":{}}),
            json!({"inventory":{"lots":{}}}),
        ),
        (
            "interactive-transfer/1",
            json!({"live_inventory":{},"live_transfer":{}}),
            json!({"inventory":{"transfer":{},"lots":{}}}),
        ),
        (
            "interactive-batch/1",
            json!({"live_inventory":{},"live_batch":{}}),
            json!({"inventory":{"batch":{},"lots":{}}}),
        ),
        (
            "interactive-process/1",
            json!({"live_process":{}}),
            json!({"inventory":{"process":{}}}),
        ),
        (
            "interactive-assembly/1",
            json!({"live_assembly":{}}),
            json!({"inventory":{"assembly":{}}}),
        ),
        (
            "interactive-routing/1",
            json!({"live_routing":{}}),
            json!({"inventory":{"routing":{}}}),
        ),
        (
            "interactive-production/1",
            json!({"live_production":{}}),
            json!({"inventory":{"production":{}}}),
        ),
        (
            "interactive-assay/1",
            json!({"live_assay":{}}),
            json!({"inventory":{"assay":{}}}),
        ),
    ] {
        let (files, cursor) =
            Cursor::read(&archive(tag, inputs, fields)).unwrap_or_else(|e| panic!("{tag}: {e:?}"));
        let saved = cursor.encode(files).unwrap();
        let (_, again) = Cursor::read(&saved).unwrap();
        assert_eq!(json!(again.profile), tag);
        assert_eq!(
            serde_json::to_value(cursor).unwrap(),
            serde_json::to_value(again).unwrap()
        );
    }
}

#[test]
fn reject_mixed_inventory_before_replay() {
    for (tag, inputs, inventory) in [
        (
            "interactive-process/1",
            json!({"live_process":{}}),
            json!({"process":{},"assembly":{}}),
        ),
        (
            "interactive-assay/1",
            json!({"live_assay":{}}),
            json!({"assay":{},"lots":{}}),
        ),
        (
            "interactive-transfer/1",
            json!({"live_inventory":{},"live_transfer":{}}),
            json!({"transfer":{},"batch":{}}),
        ),
        (
            "interactive-batch/1",
            json!({"live_inventory":{},"live_batch":{}}),
            json!({"batch":{},"process":{}}),
        ),
        (
            "interactive-position/1",
            json!({"live_inventory":{}}),
            Value::Null,
        ),
    ] {
        let bytes = archive(tag, inputs, json!({"inventory":inventory}));
        assert!(Cursor::read(&bytes).is_err(), "accepted {tag}");
        assert!(Cursor::read_html(&bytes).is_err());
    }
}

#[test]
fn reject_swapped_tags_and_disguised_payloads() {
    for (kind, other) in [("process", "assembly"), ("assembly", "process")] {
        for (tag, payload) in [(other, kind), (kind, other), (other, other)] {
            let bytes = archive(
                &format!("interactive-{tag}/1"),
                json!({(format!("live_{kind}")):{}}),
                json!({"inventory":{(payload):{}}}),
            );
            assert!(Cursor::read(&bytes).is_err());
        }
    }
}
