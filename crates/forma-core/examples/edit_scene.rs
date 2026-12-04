//! Reproducible import -> commands -> validated final snapshot demonstration.
use forma_core::{
    edit::{Command, Editor},
    oi,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scene = oi::import(
        include_str!("../../../fixtures/room-table.oi.json"),
        "room-table",
    )?;
    let mut editor = Editor::new(scene)?;
    let commands: Vec<Command> =
        serde_json::from_str(include_str!("../../../fixtures/edit-commands.json"))?;
    for command in commands {
        eprintln!("{}", serde_json::to_string(&editor.apply(command)?)?);
    }
    println!("{}", editor.scene().to_json()?);
    Ok(())
}
