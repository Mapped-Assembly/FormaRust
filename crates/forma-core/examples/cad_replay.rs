//! Independently reopen a staged authoring tree through the public Workbench API.
use forma_core::workbench::Design;
use std::fs;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut design = Design::default();
    design.edit(0, &fs::read_to_string("model.tree.json")?, false)?;
    let step = design.step()?;
    if step != fs::read_to_string("model.step")? {
        return Err("Reopened feature tree differs from staged STEP".into());
    }
    // An invalid replacement must leave the previously accepted design intact.
    if design
        .edit(1, r#"{"op":"load","nodes":[{"id":1,"feature":{"kind":"extrude","profile":99,"height":5}}]}"#, false)
        .is_ok()
        || design.step()? != step
    {
        return Err("Invalid replacement was not atomic".into());
    }
    Ok(())
}
