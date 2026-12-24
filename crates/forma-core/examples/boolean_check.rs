//! Validate an editable design and write the resulting STEP, without a service.
use forma_core::workbench::Design;
use std::io::{self, Read};
fn main() -> Result<(), String> {
    let mut input = String::new();
    io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| e.to_string())?;
    let mut doc = Design::default();
    let result = doc.edit(0, &input, false)?;
    let state: serde_json::Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
    let body = &state["scene"]["bodies"][0];
    eprintln!("{}", body["boolean_result"]);
    print!("{}", doc.step()?);
    Ok(())
}
