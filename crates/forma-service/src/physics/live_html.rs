//! Bind the trusted, prebuilt browser runtime to verified simulation data.
use super::live::{publish, read, validated_world};
use base64::{engine::general_purpose::STANDARD, Engine};
use forma_core::html::checkpoint_manifest;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{error::Error, path::Path};

const TEMPLATE: &str = include_str!("live_html/viewer.html");

pub(super) fn export(args: &[String]) -> Result<(), Box<dyn Error>> {
    let [source, kit, destination, variants @ ..] = args else {
        return Err("Usage: forma-service live html SAVE KIT OUTPUT.html [VARIANT_SAVE]".into());
    };
    if variants.len() > 1 || !destination.ends_with(".html") {
        return Err("Expected OUTPUT.html and at most one variant checkpoint".into());
    }
    let kit = Path::new(kit);
    let runtime: Value = serde_json::from_slice(&read(&kit.join("runtime.json"), 65536)?)?;
    if runtime["schema"] != "forma.live-kit/1"
        || runtime["mujoco"] != "4.1.0"
        || runtime["version"] != env!("CARGO_PKG_VERSION")
        || runtime["revision"].as_str().is_none_or(str::is_empty)
    {
        return Err("runtime.json: install a matching FormaRust live kit with MuJoCo 4.1.0".into());
    }
    let mut assets = String::new();
    let mut embed = |id: &str, bytes: &[u8]| {
        assets.push_str(&format!(
            "<script type=\"application/octet-stream\" id=\"{id}\">{}</script>\n",
            STANDARD.encode(bytes)
        ));
    };
    for name in ["viewer", "worker", "forma", "mujoco", "notices"] {
        let bytes = read(&kit.join(format!("{name}.gz")), 32 * 1024 * 1024)?;
        if runtime["hashes"][name] != format!("{:x}", Sha256::digest(&bytes)) {
            return Err(format!("runtime.{name}: digest mismatch, reinstall the live kit").into());
        }
        embed(name, &bytes);
    }
    let mut worlds = Vec::new();
    for (index, path) in std::iter::once(source).chain(variants).enumerate() {
        let bytes = validated_world(path)?;
        let world = checkpoint_manifest(&bytes)?;
        if index == 1 {
            let base: &Value = &worlds[0];
            for key in ["world_id", "scene_id", "instance_id"] {
                if world["target"][key] != base["target"][key] {
                    return Err(
                        format!("variant.{key}: choose the same workcell and machine").into(),
                    );
                }
            }
        }
        embed(&format!("world-{index}"), &bytes);
        worlds.push(world);
    }
    let manifest = json!({"format":"forma.live-html/1","runtime":runtime,"worlds":worlds});
    embed("manifest", &serde_json::to_vec(&manifest)?);
    let html = TEMPLATE.replace("<!--payloads-->", &assets);
    publish(Path::new(destination), html.as_bytes())?;
    println!("{manifest}");
    Ok(())
}
