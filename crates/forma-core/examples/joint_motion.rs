//! Read one Workbench document per line and emit solved joint models.
use forma_core::workbench::Design;
use serde_json::{json, Value};
use std::io::{self, BufRead};

fn main() -> Result<(), String> {
    for line in io::stdin().lock().lines() {
        let input: Value =
            serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let mut design = Design::default();
        design.edit(
            0,
            &json!({"op":"load","nodes":input["nodes"]}).to_string(),
            false,
        )?;
        println!("{}", design.joint_model()?);
    }
    Ok(())
}
