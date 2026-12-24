//! Export editable STEP test fixtures without any external geometry kernel.
use forma_core::workbench::Design;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Pass an output directory")?,
    );
    fs::create_dir_all(&out)?;
    for name in ["blade", "loft", "sleeve", "torus"] {
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/surface177")
            .join(format!("{name}.json"));
        let data: Value = serde_json::from_str(&fs::read_to_string(file)?)?;
        let mut doc = Design::default();
        doc.edit(
            0,
            &json!({"op":"load","nodes":data["nodes"]}).to_string(),
            false,
        )?;
        fs::write(out.join(format!("{name}.step")), doc.step()?)?;
    }
    fs::create_dir_all(out.join("occt"))?;
    for name in ["blade", "loft", "sleeve", "torus", "patch", "circle"] {
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/surface177/occt")
            .join(format!("{name}.step"));
        let data: Value = serde_json::from_str(&Design::import_step(&fs::read_to_string(file)?)?)?;
        let mut doc = Design::default();
        doc.edit(
            0,
            &json!({"op":"load","nodes":data["nodes"]}).to_string(),
            false,
        )?;
        fs::write(out.join("occt").join(format!("{name}.step")), doc.step()?)?;
    }
    Ok(())
}
