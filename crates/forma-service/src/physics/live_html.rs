//! Bind the trusted, prebuilt browser runtime to verified simulation data.
mod delivery;
use super::live::{publish, read, validated_world};
use forma_core::html::{export_live_html, export_replay_html, MAX_RECORDING};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, error::Error, path::Path};

pub(super) fn export(args: &[String]) -> Result<(), Box<dyn Error>> {
    if args.first().is_some_and(|arg| arg == "--delivery") {
        return delivery::export(&args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "--replay") {
        let [_, source, expected, destination] = args else {
            return Err(
                "Usage: forma-service live html --replay RECORD.json SHA256 OUTPUT.html".into(),
            );
        };
        if !destination.ends_with(".html") {
            return Err("Expected an HTML destination".into());
        }
        let bytes = read(Path::new(source), MAX_RECORDING)?;
        let mut binary = std::fs::File::open(std::env::current_exe()?)?;
        let mut hasher = Sha256::new();
        std::io::copy(&mut binary, &mut hasher)?;
        let digest = format!("{:x}", hasher.finalize());
        let (html, manifest) = export_replay_html(&bytes, expected, &digest)?;
        publish(Path::new(destination), html.as_bytes())?;
        println!("{manifest}");
        return Ok(());
    }
    let [source, kit, destination, variants @ ..] = args else {
        return Err("Usage: forma-service live html SAVE KIT OUTPUT.html [VARIANT_SAVE [--sequence NEXT ...]]".into());
    };
    let sequence = variants.get(1).is_some_and(|v| v == "--sequence");
    if variants.len() > 33 || (!sequence && variants.len() > 1) || !destination.ends_with(".html") {
        return Err("Expected OUTPUT.html, optional variant and optional --sequence tail".into());
    }
    let (runtime, assets) = read_kit(kit)?;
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

type Kit = (Value, BTreeMap<String, Vec<u8>>);

fn read_kit(kit: &str) -> Result<Kit, Box<dyn Error>> {
    let kit = Path::new(kit);
    let runtime: Value = serde_json::from_slice(&read(&kit.join("runtime.json"), 65536)?)?;
    let mut assets = BTreeMap::new();
    for name in ["viewer", "worker", "forma", "mujoco", "notices"] {
        assets.insert(
            name.to_string(),
            read(&kit.join(format!("{name}.gz")), 32 * 1024 * 1024)?,
        );
    }
    Ok((runtime, assets))
}
