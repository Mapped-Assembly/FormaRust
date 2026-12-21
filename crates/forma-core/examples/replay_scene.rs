//! Native reference for scripts/portability. Read the same JSON as the host probes.
use forma_core::{edit::Editor, oi, Scene};
use serde_json::{json, Value};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input: Value = serde_json::from_reader(std::io::stdin().lock())?;
    let commands = input["commands"].as_array().ok_or("missing commands")?;
    let id = commands[0]["scene_id"].as_str().ok_or("missing scene id")?;
    let mut editor = Editor::new(oi::import(&input["scene"].to_string(), id)?)?;
    let opening = serde_json::to_value(editor.scene())?;
    let mut steps = Vec::new();
    for command in commands {
        let mut result = match editor.apply(serde_json::from_value(command.clone())?) {
            Ok(receipt) => json!({"receipt": receipt}),
            Err(error) => json!({"error": error.code}),
        };
        result["state"] = serde_json::to_value(editor.scene())?;
        steps.push(result);
    }
    let reopened = Editor::new(Scene::from_json(&editor.scene().to_json()?)?)?;
    println!(
        "{}",
        json!({"opening": opening, "steps": steps, "reopened": reopened.scene()})
    );
    Ok(())
}
