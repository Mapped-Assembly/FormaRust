use super::*;

fn open(config: &str) -> (Book, Order) {
    let data: Value = serde_json::from_str(config).unwrap();
    let plan: Plan = serde_json::from_value(data["live_production"].clone()).unwrap();
    let mut book = Book::default();
    if let Some(cell) = plan.machining {
        cell.open(&mut book).unwrap();
    } else {
        plan.gantry.unwrap().open(&mut book).unwrap();
    }
    assert_eq!(book.stock(), plan.order.stock);
    (book, plan.order)
}

const CELL: &str = include_str!("../../../../../fixtures/projects126/brackets/configuration.json");
const FREIGHT: &str =
    include_str!("../../../../../fixtures/projects126/gantry-freight/configuration.json");

#[test]
fn a_projection_never_releases_an_unproven_bracket() {
    let (mut actual, mut order) = open(CELL);
    let mut projected = actual.clone();
    projected
        .propose(
            &mut order,
            "assemble-jig",
            &["fixture-plate".into(), "bushing".into()],
            "jig",
            None,
        )
        .unwrap();
    for n in 1..=2 {
        projected
            .propose(
                &mut order,
                "drill",
                &[format!("blank-{n}")],
                &format!("drilled-{n}"),
                Some(&format!("core-{n}")),
            )
            .unwrap();
        assert_eq!(projected.receipts[n].tools, ["jig"]);
    }
    for n in 1..=2 {
        projected
            .propose(
                &mut order,
                "fasten",
                &[format!("drilled-{n}"), format!("bolt-{n}")],
                &format!("bracket-{n}"),
                None,
            )
            .unwrap();
    }
    assert_eq!(order.plan().unwrap(), Decision::Complete);
    assert!(actual.receipts.is_empty() && actual.scrap.is_empty());
    assert_eq!(actual.stock()["blank"], 2);
    for (tick, ticket) in (1..).zip(&projected.receipts[..4]) {
        actual.commit(ticket.clone(), tick).unwrap();
        assert!(actual.commit(ticket.clone(), tick + 1).is_err());
    }
    assert_eq!(actual.receipts.len(), 4);
    assert_eq!(actual.scrap, ["core-1", "core-2"]);
    assert_eq!(actual.lots["bracket-1"].bodies, ["blank-1", "bolt-1"]);
    assert_eq!(actual.lots["drilled-2"].bodies, ["blank-2"]);
    assert_eq!(actual.lots["bolt-2"].bodies, ["bolt-2"]);
    assert_eq!(actual.lots["jig"].bodies, ["fixture-plate", "bushing"]);
    assert_eq!(actual.stock()["bracket"], 1);
}

#[test]
fn unavailable_machines_and_aliased_bodies_cannot_supply_a_route() {
    let (mut book, mut order) = open(CELL);
    assert!(book.open("extra", "blank", vec!["core-1".into()]).is_err());
    assert!(book
        .propose(
            &mut order,
            "drill",
            &["blank-1".into()],
            "part",
            Some("core-1")
        )
        .is_err());
    order.machines.remove("drill-press");
    assert!(book
        .propose(
            &mut order,
            "assemble-jig",
            &["fixture-plate".into(), "bushing".into()],
            "jig",
            None
        )
        .is_err());
    assert_eq!(book.stock(), order.stock);
    assert!(book.receipts.is_empty());
}

#[test]
fn freight_moves_top_first_without_consuming_the_manifest_or_spare() {
    let (mut book, mut order) = open(FREIGHT);
    for n in 1..=3 {
        book.propose(
            &mut order,
            "weigh",
            &[format!("parcel-{n}")],
            &format!("checked-{n}"),
            None,
        )
        .unwrap();
    }
    let mut inputs = ["pallet-1", "checked-1", "checked-1", "seal-1"].map(String::from);
    assert!(book
        .propose(&mut order, "wrap", &inputs, "sealed-1", None)
        .is_err());
    inputs[2] = "checked-2".into();
    book.propose(&mut order, "wrap", &inputs, "sealed-1", None)
        .unwrap();
    book.propose(
        &mut order,
        "release",
        &["sealed-1".into()],
        "dispatched-1",
        None,
    )
    .unwrap();
    assert_eq!(
        book.lots["dispatched-1"].bodies,
        ["seal-1", "parcel-2", "parcel-1", "pallet-1"]
    );
    assert_eq!(book.lots["checked-3"].bodies, ["parcel-3"]);
    assert_eq!(book.receipts[4].tools, ["manifest-1"]);
    assert_eq!(book.stock()["manifest"], 1);
    assert_eq!(order.plan().unwrap(), Decision::Complete);
}
