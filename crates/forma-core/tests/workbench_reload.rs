//! Reopen accepted Workbench edits at the UTF-8 limit on native and WASM.
use forma_core::workbench::Design;
use serde_json::{json, Value};

const LIMIT: usize = 512_000;

fn command(nodes: &Value) -> String {
    json!({"op":"load","nodes":nodes}).to_string()
}

fn sized(nodes: &Value, bytes: usize) -> String {
    let mut tree = nodes.clone();
    tree[0]["name"] = json!("軸🚀");
    let padding = bytes - command(&tree).len();
    tree[0]["name"] = json!(format!("軸🚀{}", "x".repeat(padding)));
    let request = command(&tree);
    assert_eq!(request.len(), bytes);
    assert!(request.chars().count() < bytes);
    request
}

#[test]
fn reload_boundary_and_atomic_history() {
    let mut design = Design::default();
    let mut trace = vec![];
    // Replay the same requests through the generated web binding in CI.
    let mut run = |rev: u32, request: &str, accept: bool| {
        let result = design.edit(rev, request, false);
        let outcome = match result {
            Ok(reply) => {
                assert!(accept, "unexpected commit at revision {rev}");
                let v: Value = serde_json::from_str(&reply).unwrap();
                assert_eq!(v["revision"], rev + 1);
                json!({"revision":v["revision"],"nodes":v["nodes"],"undo":v["undo"],"redo":v["redo"]})
            }
            Err(message) => {
                assert!(!accept && message.contains("512000"), "{message}");
                json!({"error":message})
            }
        };
        trace.push(json!({"rev":rev,"request":request,"outcome":outcome}));
        outcome
    };
    let block = json!([
        {"id":1,"feature":{"kind":"rectangle","x":0,"y":0,"width":20,"height":12}},
        {"id":2,"feature":{"kind":"extrude","profile":1,"height":8}}
    ]);
    let nodes = run(0, &command(&block), true)["nodes"].take();
    let below = sized(&nodes, LIMIT - 1);
    let exact = sized(&nodes, LIMIT);
    let above = sized(&nodes, LIMIT + 1);
    let prior = run(1, &below, true);
    let full = run(2, &exact, true);
    assert!(command(&full["nodes"]) == exact);
    let reopened = Design::default().edit(0, &exact, false).unwrap();
    assert!(serde_json::from_str::<Value>(&reopened).unwrap()["nodes"] == full["nodes"]);
    run(3, &above, false);
    // Tiny individual commands can push the whole design past the limit,
    // including the drag path that commits without rebuilding the full scene.
    run(
        3,
        r#"{"op":"add","node":{"id":3,"feature":{"kind":"circle","x":0,"y":0,"radius":5}}}"#,
        false,
    );
    run(
        3,
        r#"{"op":"move","id":2,"x":10,"y":0,"incremental":true,"rigid":true}"#,
        false,
    );
    let undone = run(3, r#"{"op":"undo"}"#, true);
    assert!(undone["nodes"] == prior["nodes"] && undone["redo"] == true);
    run(4, &above, false);
    assert!(run(4, r#"{"op":"redo"}"#, true)["nodes"] == full["nodes"]);

    // Browser numeric spelling can exceed the wire size of the canonical tree.
    let mut tiny = nodes.clone();
    tiny[0]["feature"]["x"] = json!(1e-6);
    let expanded = sized(&tiny, LIMIT).replace("1e-6", "0.000001");
    assert!(expanded.len() > LIMIT);
    assert_eq!(command(&run(5, &expanded, true)["nodes"]).len(), LIMIT);

    // The source fits exactly. Binding the chosen edge adds an edge_ref
    // during rebuild and must not let an oversized tree enter the history.
    let mut fillet = nodes;
    fillet.as_array_mut().unwrap().push(json!({
        "id":3, "feature":{"kind":"fillet","body":2,"corner":1,"radius":1.0},
        "pose":tiny[1]["pose"]
    }));
    run(6, &sized(&fillet, LIMIT), false);
    let bound = run(6, &command(&fillet), true);
    assert!(bound["nodes"][2]["feature"]["edge_ref"].is_string());

    if let Some(path) = std::env::var_os("WORKBENCH_RELOAD_TRACE") {
        std::fs::write(path, serde_json::to_vec(&trace).unwrap()).unwrap();
    }
}
