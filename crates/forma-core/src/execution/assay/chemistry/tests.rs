//! Inject calibrated and faulty stroke measurements at the ledger boundary.
//! The portability suite obtains these measurements from the actual plant.
use super::*;

fn fixture(index: usize) -> (Method, Settings) {
    let config: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/projects126/lab/configuration.json"
    ))
    .unwrap();
    let plan = &config["live_assay"];
    (
        serde_json::from_value(plan["method"].clone()).unwrap(),
        serde_json::from_value(plan["benches"][index]["settings"].clone()).unwrap(),
    )
}

fn delivered(m: &Method, b: &Settings) -> Assay {
    let mut a = Assay::new(m, b).unwrap();
    a.pickup(1, "shuttle").unwrap();
    a.deliver(2, "shuttle").unwrap();
    a
}

fn cycle(a: &mut Assay, masses: Masses) {
    let tick = a.tick;
    a.fill(tick + 1, masses).unwrap();
    a.read(tick + 2).unwrap();
    a.drain(tick + 3).unwrap();
    assert!(!a.accepted() && a.request().is_none());
    a.reset(tick + 4).unwrap();
    assert_eq!(a.snapshot()["balance_mg"], 0);
    assert_eq!(Ledger::replay(a.life.history().clone()).unwrap(), a.life);
}

fn run(a: &mut Assay) {
    while let Some(q) = a.request() {
        assert!(a.attempts.len() < 10);
        cycle(a, q);
    }
}

#[test]
fn calibration_and_unknown_reproduce_legacy_normal_batch() {
    for (i, mean) in [4.360181130233824, 2.6737007868335603, 5.125894893700353]
        .into_iter()
        .enumerate()
    {
        let (m, b) = fixture(i);
        let mut a = delivered(&m, &b);
        run(&mut a);
        assert!(a.accepted());
        assert_eq!(a.stats().unwrap().0, mean);
        assert_eq!(a.available(), [5000, 3000, 3000, 4000]);
        assert_eq!(a.snapshot()["waste_mg"], 16_000);
        for drop in &a.attempts[5..] {
            assert!(a
                .life
                .lineage(&drop.ids[0])
                .unwrap()
                .contains(&format!("{}-0", b.sample)));
        }
    }
}

#[test]
fn control_is_independent_and_retry_can_fail() {
    let (mut m, mut b) = fixture(1);
    b.detector_bias = 0.078;
    let mut a = delivered(&m, &b);
    run(&mut a);
    assert!(a.accepted());
    assert_eq!(a.attempts[4].reason, Some("control"));
    assert_eq!(a.attempts[5].step, 4);
    assert_eq!(a.snapshot()["waste_mg"], 18_000);
    assert_eq!(a.stats().unwrap().0, 2.676555915929528);

    m.lots[2].mg_l = 4.;
    let mut wrong = delivered(&m, &b);
    run(&mut wrong);
    assert_eq!(wrong.snapshot()["reason"], "control");
    assert_eq!(wrong.available()[3], 10_000);
    assert_eq!(wrong.attempts.len(), 6);
    m.steps[4].draws = vec![(1, 2000)];
    assert!(Assay::new(&m, &b).is_err());
}

#[test]
fn denied_correction_and_failed_second_stroke_never_credit_sample() {
    let (m, mut b) = fixture(2);
    for retry in [false, true] {
        b.retry = retry;
        let mut a = delivered(&m, &b);
        for _ in 0..5 {
            let q = a.request().unwrap();
            cycle(&mut a, q);
        }
        let short = [0, 0, 0, 1600];
        cycle(&mut a, short);
        assert_eq!(a.stroke_correction(), retry);
        if retry {
            let mut fixed = a.clone();
            run(&mut fixed);
            assert!(fixed.accepted());
            assert_eq!(fixed.snapshot()["waste_mg"], 17_600);
            assert_eq!(fixed.stats().unwrap().0, 5.125894893700353);
            cycle(&mut a, short);
        }
        assert_eq!(a.readings.len(), 5);
        assert_eq!(a.snapshot()["reason"], "short_fill");
        assert!(a.request().is_none());
        assert_eq!(a.snapshot()["waste_mg"], if retry { 13200 } else { 11600 });
    }
}

#[test]
fn missing_control_and_failed_drain_preserve_custody() {
    let (m, mut b) = fixture(0);
    let mut a = Assay::new(&m, &b).unwrap();
    assert!(a.deliver(1, "Intake").is_err());
    let blank = a.request().unwrap();
    assert!(a.fill(2, blank).is_err());
    a.pickup(3, "shuttle").unwrap();
    assert!(a.deliver(4, "other").is_err());
    a.deliver(5, "shuttle").unwrap();
    let before = a.snapshot();
    assert!(a.fill(6, [1, u64::MAX, 0, 0]).is_err());
    assert_eq!(a.snapshot(), before);
    a.fill(6, blank).unwrap();
    assert!(a.fill(7, blank).is_err());
    assert!(a.drain(7).is_err());
    a.read(7).unwrap();
    a.block("drain");
    assert!(a.drain(8).is_err());
    let state = a.snapshot();
    assert_eq!(state["cell_mg"], 2000);
    assert_eq!(state["waste_mg"], 0);
    assert_eq!(state["balance_mg"], 0);

    b.control_mg = 0;
    let missing = delivered(&m, &b);
    assert_eq!(missing.snapshot()["reason"], "stock");
    assert_eq!(missing.available()[2], 0);
    assert!(missing.request().is_none());
}

#[test]
fn equal_total_cannot_hide_wrong_mixture_or_bad_method() {
    let (mut m, b) = fixture(0);
    let mut a = delivered(&m, &b);
    cycle(&mut a, [2000, 0, 0, 0]);
    cycle(&mut a, [500, 1500, 0, 0]);
    assert_eq!(a.readings.len(), 1);
    assert_eq!(a.snapshot()["reason"], "fill");
    m.steps[7].draws[0].1 += 1;
    assert!(Assay::new(&m, &b).is_err());
}

#[test]
fn out_of_range_low_precision_and_bad_fit_are_not_accepted() {
    let (mut m, mut b) = fixture(0);
    for reason in ["range", "precision", "calibration"] {
        match reason {
            "range" => b.concentration = 9.,
            "precision" => {
                b.concentration = 4.35;
                m.max_rsd_pct = 0.0001;
            }
            _ => m.min_r2 = 1.,
        }
        let mut a = delivered(&m, &b);
        run(&mut a);
        assert!(!a.accepted());
        assert_eq!(a.snapshot()["reason"], reason);
    }
}
