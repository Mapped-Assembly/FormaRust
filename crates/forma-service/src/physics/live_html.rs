//! Bind the trusted, prebuilt browser runtime to verified simulation data.
use super::live::{publish, read, validated_world};
use forma_core::html::export_live_html;
use serde_json::Value;
use std::{collections::BTreeMap, error::Error, path::Path};

pub(super) fn export(args: &[String]) -> Result<(), Box<dyn Error>> {
    let [source, kit, destination, variants @ ..] = args else {
        return Err("Usage: forma-service live html SAVE KIT OUTPUT.html [VARIANT_SAVE [--sequence NEXT ...]]".into());
    };
    let sequence = variants.get(1).is_some_and(|v| v == "--sequence");
    if variants.len() > 33 || (!sequence && variants.len() > 1) || !destination.ends_with(".html") {
        return Err("Expected OUTPUT.html, optional variant and optional --sequence tail".into());
    }
    let kit = Path::new(kit);
    let runtime: Value = serde_json::from_slice(&read(&kit.join("runtime.json"), 65536)?)?;
    let mut assets = BTreeMap::new();
    for name in ["viewer", "worker", "forma", "mujoco", "notices"] {
        assets.insert(
            name.to_string(),
            read(&kit.join(format!("{name}.gz")), 32 * 1024 * 1024)?,
        );
    }
    let mut inputs = vec![validated_world(source)?];
    let mut total = inputs[0].len();
    for (i, path) in variants.iter().enumerate() {
        if i != 1 {
            let bytes = validated_world(path)?;
            total += bytes.len();
            if total > forma_core::archive::MAX_PACKAGE {
                return Err("Sequence exceeds the package size limit".into());
            }
            inputs.push(bytes);
        }
    }
    let (html, manifest) = export_live_html(&runtime, &assets, &inputs, sequence)?;
    publish(Path::new(destination), html.as_bytes())?;
    println!("{manifest}");
    Ok(())
}
