//! Shared bounded archive layer. Callers validate each payload profile separately.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

/// Maximum aggregate archive size.
pub const MAX_PACKAGE: usize = 256 * 1024 * 1024;
/// Maximum member size.
pub const MAX_FILE: usize = 32 * 1024 * 1024;
const MAX_FILES: usize = 2048;
type Result<T> = std::result::Result<T, String>;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    bytes: usize,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: String,
    files: BTreeMap<String, Entry>,
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
/// Check a portable archive path.
pub fn safe_path(name: &str) -> Result<()> {
    if name.is_empty()
        || !name.is_ascii()
        || name.len() > 512
        || name.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
    {
        return Err("Unsafe package path".into());
    }
    for part in name.split('/') {
        let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with(['.', ' '])
            || [
                "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
                "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8",
                "LPT9",
            ]
            .contains(&stem.as_str())
        {
            return Err("Unsafe or nonportable package path".into());
        }
    }
    Ok(())
}
/// Add one bounded, unique file.
pub fn add(files: &mut BTreeMap<String, Vec<u8>>, name: String, bytes: Vec<u8>) -> Result<()> {
    safe_path(&name)?;
    if files.keys().any(|k| k.eq_ignore_ascii_case(&name)) {
        return Err("Duplicate/case-colliding package path".into());
    }
    if files.len() >= MAX_FILES
        || bytes.len() > MAX_FILE
        || files.values().map(Vec::len).sum::<usize>() + bytes.len() > MAX_PACKAGE
    {
        return Err("Package exceeds resource limits".into());
    }
    files.insert(name, bytes);
    Ok(())
}

/// Write a versioned manifest and the supplied content-addressed inventory.
pub fn encode(files: BTreeMap<String, Vec<u8>>, schema: &str) -> Result<Vec<u8>> {
    for (name, data) in &files {
        safe_path(name)?;
        if name.eq_ignore_ascii_case("package.json") || data.len() > MAX_FILE {
            return Err("Invalid archive member".into());
        }
    }
    let manifest = Manifest {
        schema: schema.into(),
        files: files
            .iter()
            .map(|(n, b)| {
                (
                    n.clone(),
                    Entry {
                        bytes: b.len(),
                        sha256: digest(b),
                    },
                )
            })
            .collect(),
    };
    let manifest_bytes = serde_json::to_vec(&manifest).map_err(|e| e.to_string())?;
    if files.len() >= MAX_FILES
        || files.values().map(Vec::len).sum::<usize>() + manifest_bytes.len() > MAX_PACKAGE
    {
        return Err("Package inventory exceeds resource limits".into());
    }
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o644);
    writer
        .start_file("package.json", options)
        .map_err(|e| e.to_string())?;
    writer
        .write_all(&manifest_bytes)
        .map_err(|e| e.to_string())?;
    for (name, bytes) in files {
        writer
            .start_file(name, options)
            .map_err(|e| e.to_string())?;
        writer.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    let output = writer.finish().map_err(|e| e.to_string())?.into_inner();
    if output.len() > MAX_PACKAGE {
        return Err("Compressed package exceeds limit".into());
    }
    Ok(output)
}
/// Reject malformed ZIPs and unlisted, truncated, duplicate, unsafe, or changed members.
pub fn decode(bytes: &[u8], schema: &str) -> Result<BTreeMap<String, Vec<u8>>> {
    if bytes.len() > MAX_PACKAGE {
        return Err("Package exceeds 256 MiB".into());
    }
    // zip's name map collapses duplicate names. Check the raw central-directory count too.
    // This bounded v1 format deliberately excludes multi-disk and ZIP64 archives.
    let end = bytes
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or("Missing ZIP end record")?;
    if end + 22 > bytes.len() {
        return Err("Truncated ZIP end record".into());
    }
    let u16_at = |n| u16::from_le_bytes([bytes[end + n], bytes[end + n + 1]]) as usize;
    let u32_at = |n| u32::from_le_bytes(bytes[end + n..end + n + 4].try_into().unwrap()) as usize;
    if u16_at(4) != 0
        || u16_at(6) != 0
        || u16_at(8) != u16_at(10)
        || u16_at(10) > MAX_FILES
        || end + 22 + u16_at(20) != bytes.len()
        || u32_at(12).checked_add(u32_at(16)) != Some(end)
    {
        return Err("Unsupported or inconsistent ZIP directory".into());
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    if archive.len() != u16_at(10) {
        return Err("Duplicate ZIP member names".into());
    }
    if archive.len() > MAX_FILES + 1 {
        return Err("Too many package files".into());
    }
    let mut files = BTreeMap::new();
    for i in 0..archive.len() {
        let member = archive.by_index(i).map_err(|e| e.to_string())?;
        let mode = member.unix_mode().unwrap_or(0) & 0o170000;
        if member.is_dir() || (mode != 0 && mode != 0o100000) || member.size() > MAX_FILE as u64 {
            return Err("Invalid ZIP member type or size".into());
        }
        let name = member.name().to_owned();
        safe_path(&name)?;
        let mut data = Vec::new();
        member
            .take((MAX_FILE + 1) as u64)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        add(&mut files, name, data)?;
    }
    let manifest: Manifest = serde_json::from_slice(
        &files
            .remove("package.json")
            .ok_or("Missing package manifest")?,
    )
    .map_err(|e| e.to_string())?;
    if schema == "forma.scene-package/2" && manifest.schema == "forma.scene-package/1" {
        return Err("Design-only v1 archive. Use forma-service package import. A live checkpoint requires saved run state.".into());
    }
    if manifest.schema != schema || manifest.files.len() != files.len() {
        return Err("Unsupported package version or inventory mismatch".into());
    }
    for (path, entry) in manifest.files {
        let data = files.get(&path).ok_or("Missing package member")?;
        if data.len() != entry.bytes || digest(data) != entry.sha256 {
            return Err("Package member hash/length mismatch".into());
        }
    }
    Ok(files)
}
