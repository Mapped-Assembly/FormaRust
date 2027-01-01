//! Physical evidence is independent of the scheduler's motion result.
use serde_json::{json, Value};

#[derive(Clone, Copy)]
pub(super) struct StageDecision {
    completed: bool,
    physical: bool,
}

impl StageDecision {
    pub(super) fn new(completed: bool, physical: bool) -> Self {
        Self {
            completed,
            physical,
        }
    }

    pub(super) fn require(self, condition: bool) -> Self {
        Self::new(self.completed, self.physical && condition)
    }

    pub(super) fn verified(self) -> bool {
        self.completed && self.physical
    }

    pub(super) fn record(self, mut row: Value) -> Value {
        row["motion"] = json!(if self.completed {
            "completed"
        } else {
            "timed_out"
        });
        row["physical_verified"] = json!(self.physical);
        row["verified"] = json!(self.verified());
        row
    }
}

/// Compare old archives against replay using their original trace schema.
/// Only batch used the physical result alone as its legacy verified flag.
pub(super) fn match_legacy_trace(replay: &mut Value, saved: &Value, key: &str) {
    if saved[key]["trace"].as_array().is_some_and(|rows| {
        rows.iter()
            .all(|row| row.get("physical_verified").is_none())
    }) {
        for row in replay[key]["trace"].as_array_mut().unwrap() {
            let fields = row.as_object_mut().unwrap();
            let physical = fields.remove("physical_verified").unwrap();
            if key == "batch" {
                fields.insert("verified".into(), physical);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verification_requires_both_results() {
        for (motion, physical, expected) in [
            (false, false, false),
            (false, true, false),
            (true, false, false),
            (true, true, true),
        ] {
            let row = StageDecision::new(motion, physical).record(json!({}));
            assert_eq!(
                row["motion"],
                if motion { "completed" } else { "timed_out" }
            );
            assert_eq!(row["physical_verified"], physical);
            assert_eq!(row["verified"], expected);
        }
    }

    #[test]
    fn legacy_batch_compares_physical_credit_only_for_uniform_old_traces() {
        let row = StageDecision::new(false, true).record(json!({"tick":42}));
        let replay = json!({"batch":{"trace":[row,row]}});
        let old = json!({"tick":42,"verified":true,"motion":"timed_out"});
        let saved = json!({"batch":{"trace":[old,old]}});
        let mut projected = replay.clone();
        match_legacy_trace(&mut projected, &saved, "batch");
        assert_eq!(projected, saved);
        for changed in [
            old,
            json!({"tick":42,"motion":"timed_out","physical_verified":false,"verified":false}),
        ] {
            let mixed = json!({"batch":{"trace":[row,changed]}});
            let mut current = replay.clone();
            match_legacy_trace(&mut current, &mixed, "batch");
            assert_ne!(current, mixed);
        }
    }
}
