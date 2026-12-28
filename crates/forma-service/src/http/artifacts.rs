//! Verify immutable authored artifacts before scene publication; no CAD generation here.
use forma_core::{jobs::AssetResult, AssetReference, Error};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path};
fn invalid(message: &str) -> Error {
    Error::new("ARTIFACT_INVALID", "manifest", message)
}
fn read(root: &Path, relative: &str, limit: u64) -> Result<Vec<u8>, Error> {
    let mut path = root.to_path_buf();
    for component in Path::new(relative).components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err(invalid("Unsafe artifact path"));
        }
        path.push(component);
        if fs::symlink_metadata(&path)
            .map_err(|e| invalid(&e.to_string()))?
            .file_type()
            .is_symlink()
        {
            return Err(invalid("Artifact symlinks are unsupported"));
        }
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| invalid(&e.to_string()))?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| invalid(&e.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(invalid("Artifact exceeds size limit"));
    }
    Ok(bytes)
}
pub(crate) fn verify(root: &Path, result: &AssetResult) -> Result<AssetReference, Error> {
    verify_read(root, result, |_, _| {}).map(|(asset, _)| asset)
}
/// Return the exact bytes verified against the manifest, never a second unchecked read.
pub(super) fn read_artifact(
    root: &Path,
    result: &AssetResult,
    kind: &str,
) -> Result<Vec<u8>, Error> {
    let name = match kind {
        "tree" => "model.tree.json",
        "step" => "model.step",
        "preview" => "model.stl",
        "specification" => "specification.json",
        _ => return Err(invalid("Unsupported artifact kind")),
    };
    let mut output = None;
    verify_read(root, result, |path, bytes| {
        if path == name {
            output = Some(bytes);
        }
    })?;
    output.ok_or_else(|| invalid("Artifact unavailable"))
}

/// Only use captured bytes after the entire inventory and metadata have passed.
pub(crate) fn verify_read(
    root: &Path,
    result: &AssetResult,
    mut capture: impl FnMut(&str, Vec<u8>),
) -> Result<(AssetReference, Value), Error> {
    let id = &result.asset.asset_id;
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(invalid("Unsafe asset identity"));
    }
    let directory = format!("assets/{id}/v{}", result.asset.version);
    if result.manifest_path != format!("{directory}/manifest.json") {
        return Err(invalid("Manifest path and result identity disagree"));
    }
    let bytes = read(root, &result.manifest_path, 1024 * 1024)?;
    if format!("sha256:{:x}", Sha256::digest(&bytes)) != result.source_digest {
        return Err(invalid("Manifest digest mismatch"));
    }
    let manifest: Value = serde_json::from_slice(&bytes).map_err(|e| invalid(&e.to_string()))?;
    let native = manifest["schema_id"] == super::native::SCHEMA;
    if (!native && manifest["schema_id"] != "forma.authored-asset/1")
        || manifest["asset"] != serde_json::to_value(&result.asset).unwrap()
        || manifest["coordinates"]
            != serde_json::json!({"units":"mm","up_axis":"Z","handedness":"right"})
    {
        return Err(invalid(
            "Unsupported schema, coordinates or mismatched asset identity",
        ));
    }
    let geometry = &manifest["geometry"];
    if geometry["authoritative"] != "model.step"
        || geometry["preview"] != "model.stl"
        || geometry["feature_tree"] != "model.tree.json"
        || geometry["solid_count"].as_u64().unwrap_or(0) == 0
        || geometry["volume_mm3"].as_f64().unwrap_or(0.0) <= 0.0
    {
        return Err(invalid("Unsupported or empty geometry"));
    }
    let files = manifest["files"]
        .as_array()
        .ok_or_else(|| invalid("Missing file inventory"))?;
    let required: &[&str] = if native {
        super::native::validate_metadata(&manifest, result).map_err(|e| invalid(&e.to_string()))?;
        &[
            "specification.json",
            "model.step",
            "model.stl",
            "model.tree.json",
        ]
    } else {
        &[
            "specification.json",
            "model.py",
            "model.step",
            "model.stl",
            "model.tree.json",
        ]
    };
    if files.len() != required.len() {
        return Err(invalid("Unexpected artifact inventory"));
    }
    for &name in required {
        let matches: Vec<_> = files.iter().filter(|f| f["path"] == name).collect();
        if matches.len() != 1 {
            return Err(invalid("Missing or repeated artifact"));
        }
        let file = matches[0];
        let data = read(root, &format!("{directory}/{name}"), 32 * 1024 * 1024)?;
        if file["bytes"].as_u64() != Some(data.len() as u64)
            || file["sha256"].as_str() != Some(&format!("{:x}", Sha256::digest(&data)))
        {
            return Err(invalid("Artifact length or digest mismatch"));
        }
        if name == "model.step" && !data.starts_with(b"ISO-10303-21;") {
            return Err(invalid("Unsupported STEP encoding"));
        }
        if name == "model.stl" {
            if data.len() < 84 {
                return Err(invalid("Truncated binary STL"));
            }
            let triangles = u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize;
            if triangles == 0
                || triangles.checked_mul(50).and_then(|n| n.checked_add(84)) != Some(data.len())
            {
                return Err(invalid("Invalid binary STL triangle inventory"));
            }
            for triangle in data[84..].as_chunks::<50>().0 {
                for number in triangle[..48].as_chunks::<4>().0 {
                    if !f32::from_le_bytes(*number).is_finite() {
                        return Err(invalid("Non-finite STL geometry"));
                    }
                }
            }
        }
        capture(name, data);
    }
    let dimensions: [f64; 3] = serde_json::from_value(geometry["dimensions_xyz_mm"].clone())
        .map_err(|_| invalid("Missing dimensions"))?;
    if dimensions.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err(invalid("Invalid dimensions"));
    }
    let semantics: Option<forma_core::dependencies::Semantics> = manifest
        .get("semantics")
        .map(|value| {
            serde_json::from_value(value.clone())
                .map_err(|e| invalid(&format!("Invalid semantic metadata: {e}")))
        })
        .transpose()?;
    if let Some(s) = &semantics {
        s.validate()?;
    }
    Ok((
        AssetReference {
            color_rgb: None,
            semantics,
            id: id.clone(),
            filesystem_version: Some(result.asset.version),
            manifest_path: Some(result.manifest_path.clone()),
            source_digest: result.source_digest.clone(),
            project_revision: None,
            dimensions_xyz_m: [
                dimensions[0] / 1000.0,
                dimensions[2] / 1000.0,
                dimensions[1] / 1000.0,
            ],
        },
        manifest,
    ))
}
