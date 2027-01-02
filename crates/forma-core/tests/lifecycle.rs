//! Physical inventory invariants shared by the CLI and WASM.
use forma_core::lifecycle::{audit_json, Event, History, Ledger, Location, Placement};
use serde_json::{json, Value};

const MILL: &str = include_str!("../../../fixtures/lifecycle-mill.json");

fn fixture() -> Value {
    serde_json::from_str(MILL).unwrap()
}

fn history() -> History {
    serde_json::from_value(fixture()["history"].take()).unwrap()
}

fn through(revision: usize) -> Ledger {
    let mut h = history();
    h.events.truncate(revision);
    Ledger::replay(h).unwrap()
}

fn reject(ledger: &mut Ledger, event: Value, code: &str) {
    let before = ledger.clone();
    let event = serde_json::from_value(event).unwrap();
    assert_eq!(ledger.apply(event).unwrap_err().code, code);
    assert_eq!(*ledger, before);
}

#[test]
fn dispatched_carton_traces_back_to_opening_stock_and_inbound_delivery() {
    let ledger = through(9);
    let result: Value = serde_json::from_str(&audit_json(MILL).unwrap()).unwrap();
    assert_eq!(result, serde_json::to_value(&ledger).unwrap());
    assert_eq!(result["active"], json!({"remainder":{"at":"mill"}}));
    assert_eq!(result["entities"]["box"]["contents"], json!(["roll"]));
    assert_eq!(result["entities"]["roll"]["created"], 3);
    for id in ["pallet", "box", "roll"] {
        assert_eq!(ledger.record(id).unwrap().retired, Some(8));
    }
    assert_eq!(ledger.record("trim").unwrap().retired, Some(9));
    assert_eq!(
        ledger
            .direct_inputs("box")
            .unwrap()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["blank", "roll"]
    );
    assert_eq!(
        ledger
            .direct_inputs("pallet")
            .unwrap()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["box"]
    );
    assert!(ledger.direct_inputs("blank").unwrap().next().is_none());
    assert_eq!(ledger.record("blank").unwrap().created, 1);
    assert_eq!(ledger.record("yarn").unwrap().created, 0);
    assert_eq!(
        ledger.lineage("box").unwrap(),
        ["blank", "box", "cloth", "core", "film", "label", "roll", "yarn"]
            .map(String::from)
            .into()
    );
    assert_eq!(ledger.lineage("missing").unwrap_err().code, "REFERENCE");
}

#[test]
fn restart_and_exact_retries_preserve_original_revisions() {
    let mut ledger = through(5);
    let saved = serde_json::to_string(ledger.history()).unwrap();
    ledger = Ledger::replay(serde_json::from_str(&saved).unwrap()).unwrap();
    for (i, event) in history().events.into_iter().enumerate() {
        assert_eq!(ledger.apply(event).unwrap(), i as u64 + 1);
    }
    assert_eq!(ledger, through(9));
    let mut event = fixture()["history"]["events"][0].take();
    event["tick"] = json!(70);
    reject(&mut ledger, event.clone(), "CONFLICT");
    event["operation"] = json!("another");
    reject(&mut ledger, event.clone(), "REVISION");
    event["expected_revision"] = json!(9);
    event["tick"] = json!(60);
    reject(&mut ledger, event.clone(), "TIME");
    event["tick"] = json!(70);
    // Same ID after consumption, and same delivery under a new ID.
    reject(&mut ledger, event.clone(), "DUPLICATE_ID");
    event["action"]["entity"]["id"] = json!("other");
    reject(&mut ledger, event, "DUPLICATE_ID");
}

#[test]
fn missing_material_and_invalid_splits_fail_atomically() {
    let mut ledger = through(2);
    let wrap = fixture()["history"]["events"][2].take();
    for (path, value, code) in [
        ("/inputs/1", json!("missing"), "LOCATION"),
        ("/inputs/1", json!("cloth"), "DUPLICATE_ID"),
        ("/inputs", json!([]), "BALANCE"),
        ("/outputs", json!([]), "BALANCE"),
        ("/outputs/1/id", json!("roll"), "DUPLICATE_ID"),
        ("/outputs/1/id", json!("yarn"), "DUPLICATE_ID"),
        ("/outputs/1/components/0/quantity", json!(0), "QUANTITY"),
        (
            "/outputs/1/components/0/quantity",
            json!(u64::MAX),
            "QUANTITY",
        ),
        ("/outputs/1/components/0/quantity", json!(3999), "BALANCE"),
        ("/outputs/1/components/0/quantity", json!(4001), "BALANCE"),
        ("/outputs/1/components/0/unit", json!("mg"), "BALANCE"),
        (
            "/outputs/1/components/0/material",
            json!("cotton"),
            "BALANCE",
        ),
    ] {
        let mut bad = wrap.clone();
        *bad["action"].pointer_mut(path).unwrap() = value;
        reject(&mut ledger, bad, code);
    }
    ledger.apply(serde_json::from_value(wrap).unwrap()).unwrap();
    assert_eq!(ledger, through(3));
}

#[test]
fn no_independent_move_or_consumption_of_packed_cargo() {
    let mut ledger = through(6);
    let mut event = fixture()["history"]["events"][6].take();
    for (field, value, code) in [
        ("id", "roll", "LOCATION"),
        ("id", "box", "LOCATION"),
        ("to", "mill", "LOCATION"),
        ("carrier", " ", "IDENTITY"),
        ("evidence", "", "IDENTITY"),
    ] {
        let mut bad = event.clone();
        bad["action"][field] = json!(value);
        reject(&mut ledger, bad, code);
    }
    event["action"] = json!({"kind":"pack","id":"pallet","container":"pallet"});
    reject(&mut ledger, event.clone(), "CONTAINMENT");
    event["action"] = json!({"kind":"pack","id":"pallet","container":"roll"});
    reject(&mut ledger, event.clone(), "LOCATION");
    event["action"] = json!({"kind":"transform","inputs":["pallet"],"process":"shred",
        "outputs":[{"id":"chips","components":[{"material":"wood-pallet","unit":"piece","quantity":1}]}]});
    reject(&mut ledger, event.clone(), "CONTAINMENT");
    event["action"] = json!({"kind":"unpack","id":"roll","container":"pallet"});
    reject(&mut ledger, event, "CONTAINMENT");
}

#[test]
fn unpack_at_destination_keeps_identity_and_removes_it_from_dispatch() {
    let mut ledger = through(7);
    let mut event = json!({"operation":"unload","expected_revision":7,"tick":62,"at":"mill",
        "action":{"kind":"unpack","id":"box","container":"pallet"}});
    reject(&mut ledger, event.clone(), "LOCATION");
    event["at"] = json!("dock");
    ledger
        .apply(serde_json::from_value(event).unwrap())
        .unwrap();
    let mut ship = history().events[7].clone();
    ship.expected_revision = 8;
    ledger.apply(ship).unwrap();
    assert_eq!(ledger.active()["box"], Location::At("dock".into()));
    assert_eq!(ledger.active()["roll"], Location::Inside("box".into()));
    assert!(ledger.record("pallet").unwrap().contents.is_empty());
    assert!(ledger.direct_inputs("pallet").unwrap().next().is_none());
    assert_eq!(
        ledger.lineage("pallet").unwrap(),
        ["pallet".to_owned()].into()
    );
    assert_eq!(ledger.record("box").unwrap().retired, None);
}

#[test]
fn visible_meshes_cannot_define_inventory() {
    let ledger = through(6);
    let mut observed: Vec<_> = ledger
        .active()
        .iter()
        .map(|(id, location)| Placement {
            id: id.clone(),
            location: location.clone(),
        })
        .collect();
    ledger.verify(&observed).unwrap();
    observed.retain(|p| p.id != "roll");
    assert_eq!(ledger.verify(&observed).unwrap_err().code, "MISSING_ENTITY");
    for unexpected in [
        json!({"id":"phantom","location":{"at":"mill"}}),
        json!({"id":"roll","location":{"at":"mill"}}),
        json!({"id":"roll","location":{"inside":"pallet"}}),
        json!({"id":"box","location":{"inside":"pallet"}}),
    ] {
        observed.push(serde_json::from_value(unexpected).unwrap());
        assert_eq!(
            ledger.verify(&observed).unwrap_err().code,
            "UNEXPLAINED_ENTITY"
        );
        observed.pop();
    }
}

#[test]
fn malformed_or_ambiguous_history_is_rejected() {
    let mut h = history();
    h.events.push(h.events[0].clone());
    assert_eq!(Ledger::replay(h).unwrap_err().code, "DUPLICATE_ID");
    let mut h = history();
    h.initial.push(h.initial[0].clone());
    assert_eq!(Ledger::replay(h).unwrap_err().code, "DUPLICATE_ID");
    let mut bad = fixture();
    bad["history"]["version"] = json!(2);
    assert_eq!(audit_json(&bad.to_string()).unwrap_err().code, "SCHEMA");
    let mut bad = fixture();
    bad["observed"] = json!([]);
    assert_eq!(
        audit_json(&bad.to_string()).unwrap_err().code,
        "MISSING_ENTITY"
    );
    let mut bad = fixture();
    bad["history"]["events"][7]["action"]["destination"] = json!("  ");
    assert_eq!(audit_json(&bad.to_string()).unwrap_err().code, "IDENTITY");
    let mut bad = fixture();
    bad["history"]["events"][0]["action"]["visible"] = json!(true);
    assert_eq!(audit_json(&bad.to_string()).unwrap_err().code, "DECODE");
    assert!(serde_json::from_value::<Event>(json!({"kind":"spawn"})).is_err());
}
