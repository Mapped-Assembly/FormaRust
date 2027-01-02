//! Project only private, replay-derived journals. A public inventory command
//! with the same action name cannot establish physical evidence.
use crate::factory::inventory::Live;
use serde_json::{json, Value};

#[derive(Clone, Copy)]
pub(super) enum Controller {
    Transfer,
    Batch,
    Routing,
}

impl Controller {
    fn evidence(self, kind: &str) -> &'static str {
        match (self, kind) {
            (_, "reserve") => "reservation",
            (Self::Routing, "release") => "reservation_release",
            (Self::Transfer, "release") => "settled_at_source",
            (Self::Transfer | Self::Batch, "dispatch") => "settled_at_destination",
            (Self::Batch, "receive") => "settled_at_dock",
            (Self::Routing, "receive") => "verified_release",
            (Self::Routing, "store") => "verified_seat",
            (Self::Routing, "dispatch") => "verified_withdraw",
            (Self::Routing, "commit") => "verified_reset",
            _ => unreachable!("unexpected private inventory action {kind}"),
        }
    }

    pub(super) fn snapshot(self, inv: &Live) -> Value {
        let mut state = inv.state.clone();
        for row in state["receipts"].as_array_mut().unwrap() {
            let kind = row["command"]["action"]["kind"].as_str().unwrap();
            let evidence = self.evidence(kind);
            // Keep mode for older readers. It never establishes authority.
            if !matches!(self, Self::Routing) {
                row["mode"] = json!("mujoco");
            }
            row["engine"] = json!("mujoco");
            row["evidence"] = json!(evidence);
        }
        state
    }
}

/// Compare old archives at their original schema only when the entire
/// journal predates both fields. Never trust imported evidence or mix formats.
pub(super) fn match_legacy(replay: &mut Value, saved: &Value) {
    crate::factory::inventory::match_legacy_claims(replay, saved);
    if saved["receipts"].as_array().is_some_and(|rows| {
        rows.iter()
            .all(|r| r.get("engine").is_none() && r.get("evidence").is_none())
    }) {
        for row in replay["receipts"].as_array_mut().unwrap() {
            let fields = row.as_object_mut().unwrap();
            fields.remove("engine");
            fields.remove("evidence");
        }
    }
}

#[test]
fn release_depends_on_the_controller() {
    assert_eq!(
        Controller::Transfer.evidence("release"),
        "settled_at_source"
    );
    assert_eq!(
        Controller::Routing.evidence("release"),
        "reservation_release"
    );
}

#[test]
fn replay_rejects_mixed_partial_and_forged_receipts() {
    let row = json!({"engine":"mujoco","evidence":"reservation","revision":1});
    let old = json!({"revision":1});
    let modern = json!({"receipts":[row,row]});
    let legacy = json!({"receipts":[old,old]});
    let mut replay = modern.clone();
    match_legacy(&mut replay, &legacy);
    assert_eq!(replay, legacy);
    let mixed = json!({"receipts":[row,old]});
    let mut replay = modern.clone();
    match_legacy(&mut replay, &mixed);
    assert_ne!(replay, mixed);
    for changed in [
        json!({"revision":1,"engine":"other","evidence":"reservation"}),
        json!({"revision":1,"engine":"mujoco"}),
        json!({"revision":1,"evidence":"reservation"}),
        json!({"revision":1,"engine":"mujoco","evidence":"settled_at_source"}),
    ] {
        let saved = json!({"receipts":[changed,changed]});
        let mut replay = modern.clone();
        match_legacy(&mut replay, &saved);
        assert_ne!(replay, saved);
        let mixed = json!({"receipts":[row,changed]});
        let mut replay = modern.clone();
        match_legacy(&mut replay, &mixed);
        assert_ne!(replay, mixed);
    }
}
