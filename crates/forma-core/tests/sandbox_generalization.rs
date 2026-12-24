//! Public symbolic contract tests for #135. No projected state is a physical receipt.
use forma_core::production::{Decision, Order};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const ACTIONS: usize = 8;
const STATES: usize = 256;
const WORLDS: [(&str, &str); 3] = [
    (
        "field",
        include_str!("../../../fixtures/production/shelter.json"),
    ),
    (
        "shipping",
        include_str!("../../../fixtures/production/freight.json"),
    ),
    (
        "fabrication",
        include_str!("../../../fixtures/production/brackets.json"),
    ),
];

type Stock = BTreeMap<String, u32>;

// The only policy input is the current public order. No name, fixture, seed,
// disturbance schedule, success oracle or previous episode is passed in.
fn decide(view: &Order) -> Decision {
    view.plan().expect("valid public capabilities")
}

fn handle(seed: u32, kind: &str, name: &str) -> String {
    format!("{:x}", Sha256::digest(format!("{seed}:{kind}:{name}")))
}

fn opaque(mut view: Order, seed: u32) -> Order {
    let ids = |s: Stock| {
        s.into_iter()
            .map(|(k, v)| (handle(seed, "resource", &k), v))
            .collect()
    };
    view.stock = ids(view.stock);
    view.goal = ids(view.goal);
    view.machines = view
        .machines
        .into_iter()
        .map(|m| handle(seed, "machine", &m))
        .collect();
    for op in &mut view.operations {
        op.id = handle(seed, "op", &op.id);
        op.machine = handle(seed, "machine", &op.machine);
        for map in [&mut op.inputs, &mut op.outputs, &mut op.tools] {
            *map = ids(std::mem::take(map));
        }
    }
    if seed % 2 == 1 {
        view.operations.reverse();
    }
    view.state_limit = STATES;
    view
}

// Independent symbolic oracle. Check inputs and reserved tools simultaneously
// against pre-action stock, then account for all deltas before committing.
fn transition(view: &Order, id: &str) -> Option<Stock> {
    let op = view.operations.iter().find(|o| o.id == id)?;
    if !view.machines.contains(&op.machine) {
        return None;
    }
    let qty = |s: &Stock, k: &str| s.get(k).copied().unwrap_or_default();
    for k in op.inputs.keys().chain(op.tools.keys()) {
        if qty(&view.stock, k) < qty(&op.inputs, k).checked_add(qty(&op.tools, k))? {
            return None;
        }
    }
    let mut next = view.stock.clone();
    for k in op.inputs.keys().chain(op.outputs.keys()) {
        let n = qty(&view.stock, k)
            .checked_sub(qty(&op.inputs, k))?
            .checked_add(qty(&op.outputs, k))?;
        if n == 0 {
            next.remove(k);
        } else {
            next.insert(k.clone(), n);
        }
    }
    Some(next)
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Verified,
    Unreachable,
    SearchLimit,
    ActionLimit,
}

fn run(mut view: Order, budget: usize, withdraw: Option<&str>) -> (Outcome, Vec<String>) {
    let mut trace = Vec::new();
    loop {
        if view.goal.iter().all(|(k, n)| view.stock.get(k) == Some(n)) {
            return (Outcome::Verified, trace);
        }
        if trace.len() == budget {
            return (Outcome::ActionLimit, trace);
        }
        match decide(&view) {
            Decision::Unreachable => return (Outcome::Unreachable, trace),
            Decision::SearchLimit => return (Outcome::SearchLimit, trace),
            Decision::Complete => panic!("policy claimed an unverified goal"),
            Decision::Proposed { route, expected } => {
                let id = &route[0];
                let next = transition(&view, id).expect("illegal action");
                assert_eq!(next, expected, "prediction disagrees with the oracle");
                view.stock = next;
                trace.push(id.clone());
                if trace.len() == 1 {
                    if let Some(machine) = withdraw {
                        assert!(view.machines.remove(machine));
                        assert!(
                            transition(&view, &route[1]).is_none(),
                            "outage must invalidate the proposed next action"
                        );
                    }
                }
            }
        }
    }
}

fn parse(data: &str) -> Order {
    serde_json::from_str(data).unwrap()
}

#[test]
fn same_policy_three_worlds() {
    for (name, data) in WORLDS {
        for seed in 0..8 {
            let view = opaque(parse(data), seed);
            let (result, trace) = run(view, ACTIONS, None);
            assert_eq!(result, Outcome::Verified);
            assert!(!trace.is_empty());
            println!(
                "{}",
                serde_json::json!({"world":name,"seed":seed,"actions":trace.len(),"trace":trace,"status":"verified"})
            );
        }
    }
}

#[test]
fn replan_after_withdrawal() {
    for seed in 0..8 {
        let data = WORLDS[0].1;
        let (result, trace) = run(
            opaque(parse(data), seed),
            ACTIONS,
            Some(&handle(seed, "machine", "hoist")),
        );
        assert_eq!(result, Outcome::Verified);
        assert_eq!(trace.len(), 4);
    }
}

#[test]
fn shortages_and_exhaustion_are_not_success() {
    for (_, data) in WORLDS {
        let fresh = || opaque(parse(data), 42);
        let mut empty = fresh();
        empty.stock.clear();
        assert_eq!(run(empty, ACTIONS, None).0, Outcome::Unreachable);
        let mut small = fresh();
        small.state_limit = 1;
        assert_eq!(run(small, ACTIONS, None).0, Outcome::SearchLimit);
        assert_eq!(run(fresh(), 1, None).0, Outcome::ActionLimit);
    }
}

#[test]
fn reject_illegal_actions_without_mutation() {
    let mut view = parse(WORLDS[1].1);
    let before = view.stock.clone();
    assert!(transition(&view, "unknown").is_none());
    let weigh = view
        .operations
        .iter_mut()
        .find(|o| o.id == "weigh")
        .unwrap();
    weigh.tools.insert("parcel".into(), 3);
    assert!(transition(&view, "weigh").is_none());
    view.operations.iter_mut().for_each(|op| op.tools.clear());
    view.machines.clear();
    assert!(transition(&view, "weigh").is_none());
    assert_eq!(view.stock, before);
}

#[test]
fn every_public_identifier_is_remapped_and_cold_runs_replay() {
    let check = |id: &String| {
        assert_eq!(id.len(), 64);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
    };
    for (_, data) in WORLDS {
        let view = opaque(parse(data), 7);
        for id in view
            .machines
            .iter()
            .chain(view.stock.keys())
            .chain(view.goal.keys())
        {
            check(id);
        }
        for op in &view.operations {
            check(&op.id);
            check(&op.machine);
            for id in op
                .inputs
                .keys()
                .chain(op.tools.keys())
                .chain(op.outputs.keys())
            {
                check(id);
            }
        }
        assert_ne!(view.goal, opaque(parse(data), 8).goal);
        assert_eq!(
            run(view, ACTIONS, None),
            run(opaque(parse(data), 7), ACTIONS, None)
        );
    }
}
