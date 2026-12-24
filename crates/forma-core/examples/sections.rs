//! Replay the cross-kernel fixtures and retain independent native STEP files.
use forma_core::workbench::Design;
use serde_json::{json, Value};
use std::{env, fs, path::PathBuf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = PathBuf::from(env::args_os().nth(1).ok_or("Supply the output directory")?);
    fs::create_dir_all(&output)?;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sections");
    for name in ["boss", "void", "corners", "tilted"] {
        let raw: Value = serde_json::from_slice(&fs::read(root.join(format!("{name}.json")))?)?;
        let mut doc = Design::default();
        println!("{name}");
        let result = doc.edit(
            0,
            &json!({"op":"load","nodes":raw["nodes"]}).to_string(),
            false,
        )?;
        let scene: Value = serde_json::from_str(&result)?;
        let body = &scene["scene"]["bodies"][0];
        println!("{} {}", body["boolean_result"], body["recovered_supports"]);
        fs::write(output.join(format!("{name}.native.step")), doc.step()?)?;
        fs::write(output.join(format!("{name}.native.json")), result)?;
    }
    Ok(())
}
