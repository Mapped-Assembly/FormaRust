//! Exercise the gates independently of the complete MuJoCo/browser suite.
use super::*;

fn plan(warehouse: bool) -> Plan {
    let config: Value = serde_json::from_str(if warehouse {
        include_str!("../../../../../fixtures/projects126/warehouse/configuration.json")
    } else {
        include_str!("../../../../../fixtures/projects126/contention/configuration.json")
    })
    .unwrap();
    serde_json::from_value(config["live_routing"].clone()).unwrap()
}

fn step(phase: Phase, lane: usize) -> Step {
    Step {
        phase,
        lane,
        feed: vec![],
        goal: Map::new(),
    }
}

#[test]
fn dock_claim_is_private_and_cannot_ship_before_seating() {
    let p = plan(true);
    let mut inventory = Stock::new(&p).unwrap();
    let mut release = step(Release, 0);
    release.feed = vec![0, 1];
    let index = step(Index, 0);
    inventory.finish(&p, &release, Some(&index), 10).unwrap();
    let stock = &mut inventory.live;
    let claims = stock.state["receipts"].as_array().unwrap().clone();
    let mut external = Live::bind(&p.inventory, |_| true).unwrap();
    for r in &claims[..2] {
        external
            .request(&json!({"apply":r["command"]}).to_string(), 10)
            .unwrap();
    }
    let rev = external.state.clone();
    let denied = external
        .request(&json!({"apply":claims[2]["command"]}).to_string(), 10)
        .unwrap_err();
    assert_eq!(denied.code, "NOT_STORED");
    assert_eq!(external.state, rev);
    let before = stock.state.clone();
    let dispatch = json!({"operation":"early","owner":"forklift","expected_revision":3,
        "tick":11,"action":{"kind":"dispatch","reservation":"hold-express","shipment":"early","destination":"buyer"}});
    assert!(stock.measured(dispatch, 11).is_err());
    assert_eq!(stock.state, before);
    assert!(inventory.authorize(&p, &step(Lift, 1)).is_err());
    inventory.authorize(&p, &step(Lift, 0)).unwrap();
    inventory.finish(&p, &step(Seat, 0), None, 12).unwrap();
    inventory.finish(&p, &step(Withdraw, 0), None, 13).unwrap();
    assert_eq!(inventory.verified, 1);
    assert_eq!(inventory.live.state["warehouse"]["receiving"], 1);
    assert!(inventory.authorize(&p, &index).is_err());
}

#[test]
fn whole_claim_then_partition_requires_each_machine_to_own_the_clamp() {
    let mut p = plan(false);
    for _ in 0..2 {
        let mut stock = Stock::new(&p).unwrap();
        let first = step(Clamp, 0);
        assert!(stock.authorize(&p, &first).is_err());
        stock.finish(&p, &step(Stage, 0), Some(&first), 1).unwrap();
        assert_eq!(stock.live.state["revision"], 1);
        assert_eq!(stock.conflicts[0]["code"], "REVISION");
        assert_eq!(stock.conflicts[1]["code"], "RESERVED");
        for i in 0..3 {
            stock.authorize(&p, &step(Push, i)).unwrap();
            let mut missing = stock.clone();
            let hold = ["a", "left", "grip"][i];
            missing.live.state["reservations"][hold]["tool"] = Value::Null;
            assert!(missing.authorize(&p, &step(Push, i)).is_err());
            if i == 1 {
                assert_eq!(stock.conflicts[2]["code"], "BUSY");
                assert!(stock.authorize(&p, &step(Push, 2)).is_err());
            }
            stock
                .finish(&p, &step(Reset, i), None, 2 + i as u64)
                .unwrap();
            let live = &stock.live.state;
            let total: u64 = live["lots"]
                .as_object()
                .unwrap()
                .values()
                .map(|v| v["quantity"].as_u64().unwrap())
                .sum();
            assert_eq!(total, 1000);
        }
        assert_eq!(stock.verified, 3);
        assert_eq!(stock.live.state["reservations"], json!({}));
        assert_eq!(stock.live.state["revision"], 10);
        p.separation.as_mut().unwrap().competitors.reverse();
    }
}

#[test]
fn invalid_opening_owner_or_mass_cannot_reach_the_first_command() {
    let mut p = plan(false);
    p.inventory["initial"][0]["entity"]["components"][0]["quantity"] = json!(999);
    assert!(Stock::new(&p).is_err());
    let mut p = plan(true);
    p.inventory["machines"][0] = json!("unknown");
    assert!(Stock::new(&p).is_err());
}

#[test]
fn a_late_inbound_shipment_cannot_feed_early() {
    let mut p = plan(true);
    p.transport.as_mut().unwrap().loads[0].arrival = 12;
    let mut stock = Stock::new(&p).unwrap();
    let mut feed = step(Feed, 0);
    feed.feed = vec![0];
    assert!(stock.finish(&p, &step(Stage, 0), Some(&feed), 11).is_err());
    stock.finish(&p, &step(Stage, 0), Some(&feed), 12).unwrap();
    assert_eq!(stock.live.state["revision"], 0);
}
