//! Bind the trusted, prebuilt browser runtime to verified simulation data.
mod delivery;
mod preflight;
use super::live::{publish, read, validated_world};
use forma_core::html::{export_live_html, export_replay_html, MAX_RECORDING};
pub(super) use preflight::visible_geoms;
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
            return Err("destination: unsupported extension. Use an .html file.".into());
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
    // A prior manifest is a precondition, never a source of live state.
    // Compare the entire ordered world list, including non-initial handoffs.
    let (expected, args) = match args {
        [flag, path, tail @ ..] if flag == "--expect-manifest" => {
            let bytes = read(Path::new(path), 8 * 1024 * 1024)?;
            (Some(serde_json::from_slice::<Value>(&bytes)?), tail)
        }
        _ => (None, args),
    };
    let [source, kit, destination, variants @ ..] = args else {
        return Err("Usage: forma-service live html [--expect-manifest PREVIOUS.json] SAVE KIT OUTPUT.html [VARIANT_SAVE [--sequence NEXT ...]]".into());
    };
    let sequence = variants.get(1).is_some_and(|v| v == "--sequence");
    if variants.len() > 33 || (!sequence && variants.len() > 1) || !destination.ends_with(".html") {
        return Err("Expected OUTPUT.html, optional variant and optional --sequence tail".into());
    }
    let (runtime, assets) = read_kit(kit)?;
    let mut inputs =
        vec![validated_world(source, &runtime).map_err(|e| format!("worlds[0]: {e}"))?];
    let mut total = inputs[0].len();
    for (i, path) in variants.iter().enumerate() {
        if i != 1 {
            let bytes = validated_world(path, &runtime)
                .map_err(|e| format!("worlds[{}]: {e}", inputs.len()))?;
            total += bytes.len();
            if total > forma_core::archive::MAX_PACKAGE {
                return Err("worlds: sequence exceeds the package size limit. Split the sequence into smaller exports.".into());
            }
            inputs.push(bytes);
        }
    }
    let (html, manifest) = export_live_html(&runtime, &assets, &inputs, sequence)?;
    if expected.as_ref().is_some_and(|prior| prior != &manifest) {
        return Err("--expect-manifest: stale evidence for these inputs or runtime. Rebuild and verify the reference before reusing it.".into());
    }
    publish(Path::new(destination), html.as_bytes())?;
    println!("{manifest}");
    Ok(())
}

type Kit = (Value, BTreeMap<String, Vec<u8>>);

pub(super) fn read_kit(kit: &str) -> Result<Kit, Box<dyn Error>> {
    let kit = Path::new(kit);
    let metadata = read(&kit.join("runtime.json"), 65536).map_err(|_| {
        "runtime.json: missing or oversized metadata. Reinstall the pinned runtime kit."
    })?;
    let runtime: Value = serde_json::from_slice(&metadata)
        .map_err(|_| "runtime.json: invalid JSON. Reinstall the pinned runtime kit.")?;
    let mut assets = BTreeMap::new();
    for name in ["viewer", "worker", "forma", "mujoco", "notices"] {
        assets.insert(
            name.to_string(),
            read(&kit.join(format!("{name}.gz")), 32 * 1024 * 1024).map_err(|_| {
                format!(
                    "runtime.{name}: missing or oversized asset. Reinstall the pinned runtime kit."
                )
            })?,
        );
    }
    Ok((runtime, assets))
}
