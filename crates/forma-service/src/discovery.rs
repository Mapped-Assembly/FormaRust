//! Native discovery and JSON-lines editor transport.
use forma_core::{
    capabilities::{apply_checked, Host},
    edit::Editor,
    oi, Scene,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};

fn host() -> Host {
    #[cfg(feature = "mujoco")]
    let version = super::physics::compatible_engine();
    #[cfg(not(feature = "mujoco"))]
    let version = None;
    Host::Native(version)
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Snapshot,
    Capabilities,
    Negotiate { input: String },
    Apply { input: String },
}

pub fn run(op: &str) -> Result<(), Box<dyn std::error::Error>> {
    let host = host();
    if op == "capabilities" {
        println!("{}", host.report(None));
        return Ok(());
    }
    let mut stdin = io::stdin().lock();
    if op == "negotiate" {
        let mut input = String::new();
        stdin.read_to_string(&mut input)?;
        println!("{}", host.negotiate(&input, None));
        return Ok(());
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Open {
        id: String,
        document: String,
    }
    let mut lines = stdin.lines();
    let Open { id, document } = serde_json::from_str(&lines.next().ok_or("Missing scene")??)?;
    let scene = if serde_json::from_str::<Value>(&document)?["format"] == "astra.scene" {
        oi::import(&document, &id)?
    } else {
        Scene::reopen(&document, &id)?
    };
    let mut editor = Editor::new(scene)?;
    let mut out = io::stdout().lock();
    for line in lines {
        let result = match serde_json::from_str(&line?) {
            Ok(Request::Snapshot) => json!(editor.scene()),
            Ok(Request::Capabilities) => host.report(Some(&editor)),
            Ok(Request::Negotiate { input }) => host.negotiate(&input, Some(&editor)),
            Ok(Request::Apply { input }) => apply_checked(&mut editor, &input),
            Err(e) => {
                json!({"ok":false,"error":{"code":"SCHEMA","path":"$","message":e.to_string(),"details":{"revision":editor.scene().revision}}})
            }
        };
        writeln!(out, "{result}")?;
        out.flush()?;
    }
    Ok(())
}
