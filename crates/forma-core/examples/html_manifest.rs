//! Build a live target manifest for an isolated staging directory.
use std::{collections::BTreeMap, fs, io, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (runtime, names): (serde_json::Value, Vec<String>) = serde_json::from_reader(io::stdin())?;
    let mut files = BTreeMap::new();
    for name in std::env::args().skip(1) {
        let path = Path::new(&name);
        if !path
            .components()
            .all(|p| matches!(p, std::path::Component::Normal(_)))
        {
            return Err("expected relative file".into());
        }
        let bytes = fs::read(path)?;
        files.insert(name, bytes);
    }
    println!(
        "{}",
        forma_core::html::live_manifest(&files, &runtime, &names)?
    );
    Ok(())
}
