use forma_core::factory::inventory::run;
use serde_json::{json, Value};

fn opening() -> Value {
    let spec: Value = serde_json::from_str(include_str!(
        "../../../fixtures/factory/inventory/contention.json"
    ))
    .unwrap();
    json!({"open":spec})
}

fn request(saved: &str, request: &Value) -> Value {
    run(saved, &request.to_string())
}

fn accept(saved: &str, input: &Value) -> String {
    let result = request(saved, input);
    assert_eq!(result["ok"], true, "{result}");
    result["checkpoint"].as_str().unwrap().to_owned()
}

fn claim(amount: Value) -> Value {
    json!({"apply":{"operation":"hold","owner":"west","expected_revision":0,"tick":7,
        "action":{"kind":"reserve","lot":"blank","amount":amount,"tool":"clamp"}}})
}

#[test]
fn integer_precision_and_replay_are_host_independent() {
    for unit in ["piece", "mg", "mm"] {
        let mut open = opening();
        let stock = json!({"unit":unit,"material":"steel","quantity":u64::MAX});
        open["open"]["initial"][0]["entity"]["components"][0] = stock.clone();
        let start = accept("", &open);
        let held = accept(&start, &claim(stock.clone()));
        let mut commit = json!({"apply":{"operation":"use","owner":"west","expected_revision":1,"tick":8,
            "action":{"kind":"commit","reservation":"hold","product":"part","used":stock,"remainder":"tail"}}});
        commit["apply"]["action"]["used"]["quantity"] = json!(u64::MAX - 1);
        let saved = accept(&held, &commit);
        let inspect = request(&saved, &json!("inspect"));
        assert_eq!(inspect["state"]["lots"]["tail"]["quantity"], 1);
        assert_eq!(inspect["state"]["lots"]["part"]["quantity"], u64::MAX - 1);
        let retry = request(&saved, &commit);
        assert!(retry.get("checkpoint").is_none());
        assert_eq!(retry["receipt"], inspect["state"]["receipts"][1]);
        assert_eq!(retry["state"], inspect["state"]);
        let mut damaged: Value = serde_json::from_str(&saved).unwrap();
        damaged["commands"][0]["owner"] = json!("east");
        let rejected = request(&damaged.to_string(), &json!("inspect"));
        assert_eq!(rejected["error"]["code"], "OWNER");
        assert!(rejected.get("checkpoint").is_none());
    }
}

#[test]
fn no_write_on_invalid_precision_provenance_or_resource() {
    let mut open = opening();
    let saved = accept("", &open);
    open["open"]["initial"][0]["source"] = json!("");
    assert_eq!(request("", &open)["error"]["code"], "IDENTITY");
    let mut cmd = claim(json!({"unit":"mg","material":"steel","quantity":10}));
    for qty in ["0.5", "-1", "18446744073709551616"] {
        let text = cmd
            .to_string()
            .replace("\"quantity\":10", &format!("\"quantity\":{qty}"));
        let rejected = run(&saved, &text);
        assert_eq!(rejected["error"]["code"], "SCHEMA");
        assert!(rejected.get("checkpoint").is_none());
    }
    cmd["apply"]["action"]["tool"] = json!("unknown");
    assert_eq!(request(&saved, &cmd)["error"]["code"], "TOOL");
    cmd["apply"]["action"]["tool"] = json!("clamp");
    let candidate = accept(&saved, &cmd);
    // Abandon the candidate as a failed publisher would. Nothing leaked into the retry.
    assert_eq!(request(&saved, &json!("inspect"))["state"]["revision"], 0);
    assert_eq!(accept(&saved, &cmd), candidate);
}

#[test]
fn warehouse_is_opt_in_and_requires_distinct_bounded_stations() {
    let mut open = opening();
    let original = accept("", &open);
    let delivery = json!({"apply":{"operation":"in","owner":"west","tick":1,"expected_revision":0,
        "action":{"kind":"receive","delivery":"truck","entity":{"id":"load","components":[]}}}});
    assert_eq!(request(&original, &delivery)["error"]["code"], "WAREHOUSE");
    for (dock, slots, rate) in [("mill", 1, 1), ("dock", 0, 1), ("dock", 1, 0)] {
        open["open"]["warehouse"] =
            json!({"dock":dock,"receiving_slots":slots,"dispatch_per_tick":rate});
        assert_eq!(request("", &open)["error"]["code"], "WAREHOUSE");
    }
    open["open"]["warehouse"] = json!({"dock":"dock","receiving_slots":2,"dispatch_per_tick":2});
    let saved = accept("", &open);
    let invalid = request(&saved, &delivery);
    assert_eq!(invalid["error"]["code"], "ACCOUNT");
    assert!(invalid.get("checkpoint").is_none());
}

#[test]
fn dock_occupancy_does_not_steal_storage_slots_from_splits() {
    let mut open = opening();
    open["open"]["capacity"] = json!(2);
    open["open"]["warehouse"] = json!({"dock":"in","receiving_slots":1,"dispatch_per_tick":1});
    let start = accept("", &open);
    let held = accept(
        &start,
        &claim(json!({"material":"steel","unit":"mg","quantity":1000})),
    );
    let inbound = json!({"apply":{"operation":"arrive","owner":"east","tick":8,"expected_revision":1,
        "action":{"kind":"receive","delivery":"truck","entity":{"id":"load","components":[
            {"material":"plate","unit":"piece","quantity":2}]}}}});
    let staged = accept(&held, &inbound);
    let cut = json!({"apply":{"operation":"cut","owner":"west","expected_revision":2,"tick":9,
        "action":{"kind":"commit","reservation":"hold","product":"part","remainder":"scrap",
            "used":{"material":"steel","unit":"mg","quantity":600}}}});
    let split = accept(&staged, &cut);
    let state = request(&split, &json!("inspect"));
    assert_eq!(state["state"]["warehouse"]["stored"], 2);
    assert_eq!(state["state"]["warehouse"]["receiving"], 1);
    let putaway = json!({"apply":{"operation":"store","owner":"east","tick":10,"expected_revision":3,
        "action":{"kind":"store","lot":"load"}}});
    let rejected = request(&split, &putaway);
    assert_eq!(rejected["error"]["code"], "CAPACITY");
    assert!(rejected.get("checkpoint").is_none());
}
