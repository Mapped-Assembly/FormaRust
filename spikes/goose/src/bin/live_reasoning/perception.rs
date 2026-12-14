//! Decision-point views over explicit reads. Never used for action authorization.
use super::working_view::model_view;
use serde_json::{json, Value};

fn same_keys(a: &Value, b: &Value) -> bool {
    match (a.as_object(), b.as_object()) {
        (Some(a), Some(b)) => a.len() == b.len() && a.keys().all(|k| b.contains_key(k)),
        _ => false,
    }
}

fn same_except_revision(a: &Value, b: &Value) -> bool {
    same_keys(a, b)
        && a.as_object()
            .unwrap()
            .iter()
            .all(|(key, value)| key == "runtime_revision" || b.get(key) == Some(value))
}

/// A delta cannot span a change of scene, coordinate system, permissions or scope.
fn compatible(previous: &Value, current: &Value) -> bool {
    let a = &previous["observation"];
    let b = &current["observation"];
    let old = &a["identity"];
    let new = &b["identity"];
    let (Some(from), Some(to)) = (
        old["runtime_revision"].as_u64(),
        new["runtime_revision"].as_u64(),
    ) else {
        return false;
    };
    to >= from
        && (to != from || a == b)
        && old["epoch"].is_string()
        && old["configuration_sha256"].is_string()
        && old["scene_revision"].is_u64()
        && same_except_revision(old, new)
        && same_keys(previous, current)
        && current
            .as_object()
            .unwrap()
            .keys()
            .all(|k| k == "observation" || k == "capabilities")
        && same_except_revision(&previous["capabilities"], &current["capabilities"])
        && current["capabilities"]["actions"].is_array()
        && previous["capabilities"]["runtime_revision"] == from
        && current["capabilities"]["runtime_revision"] == to
        && ["scene_id", "version", "frame", "source", "capabilities"]
            .iter()
            .all(|&k| !a[k].is_null() && a[k] == b[k])
        && same_keys(a, b)
        && same_keys(&a["axes"], &b["axes"])
        && same_keys(&a["objects"], &b["objects"])
}

/// Start a fresh chain at least every eight reads. Use the actual last tool
/// observation as the base, never startup telemetry or an action receipt.
pub(super) fn project(
    previous: Option<&Value>,
    current: &Value,
    sequence: usize,
    full_snapshot: bool,
) -> Value {
    let mut view = model_view("observe", current.clone());
    view["perception"] = json!({"kind":"snapshot","sequence":sequence});
    if full_snapshot || sequence <= 1 || (sequence - 1) % 8 == 0 {
        return view;
    }
    let Some(base) = previous.filter(|p| compatible(p, current)) else {
        return view;
    };
    let before = &base["observation"];
    let mut delta = json!({"perception":{"kind":"delta","sequence":sequence,
        "base_sequence":sequence-1,"base_revision":before["identity"]["runtime_revision"]},
        "observation":{}});
    for (field, value) in view["observation"].as_object().unwrap() {
        let old = &before[field];
        if field == "objects" || field == "axes" {
            for (id, item) in value.as_object().unwrap() {
                if current["observation"][field][id] != old[id] {
                    delta["observation"][field][id] = item.clone();
                }
            }
        } else if matches!(
            field.as_str(),
            "identity"
                | "time_s"
                | "normal_force_n"
                | "zero_normal_forces_omitted"
                | "contact_pair_force_n"
                | "contact_pairs"
                | "grasp_hold"
                | "grasped_object"
                | "gripper_contact_force_n"
        ) || old != value
        {
            delta["observation"][field] = value.clone();
        }
    }
    if delta.to_string().len() < view.to_string().len() {
        delta
    } else {
        view
    }
}

/// Independent consumer for lossless reconstruction checks in unit and native tests.
#[cfg(test)]
pub(super) fn reconstruct(mut base: Value, mut packet: Value) -> Value {
    let header = packet
        .as_object_mut()
        .unwrap()
        .remove("perception")
        .unwrap();
    if header["kind"] == "snapshot" {
        return packet;
    }
    assert_eq!(header["kind"], "delta");
    assert_eq!(
        header["base_revision"],
        base["observation"]["identity"]["runtime_revision"]
    );
    for (key, value) in packet["observation"].as_object().unwrap() {
        if key == "objects" || key == "axes" {
            for (id, item) in value.as_object().unwrap() {
                base["observation"][key][id] = item.clone();
            }
        } else {
            base["observation"][key] = value.clone();
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({"capabilities":{"actions":[],"runtime_revision":1},"observation":{
            "identity":{"epoch":"e","configuration_sha256":"c","scene_revision":0,
                "runtime_revision":1},"scene_id":"a","frame":"world","source":"simulated",
            "version":1,"capabilities":{},"axes":{"jaw":{"position":1}},
            "objects":{"x":{"position":[1,2,3]},"y":{"position":[4,5,6]}},
            "normal_force_n":{"jaw":3},"contact_pairs":[["jaw","x"]],
            "contact_pair_force_n":[3],"grasp_hold":{"loss_latched":false}}})
    }

    #[test]
    fn release_clears_old_contacts_and_replaces_changed_objects() {
        let a = sample();
        let mut b = a.clone();
        b["capabilities"]["runtime_revision"] = json!(2);
        let o = &mut b["observation"];
        o["identity"]["runtime_revision"] = json!(2);
        o["normal_force_n"] = json!({"jaw":0,"unknown":null});
        o["contact_pairs"] = json!([]);
        o["contact_pair_force_n"] = json!([]);
        o["grasp_hold"] = Value::Null;
        o["objects"]["x"] = json!({"position":null});
        let d = project(Some(&a), &b, 2, false);
        assert_eq!(d["perception"]["kind"], "delta");
        assert!(d["observation"]["objects"].get("y").is_none());
        assert_eq!(
            reconstruct(model_view("observe", a), d),
            model_view("observe", b)
        );
    }

    #[test]
    fn scope_discontinuities_and_explicit_refresh_restart_the_chain() {
        let a = sample();
        for (path, value) in [
            ("/identity/epoch", json!("other")),
            ("/identity/scene_revision", json!(1)),
            ("/identity/configuration_sha256", json!("other")),
            ("/identity/runtime_revision", json!(0)),
            ("/identity/runtime_revision", Value::Null),
            ("/frame", json!("other")),
            ("/objects", json!({})),
            ("/axes", json!({})),
            ("/grasp_hold", Value::Null),
        ] {
            let mut b = a.clone();
            *b["observation"].pointer_mut(path).unwrap() = value;
            assert_eq!(
                project(Some(&a), &b, 2, false)["perception"]["kind"],
                "snapshot"
            );
        }
        let mut restricted = a.clone();
        restricted["capabilities"]["actions"] = json!([{"action_id":"move"}]);
        assert_eq!(
            project(Some(&a), &restricted, 2, false)["perception"]["kind"],
            "snapshot"
        );
        for (seq, force) in [(1, false), (2, true), (9, false)] {
            assert_eq!(
                project(Some(&a), &a, seq, force)["perception"]["kind"],
                "snapshot"
            );
        }
        let d = project(Some(&a), &a, 3, false);
        assert_eq!(d["perception"]["base_sequence"], 2);
        assert_eq!(
            d["observation"]["contact_pairs"],
            a["observation"]["contact_pairs"]
        );
    }
}
