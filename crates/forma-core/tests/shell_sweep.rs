//! World-space shell sweeps use the same continuous proof as scene motion.
use forma_core::non_penetration::{
    sweep::{verify_complete_shell_sweep, verify_shell_sweep, ShellRule, ShellSegment},
    Triangle,
};

fn face(z: f64) -> Triangle {
    [[0., 0., z], [4., 0., z], [0., 4., z]]
}

fn shell<'a>(id: &'a str, start: &'a [Triangle], end: &'a [Triangle]) -> ShellSegment<'a> {
    ShellSegment {
        id,
        start_mm: start,
        end_mm: end,
        radius_mm: 0.,
        error_mm: 0.,
    }
}

const RULE: ShellRule<'static> = ShellRule {
    id: "free",
    a: "plate",
    b: "sheet",
    required_gap_mm: 2.,
};

#[test]
fn stationary_and_initial_overlap_are_checked_without_a_prior_pose_test() {
    let a = [face(0.)];
    let b = [face(2.4)];
    let c = [face(10.)];
    let plate = ShellSegment {
        radius_mm: 0.5,
        ..shell("plate", &a, &a)
    };
    for end in [&b, &c] {
        let err = verify_shell_sweep(&[plate, shell("sheet", &b, end)], &[RULE]).unwrap_err();
        assert_eq!(err.code, "NON_PENETRATION");
        assert_eq!(err.path, RULE.id);
        assert_eq!(err.message, "insufficient_gap");
        assert_eq!(err.details.unwrap()["witness"]["a_feature"], "plate");
    }
}

#[test]
fn clear_endpoints_and_midpoint_cannot_hide_a_crossing() {
    let a = [face(0.)];
    let b = [face(-10.)];
    let c = [face(30.)];
    let plate = shell("plate", &a, &a);
    for frame in [&b, &c] {
        verify_shell_sweep(&[plate, shell("sheet", frame, frame)], &[RULE]).unwrap();
    }
    let err = verify_shell_sweep(&[plate, shell("sheet", &b, &c)], &[RULE]).unwrap_err();
    assert_eq!(err.code, "NON_PENETRATION");
    let details = err.details.unwrap();
    let t = details["fraction"].as_f64().unwrap();
    assert!((0.2..0.20001).contains(&t));
    assert_eq!(details["witness"]["b_feature"], "sheet");
}

#[test]
fn error_budgets_reduce_clearance_and_uncertainty_fails_closed() {
    let a = [face(0.)];
    let b = [face(3.25)];
    let plate = ShellSegment {
        radius_mm: 0.5,
        error_mm: 0.1,
        ..shell("plate", &a, &a)
    };
    let mut sheet = ShellSegment {
        radius_mm: 0.5,
        error_mm: 0.1,
        ..shell("sheet", &b, &b)
    };
    verify_shell_sweep(&[plate, sheet], &[RULE]).unwrap();
    sheet.error_mm = 0.2;
    let err = verify_shell_sweep(&[plate, sheet], &[RULE]).unwrap_err();
    assert_eq!(err.code, "NON_PENETRATION_UNRESOLVED");
}

#[test]
fn paired_motion_uses_narrow_phase_and_reports_deterministic_per_rule_work() {
    let a = [face(0.)];
    let b = [face(3.)];
    let c = [face(20.)];
    let d = [face(23.)];
    let e = [face(50.), face(60.)];
    let plate = shell("plate", &a, &c);
    let sheet = shell("sheet", &b, &d);
    let far = shell("far", &e, &e);
    let second = ShellRule {
        id: "apart",
        b: "far",
        ..RULE
    };
    let result = verify_shell_sweep(&[plate, sheet, far], &[RULE, second]).unwrap();
    assert_eq!(
        result.keys().map(String::as_str).collect::<Vec<_>>(),
        ["apart", "free"]
    );
    assert_eq!(result["apart"].possible_pairs, 2);
    assert_eq!(result["apart"].candidates, 0);
    assert_eq!(result["free"].possible_pairs, 1);
    assert_eq!(result["free"].candidates, 1);
    assert!(result["free"].queries > 1);
    assert!(result["free"].max_vertex_travel_mm >= 20.);
    let reversed = ShellRule {
        a: RULE.b,
        b: RULE.a,
        ..RULE
    };
    let again = verify_shell_sweep(&[far, sheet, plate], &[second, reversed]).unwrap();
    assert_eq!(
        serde_json::to_string(&result).unwrap(),
        serde_json::to_string(&again).unwrap()
    );
}

#[test]
fn reject_malformed_shells_and_unbound_pairs_even_when_distant() {
    let a = [face(0.)];
    let b = [face(100.)];
    let plate = shell("plate", &a, &a);
    let sheet = shell("sheet", &b, &b);
    let mut folded = b;
    folded[0].swap(1, 2);
    let bad = [face(f64::NAN)];
    for invalid in [
        shell("sheet", &[], &[]),
        shell("sheet", &b, &[]),
        shell("sheet", &b, &folded),
        shell("sheet", &bad, &b),
        ShellSegment {
            radius_mm: -1.,
            ..sheet
        },
        ShellSegment {
            error_mm: f64::INFINITY,
            ..sheet
        },
        ShellSegment {
            error_mm: -0.1,
            ..sheet
        },
    ] {
        assert!(verify_shell_sweep(&[plate, invalid], &[RULE]).is_err());
    }
    for invalid in [
        ShellRule {
            b: "missing",
            ..RULE
        },
        ShellRule { b: RULE.a, ..RULE },
        ShellRule {
            required_gap_mm: f64::NAN,
            ..RULE
        },
        ShellRule {
            required_gap_mm: 0.,
            ..RULE
        },
    ] {
        assert!(verify_shell_sweep(&[plate, sheet], &[invalid]).is_err());
    }
    assert!(verify_shell_sweep(&[plate, sheet], &[]).is_err());
    assert!(verify_shell_sweep(&[plate, sheet, sheet], &[RULE]).is_err());
    assert!(verify_shell_sweep(&[plate, sheet], &[RULE, RULE]).is_err());
    assert!(verify_shell_sweep(&[plate, sheet, shell("unused", &b, &b)], &[RULE]).is_err());
}

#[test]
fn large_separated_sets_prune_but_candidate_exhaustion_never_returns_a_partial_result() {
    let a = vec![face(0.); 3500];
    let b = vec![face(10.); 3500];
    let plate = shell("plate", &a, &a);
    let result = verify_shell_sweep(&[plate, shell("sheet", &b, &b)], &[RULE]).unwrap();
    assert_eq!(result["free"].possible_pairs, 12_250_000);
    assert_eq!(result["free"].node_visits, 1);
    assert_eq!(result["free"].queries, 0);

    let crossing = shell("sheet", &a[..501], &b[..501]);
    let err = verify_shell_sweep(&[plate, crossing], &[RULE]).unwrap_err();
    assert_eq!(err.code, "NON_PENETRATION_UNRESOLVED");
    assert!(err.message.contains("budget"));
}

#[test]
fn complete_sweep_rejects_an_omitted_crossing_even_when_every_body_has_a_rule() {
    let a = [face(0.)];
    let b = [face(100.)];
    let start = [face(-10.)];
    let end = [face(30.)];
    let plate = shell("plate", &a, &a);
    let far = shell("far", &b, &b);
    let sheet = shell("sheet", &start, &end);
    let inventory = [("sheet", 1), ("plate", 1), ("far", 1)];
    let left = ShellRule {
        id: "left",
        b: "far",
        ..RULE
    };
    let right = ShellRule {
        id: "right",
        a: "far",
        ..RULE
    };
    let bodies = [sheet, plate, far];
    verify_shell_sweep(&bodies, &[left, right]).unwrap();
    let duplicate = ShellRule {
        id: "extra",
        a: "far",
        b: "plate",
        ..RULE
    };
    for rules in [vec![left, right], vec![right, duplicate, left]] {
        let err = verify_complete_shell_sweep(&inventory, &bodies, &rules, 2.).unwrap_err();
        assert_eq!(err.code, "NON_PENETRATION_BINDING");
        assert_eq!(
            err.details.unwrap()["surface_ids"],
            serde_json::json!(["plate", "sheet"])
        );
    }
    let rules = [right, RULE, left];
    for frame in [&start, &end] {
        let pose = [far, plate, shell("sheet", frame, frame)];
        let work = verify_complete_shell_sweep(&inventory, &pose, &rules, 2.).unwrap();
        assert_eq!(work.len(), 3);
    }
    let err = verify_complete_shell_sweep(&inventory, &bodies, &rules, 2.).unwrap_err();
    assert_eq!(err.code, "NON_PENETRATION");
    assert_eq!(err.path, "free");
    assert!(err.details.unwrap()["fraction"].as_f64().unwrap() < 0.21);
}

#[test]
fn complete_sweep_requires_the_source_inventory_and_clearance_floor() {
    let a = [face(0.)];
    let b = [face(100.)];
    let shells = [shell("plate", &a, &a), shell("sheet", &b, &b)];
    let inventory = [("plate", 1), ("sheet", 1)];
    for invalid in [
        vec![],
        vec![("plate", 1), ("sheet", 1), ("hidden", 1)],
        vec![("plate", 1), ("sheet", 2)],
        vec![("plate", 1), ("plate", 1)],
        vec![("plate", 1), ("other", 1)],
    ] {
        assert!(verify_complete_shell_sweep(&invalid, &shells, &[RULE], 2.).is_err());
    }
    for floor in [0., f64::NAN, f64::INFINITY, 2.001] {
        assert!(verify_complete_shell_sweep(&inventory, &shells, &[RULE], floor).is_err());
    }
    let reverse = ShellRule {
        a: RULE.b,
        b: RULE.a,
        ..RULE
    };
    verify_complete_shell_sweep(&inventory, &shells, &[reverse], 1.).unwrap();
}
