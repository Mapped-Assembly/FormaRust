use forma_core::execution::{BilateralContact, Feedback};
use std::collections::BTreeMap;

#[test]
fn discovers_each_object_and_requires_two_distinct_known_jaw_sides() {
    let mut feedback = Feedback {
        time_s: 0.0,
        positions: BTreeMap::new(),
        observations: BTreeMap::from([
            ("contact_pairs_complete".into(), 1.0),
            ("body_contact_pairs_complete".into(), 1.0),
            ("body:left:x_mm".into(), 0.0),
            ("body:right:x_mm".into(), 0.0),
            ("body:alpha:x_mm".into(), 0.0),
            ("body:beta:x_mm".into(), 0.0),
            ("body_contact:[\"alpha\",\"left\"]".into(), 2.0),
            ("body_contact:[\"alpha\",\"right\"]".into(), 3.0),
            ("body_contact:[\"beta\",\"left\"]".into(), 4.0),
        ]),
        fault: None,
        joints: vec![],
    };
    let contract = BilateralContact {
        jaw_groups: [vec!["left".into()], vec!["right".into()]],
        objects: vec!["alpha".into(), "beta".into()],
        minimum_force_n: 0.1,
    };
    contract.validate(&feedback).unwrap();
    assert_eq!(contract.forces(&feedback)["alpha"], Some([2.0, 3.0]));
    assert_eq!(contract.forces(&feedback)["beta"], Some([4.0, 0.0]));
    feedback
        .observations
        .remove("body_contact:[\"alpha\",\"right\"]");
    feedback
        .observations
        .insert("body_contact_pairs_complete".into(), 0.0);
    assert_eq!(contract.forces(&feedback)["alpha"], None);
    let mut ambiguous = contract.clone();
    ambiguous.jaw_groups[1] = ambiguous.jaw_groups[0].clone();
    assert!(ambiguous.validate(&feedback).is_err());
    let mut duplicated = contract.clone();
    duplicated.jaw_groups[0].push("left".into());
    assert!(duplicated.validate(&feedback).is_err());
}
