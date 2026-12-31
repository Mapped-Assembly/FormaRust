//! Explicit mode contracts, independent of viewer-specific legacy mode names.
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub(super) const WORKCELL: &[&str] = &[
    "WebAssembly",
    "Worker",
    "WebGL2",
    "DecompressionStream",
    "SubtleCrypto",
    "ES modules",
    "blob URLs",
    "ResizeObserver",
];

// A zero version means unavailable. Only enabled modes carry prerequisites
// and evidence sources. None of the supported simulations samples a random seed.
fn describe(entries: &[(&str, &[&str], &str)], checkpoint: Value) -> Value {
    let mut modes = json!({"live":0,"agent":0,"recorded_replay":0});
    let mut requires = json!({});
    let mut provenance = json!({});
    for &(mode, features, source) in entries {
        modes[mode] = json!(1);
        requires[mode] = json!(features);
        provenance[mode] = json!(source);
    }
    json!({
        "schema":"forma.html-capabilities/1","modes":modes,
        "requires":requires,"provenance":provenance,
        "seed":{"applicable":false,"value":null},
        "checkpoint":checkpoint,"network_required":false,"model_required":false
    })
}

pub(super) fn task() -> Value {
    describe(
        &[(
            "live",
            &[
                "WebAssembly",
                "ES modules",
                "blob URLs",
                "SubtleCrypto",
                "Canvas2D",
            ],
            "simulated",
        )],
        json!({"format":"forma.portable-job/1","profiles":["forma.execution.dwell/2"],
            "mujoco":"4.1.0","condition":"matching single-machine dwell capture"}),
    )
}

pub(super) fn recording() -> Value {
    describe(
        &[(
            "recorded_replay",
            &["ES modules", "SubtleCrypto", "Canvas2D", "ResizeObserver"],
            "committed_recording",
        )],
        Value::Null,
    )
}

pub(super) fn workcell(worlds: &[Value], sequence: bool) -> Value {
    let profiles: BTreeSet<_> = worlds
        .iter()
        .map(|w| &w["profile"])
        .filter_map(Value::as_str)
        .collect();
    let mut modes = vec![("live", WORKCELL, "simulated")];
    // This viewer creates its replay only after a local policy run. A resumed
    // checkpoint alone cannot create a new agent session or a recorded trace.
    if worlds.iter().any(|world| world["agent_eligible"] == true) {
        modes.push(("agent", WORKCELL, "simulated_local_policy"));
        modes.push(("recorded_replay", WORKCELL, "session_recording"));
    }
    let mut checkpoint =
        json!({"format":"forma.scene-package/2","profiles":profiles,"explicit_resume":true});
    if profiles.contains("eco-retention/1") {
        checkpoint["eco"] = json!("EcoIR");
        checkpoint["condition"] = json!("matching study, pinned scene and cover scenarios");
    } else {
        checkpoint["mujoco"] = json!("4.1.0");
        checkpoint["condition"] = json!("matching machine, configuration and action");
    }
    let mut value = describe(&modes, checkpoint);
    if sequence {
        value["provenance"]["staging"] = json!("scripted");
    }
    value
}

/// Describe a pair of paused transfer forks with independent native recordings.
/// Both renderers can fall back to Canvas2D. Replay needs no solver or worker.
pub fn delivery_capabilities() -> Value {
    let replay: &[&str] = &[
        "ES modules",
        "blob URLs",
        "DecompressionStream",
        "SubtleCrypto",
        "Canvas2D",
        "ResizeObserver",
    ];
    let mut live = replay.to_vec();
    live.extend(["Worker", "WebAssembly"]);
    describe(
        &[
            ("live", &live, "simulated"),
            ("recorded_replay", replay, "native_recording"),
        ],
        json!({"format":"forma.scene-package/2","profiles":["interactive-transfer/1"],
            "mujoco":"4.1.0","condition":"direct forks of the supplied paused transfer",
            "explicit_resume":true}),
    )
}
