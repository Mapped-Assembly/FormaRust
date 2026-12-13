//! Golden Epic inventory and route invariants.
use forma_core::production::{Decision, Order};

fn brackets() -> Order {
    serde_json::from_str(include_str!("../../../fixtures/production/brackets.json")).unwrap()
}

#[test]
fn production_reuses_a_jig_and_reports_only_the_next_expected_stock() {
    let mut order = brackets();
    order.operations.reverse();
    let original = order.stock.clone();
    let Decision::Proposed { route, expected } = order.plan().unwrap() else {
        panic!("no route")
    };
    assert_eq!(
        route,
        ["assemble-jig", "drill", "drill", "fasten", "fasten"]
    );
    assert_eq!(order.stock, original);
    assert_eq!(expected["jig"], 1);
    assert!(!expected.contains_key("bracket"));
    order.stock = expected;
    order.machines.remove("drill-press");
    assert_eq!(order.plan().unwrap(), Decision::Unreachable);
}

#[test]
fn production_distinguishes_exhaustion_shortage_and_completion() {
    let mut order = brackets();
    order.state_limit = 1;
    assert_eq!(order.plan().unwrap(), Decision::SearchLimit);
    order.state_limit = 256;
    order.stock.insert("blank".into(), 1);
    assert_eq!(order.plan().unwrap(), Decision::Unreachable);
    order.stock.insert("bracket".into(), 2);
    assert_eq!(order.plan().unwrap(), Decision::Complete);
}

#[test]
fn production_never_double_counts_reserved_stock() {
    let mut order = brackets();
    order.operations[2].tools.insert("bushing".into(), 1);
    assert_eq!(order.plan().unwrap(), Decision::Unreachable);
    order.operations.push(order.operations[0].clone());
    assert!(order.plan().is_err());
}
