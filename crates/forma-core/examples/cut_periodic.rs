//! Replay the same editable designs as scripts/continuity/check.mjs.
use forma_core::workbench::Design;
use serde_json::{json, Value};
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(env::args_os().nth(1).ok_or("Pass a fixture directory")?);
    let mut count = 0;
    for file in fs::read_dir(&dir)? {
        let file = file?;
        let path = file.path();
        let Some(name) = path
            .file_name()
            .and_then(|p| p.to_str())
            .and_then(|p| p.strip_suffix(".forma.json"))
        else {
            continue;
        };
        println!("{name}");
        let raw: Value = serde_json::from_slice(&fs::read(path.as_path())?)?;
        let owner = raw["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n.get("finish").is_some())
            .unwrap()["id"]
            .as_u64()
            .unwrap();
        let mut doc = Design::default();
        doc.edit(
            0,
            &json!({"op":"load","nodes":raw["nodes"]}).to_string(),
            false,
        )?;
        let glb = doc.finish_glb(owner as u32, "grain", 192, 3 * 1024 * 1024)?;
        fs::write(dir.join(format!("{name}.native.glb")), glb)?;
        fs::write(dir.join(format!("{name}.native.step")), doc.step()?)?;
        count += 1;
    }
    assert!(count > 0);
    Ok(())
}
