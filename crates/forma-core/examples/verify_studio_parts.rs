//! Regenerate the browser catalog cases in native Rust and require identical exports.
//! Optionally supply directories with guided browser checkpoints for replay.
use forma_core::guided::studio::{catalog_checkpoint, StudioJob};
use std::{fs::read_to_string, path::PathBuf};

fn compare(dir: &std::path::Path, checkpoint: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut job = StudioJob::restore(checkpoint)?;
    let packed = job.next("native")?;
    for file in ["assembly.step", "model.xml"] {
        let native = packed["files"][file]
            .as_str()
            .ok_or("Missing generated file")?;
        let path = dir.join(file);
        if native != read_to_string(&path)? {
            return Err(format!("Native export differs from {}", path.display()).into());
        }
    }
    println!("{} matched STEP and MJCF", dir.display());
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(args.next().ok_or("Expected browser output directory")?);
    if root == std::path::Path::new("--guided-only") {
        let dir = PathBuf::from(args.next().ok_or("Expected guided output directory")?);
        return compare(&dir, &read_to_string(dir.join("checkpoint.json"))?);
    }
    let data: serde_json::Value =
        serde_json::from_str(include_str!("../src/guided/cad/catalog.json"))?;
    for (batch, scale) in [("standard", 1.), ("large", 1.5)] {
        for (i, r) in data.as_array().unwrap().iter().enumerate() {
            let name = r["name"].as_str().unwrap();
            let size: [f64; 3] = std::array::from_fn(|k| r["size"][k].as_f64().unwrap() * scale);
            let input = catalog_checkpoint(
                "native_parts",
                name,
                r["material"].as_str().unwrap(),
                size,
                r["bore"].as_f64().unwrap() * scale,
            )?;
            let dir = root
                .join(batch)
                .join(format!("{:02}-{}", i + 1, name.replace(' ', "-")));
            compare(&dir, &input)?;
        }
    }
    for dir in args.map(PathBuf::from) {
        compare(&dir, &read_to_string(dir.join("checkpoint.json"))?)?;
    }
    Ok(())
}
