use super::*;
use crate::execution::stage::StageDecision as Verdict;

fn recipe() -> Recipe {
    let lot = |id: &str, unit: &str, quantity: u64| {
        json!({"at":"plant","source":format!("input-{id}"), "entity":{
            "id":id,"components":[{"material":id,"unit":unit,"quantity":quantity}]
        }})
    };
    serde_json::from_value(json!({
        "yarn":lot("thread","mg",5_000_000), "film":lot("foil","mm",6000),
        "core":lot("tube","piece",1), "blank":lot("card","piece",1),
        "label":lot("tag","piece",1), "pallet":lot("base","piece",1),
        "output":{"cloth":"web","trim":"edge","scrap":"fibre","yarn_left":"balance",
            "wip":"work","roll":"roll","box":"carton","offcut":"end","remainder":"spool"},
        "raw_width_mm":400,"linear_density_mg_per_mm":1000,"min_cloth_mg":4_800_000,
        "min_film_applied_mm":1950,"min_film_efficiency_ppm":950_000,
        "carrier":"fork","dock":"dock","destination":"manifest"
    }))
    .unwrap()
}

// Rebuild each observed inventory from its wire evidence, including failures.
fn check(ledger: &Ledger) -> Value {
    let s = ledger.snapshot("loom");
    let replay =
        Lifecycle::replay(serde_json::from_value(s["lifecycle"].clone()).unwrap()).unwrap();
    assert_eq!(replay, ledger.life);
    let q = |key: &str| s[key].as_u64().unwrap();
    assert_eq!(q("yarn_mg"), q("cloth_mg") + q("trim_mg") + q("scrap_mg"));
    assert_eq!(q("yarn_mg") + q("yarn_left_mg"), 5_000_000);
    assert_eq!(
        q("film_drawn_mm"),
        q("film_applied_mm") + q("film_waste_mm")
    );
    assert_eq!(q("film_drawn_mm") + q("film_left_mm"), 6000);
    s
}

#[test]
fn measured_conversion_preserves_nested_manifest_and_leaves_waste_onsite() {
    let mut l = Ledger::new(recipe()).unwrap();
    assert_eq!(l.raw_width_mm(), 400.);
    assert!(l
        .cut(1, 4990., 390., Verdict::new(true, true))
        .unwrap()
        .verified());
    let s = check(&l);
    assert_eq!(s["cloth_mg"], 4_865_250);
    assert_eq!(s["trim_mg"], 124_750);
    assert_eq!(s["yield_ppm"], 975_000);
    assert!(l
        .wrap(2, 2050., 2000., Verdict::new(true, true))
        .unwrap()
        .verified());
    let s = check(&l);
    assert_eq!(s["film_waste_mm"], 50);
    assert_eq!(s["reservations"], json!(["tag", "card", "base", "work"]));
    l.pack(3).unwrap();
    assert_eq!(check(&l)["input_ids"], json!([]));
    assert_eq!(check(&l)["active"]["roll"], json!({"inside":"carton"}));
    l.load(4).unwrap();
    assert_eq!(check(&l)["input_ids"], json!(["carton"]));
    assert_eq!(check(&l)["reservations"], json!(["base"]));
    assert_eq!(
        check(&l)["claims"],
        json!({"base":{"owner":"loom","lot":"base","kind":"exclusive_input"}})
    );
    l.ship(5).unwrap();
    assert_eq!(check(&l)["input_ids"], json!(["carton"]));
    let s = check(&l);
    assert_eq!(
        s["lineage"],
        json!(["base", "card", "carton", "foil", "roll", "tag", "thread", "tube", "web", "work"])
    );
    assert_eq!(s["reservations"], json!([]));
    assert_eq!(s["claims"], json!({}));
    assert_eq!(
        s["active"],
        json!({"balance":{"at":"plant"},"edge":{"at":"plant"},
        "end":{"at":"plant"},"spool":{"at":"plant"}})
    );
    assert!(l.ship(6).is_err());
    assert_eq!(l.snapshot("loom"), s);
}

#[test]
fn rounding_leaves_a_conserved_remainder_and_replay_rejects_extra_mass() {
    let mut r = recipe();
    r.linear_density_mg_per_mm = 7;
    r.raw_width_mm = 4;
    r.min_cloth_mg = 11;
    let mut l = Ledger::new(r).unwrap();
    assert!(l
        .cut(1, 2.9, 1.9, Verdict::new(true, true))
        .unwrap()
        .verified());
    let s = check(&l);
    assert_eq!(s["cloth_mg"], 11);
    assert_eq!(s["trim_mg"], 10);
    assert_eq!(s["yarn_left_mg"], 4_999_979);
    let mut history = l.life.history().clone();
    let Action::Transform { outputs, .. } = &mut history.events[0].action else {
        panic!()
    };
    outputs[0].components[0].quantity += 1;
    assert!(Lifecycle::replay(history).is_err());
}

#[test]
fn failed_short_and_overdrawn_passes_only_scrap_consumed_yarn() {
    for (feed, width, complete, scrap) in [
        (0., 392., false, 0),
        (1000., 392., false, 1_000_000),
        (4800., 392., true, 4_800_000),
        (5000., 400., true, 5_000_000),
        (5000., 0., true, 5_000_000),
        (5001., 392., true, 5_000_000),
    ] {
        let mut l = Ledger::new(recipe()).unwrap();
        assert!(!l
            .cut(1, feed, width, Verdict::new(complete, true))
            .unwrap()
            .verified());
        let s = check(&l);
        assert_eq!(s["scrap_mg"], scrap);
        assert_eq!(s["cloth_mg"], 0);
        assert_eq!(
            s["failure"],
            if feed > 5000. {
                "YARN_EXHAUSTED"
            } else {
                "UNQUALIFIED_CUT"
            }
        );
        assert!(l.wrap(2, 2000., 2000., Verdict::new(true, true)).is_err());
        assert!(l.cut(2, 5000., 392., Verdict::new(true, true)).is_err());
        assert_eq!(s, l.snapshot("loom"));
    }
}

#[test]
fn unqualified_wrap_preserves_partial_work_and_unused_packaging() {
    for (draw, applied, complete, waste) in [
        (0., 0., false, 0),
        (500., 0., false, 500),
        (1900., 1900., true, 0),
        (2200., 2000., true, 200),
        (2000., 2000., false, 0),
        (6100., 6100., true, 0),
    ] {
        let mut l = Ledger::new(recipe()).unwrap();
        assert!(l
            .cut(1, 5000., 392., Verdict::new(true, true))
            .unwrap()
            .verified());
        assert!(!l
            .wrap(2, draw, applied, Verdict::new(complete, true))
            .unwrap()
            .verified());
        let s = check(&l);
        assert_eq!(s["cloth_mg"], 4_900_000);
        assert_eq!(s["film_waste_mm"], waste);
        assert_eq!(
            s["failure"],
            if draw > 6000. {
                "FILM_EXHAUSTED"
            } else {
                "UNQUALIFIED_WRAP"
            }
        );
        let active = l.life.active();
        assert!(active.contains_key("tag") && active.contains_key("card"));
        assert_eq!(active.contains_key("work"), applied > 0.);
        assert_eq!(active.contains_key("web"), applied == 0.);
        assert_eq!(active.contains_key("tube"), applied == 0.);
        assert!(l.pack(3).is_err());
        assert_eq!(s, l.snapshot("loom"));
    }
}

#[test]
fn reject_invalid_inputs_without_advancing_inventory() {
    let mut l = Ledger::new(recipe()).unwrap();
    let initial = l.snapshot("loom");
    assert!(l.cut(0, 5000., 392., Verdict::new(true, true)).is_err());
    assert!(l.cut(1, f64::NAN, 392., Verdict::new(true, true)).is_err());
    assert!(l.cut(1, 5000., -1., Verdict::new(true, true)).is_err());
    assert!(l.ship(1).is_err());
    assert_eq!(l.snapshot("loom"), initial);
    assert!(l
        .cut(1, 5000., 392., Verdict::new(true, true))
        .unwrap()
        .verified());
    let cut = l.snapshot("loom");
    assert!(l.wrap(1, 2000., 2000., Verdict::new(true, true)).is_err());
    assert!(l.wrap(2, 2000., 2001., Verdict::new(true, true)).is_err());
    assert!(l.pack(2).is_err());
    assert_eq!(l.snapshot("loom"), cut);
    assert!(l
        .wrap(2, 2000., 1950., Verdict::new(true, true))
        .unwrap()
        .verified());
    assert!(l.load(3).is_err());
    assert!(l.ship(3).is_err());
}

#[test]
fn invalid_or_ambiguous_opening_manifest_is_rejected() {
    let changes: &[fn(&mut Recipe)] = &[
        |r| r.film.entity.components[0].unit = Unit::Mg,
        |r| r.core.entity.components[0].quantity = 2,
        |r| r.film.entity.components[0].quantity = 0,
        |r| r.yarn.entity.components[0].quantity = 1 << 53,
        |r| r.blank.at = r.dock.clone(),
        |r| r.label.source = r.core.source.clone(),
        |r| r.output.roll = r.pallet.entity.id.clone(),
        |r| r.min_film_efficiency_ppm = 1_000_001,
        |r| r.linear_density_mg_per_mm = 0,
    ];
    for change in changes {
        let mut r = recipe();
        change(&mut r);
        assert!(Ledger::new(r).is_err());
    }
}
