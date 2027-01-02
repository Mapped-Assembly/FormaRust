//! Additive host discovery. A preflight never executes an operation or grants authority.
use crate::{
    edit::{Command, Editor},
    execution::Execution,
    Error, SCHEMA_VERSION,
};
use serde::Deserialize;
use serde_json::{json, Value};

/// Boundaries selected by the host, never by the request.
#[derive(Clone, Copy)]
pub enum Host {
    /// Service binary and its linked engine version.
    Native(Option<&'static str>),
    /// Standalone scene binding, before an engine is attached.
    Wasm,
    /// Stateless, two-operation binding.
    Advisory,
    /// HTTP service with optional durable publication.
    Http(bool),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Probe {
    schema_id: String,
    operation: String,
    expected_epoch: Option<String>,
    expected_revision: Option<u64>,
}

fn operation(kind: &str, unavailable: Option<&str>) -> Value {
    json!({"kind":kind,"available":unavailable.is_none(),"reason":unavailable})
}

impl Host {
    /// Include the editor's actual restrictions, without expanding them into host defaults.
    pub fn report(self, editor: Option<&Editor>) -> Value {
        let profile = match self {
            Self::Native(None) => "native",
            Self::Native(Some(_)) => "native-mujoco",
            Self::Wasm => "wasm",
            Self::Advisory => "advisory",
            Self::Http(_) => "http",
        };
        let mut ops = json!({});
        if !matches!(self, Self::Wasm) {
            ops["evaluateEco"] = operation("local", None);
        }
        if matches!(self, Self::Native(_) | Self::Advisory) {
            ops["planProduction"] = operation("local", None);
        }
        if matches!(self, Self::Native(_) | Self::Wasm) {
            ops["factory"] = operation("virtual_execution", None);
            ops["inventory"] = operation("virtual_execution", None);
            // The native live CLI ships in the execution-enabled service.
            // Offline studies need only the core WASM module.
            ops["eco.retention"] = operation(
                "virtual_execution",
                matches!(self, Self::Native(None)).then_some("ADAPTER_UNAVAILABLE"),
            );
            let engine = match self {
                Self::Native(version) => version,
                _ => None,
            };
            if engine.is_some() {
                ops["physics.electromechanical"] = operation("measured_physics", None);
            }
            ops["physics.interactive"] = operation(
                "measured_physics",
                engine.is_none().then_some("ADAPTER_UNAVAILABLE"),
            );
            ops["physics.interactive"]["adapter"] = json!({"name":"mujoco","version":engine});
        }
        let scene = editor.map(|e| e.capabilities());
        if !matches!(self, Self::Advisory) {
            ops["scene.apply"] = operation(
                "local",
                scene
                    .as_ref()
                    .filter(|c| !c.edits_enabled)
                    .map(|_| "SIMULATION_ACTIVE"),
            );
            ops["asset.publish"] = operation(
                "connected",
                match self {
                    Self::Http(true) => None,
                    Self::Http(false) => Some("ADAPTER_UNAVAILABLE"),
                    _ => Some("SERVICE_DISCONNECTED"),
                },
            );
        }
        let mut report = json!({"schema_id":"forma.host-capabilities/1","protocol_version":"1",
            "profile":profile,"version":env!("CARGO_PKG_VERSION"),"operations":ops});
        if let Some(editor) = editor {
            report["scene"] = json!({"id":editor.scene().id,"revision":editor.scene().revision,"capabilities":scene});
        }
        report
    }

    /// Preflight against the same report returned by discovery.
    pub fn negotiate(self, input: &str, editor: Option<&Editor>) -> Value {
        negotiate(input, &self.report(editor))
    }
}

/// Discover only actions actually granted to this live session.
pub fn runtime_report(execution: &Execution) -> Result<Value, Error> {
    Ok(
        json!({"schema_id":"forma.host-capabilities/1","protocol_version":"1","profile":"interactive",
        "version":env!("CARGO_PKG_VERSION"),"runtime":execution.interactive_capabilities()?,
        "operations":{"runtime.dispatch":operation("virtual_execution",None)}}),
    )
}

/// Check a probe against a host-owned snapshot, without dispatching.
pub fn negotiate(input: &str, report: &Value) -> Value {
    let probe: Probe = match serde_json::from_str(input) {
        Ok(p) => p,
        Err(e) => {
            return failure(
                Error::new("SCHEMA", "$", &e.to_string()),
                json!({"expected":"forma.capability-request/1"}),
            )
        }
    };
    let op = &report["operations"][&probe.operation];
    let runtime = &report["runtime"];
    let revision = if runtime.is_null() {
        &report["scene"]["revision"]
    } else {
        &runtime["runtime_revision"]
    };
    let error = if probe.schema_id != "forma.capability-request/1" {
        Error::new("SCHEMA", "schema_id", "Expected forma.capability-request/1")
    } else if op.is_null() {
        Error::new(
            "UNSUPPORTED_OPERATION",
            "operation",
            "Operation absent from this profile",
        )
    } else if let Some(code) = op["reason"].as_str() {
        Error::new(code, "operation", "Operation unavailable on this host")
    } else if probe
        .expected_epoch
        .as_deref()
        .is_some_and(|v| Some(v) != runtime["epoch"].as_str())
    {
        Error::new("STALE_EPOCH", "expected_epoch", "Runtime epoch mismatch")
    } else if probe
        .expected_revision
        .is_some_and(|v| Some(v) != revision.as_u64())
    {
        Error::new(
            "REVISION_CONFLICT",
            "expected_revision",
            "Revision mismatch",
        )
    } else {
        return json!({"ok":true,"operation":probe.operation,"capability":op});
    };
    failure(
        error,
        json!({"profile":report["profile"],"operation":probe.operation,
        "adapter":op["adapter"],"epoch":runtime["epoch"],"revision":revision}),
    )
}

fn failure(mut error: Error, context: Value) -> Value {
    error.details.get_or_insert_with(|| Box::new(context));
    json!({"ok":false,"error":error})
}

/// Preserve the editor's exact retry ordering, including retries after revision changes.
pub fn apply_checked(editor: &mut Editor, input: &str) -> Value {
    match Command::from_json(input).and_then(|cmd| editor.apply(cmd)) {
        Ok(receipt) => json!({"ok":true,"receipt":receipt}),
        Err(e) => failure(
            e,
            json!({"scene_id":editor.scene().id,"revision":editor.scene().revision,"schema_version":SCHEMA_VERSION}),
        ),
    }
}
