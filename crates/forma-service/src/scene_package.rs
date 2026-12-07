//! Portable, bounded native scene packages. Never execute bundled source or resolve latest assets.
use forma_core::{
    jobs::{AssetResult, AssetVersion},
    Scene,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{Cursor, Read, Write},
    path::Path,
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

pub const MAX_PACKAGE: usize = 256 * 1024 * 1024;
const MAX_FILE: usize = 32 * 1024 * 1024;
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
/// Validated package contents; scene bytes and all ancillary documents remain unchanged.
pub struct Package {
    pub scene: Scene,
    pub files: BTreeMap<String, Vec<u8>>,
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn safe_path(name: &str) -> Result<()> {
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
/// Read a regular file beneath a trusted root without following package-controlled symlinks.
fn read_file(root: &Path, relative: &str) -> Result<Vec<u8>> {
    safe_path(relative)?;
    let mut path = root.to_path_buf();
    for part in relative.split('/') {
        path.push(part);
        if fs::symlink_metadata(&path)
            .map_err(|e| e.to_string())?
            .file_type()
            .is_symlink()
        {
            return Err("Symlinks are not portable artifacts".into());
        }
    }
    if !path.is_file() {
        return Err("Expected a regular file".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take((MAX_FILE + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_FILE {
        return Err("Package file exceeds 32 MiB".into());
    }
    Ok(bytes)
}
fn add(files: &mut BTreeMap<String, Vec<u8>>, name: String, bytes: Vec<u8>) -> Result<()> {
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
fn documents(root: &Path, relative: &str, files: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    let dir = root.join(relative);
    if fs::symlink_metadata(&dir)
        .map_err(|e| e.to_string())?
        .file_type()
        .is_symlink()
    {
        return Err("Manufacturing directory symlink unsupported".into());
    }
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "Non-UTF8 document path")?;
        let rel = if relative.is_empty() {
            name
        } else {
            format!("{relative}/{name}")
        };
        safe_path(&rel)?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            documents(root, &rel, files)?;
        } else if kind.is_file() {
            add(
                files,
                format!("manufacturing/{rel}"),
                read_file(root, &rel)?,
            )?;
        } else {
            return Err("Only regular manufacturing files are supported".into());
        }
    }
    Ok(())
}
/// Export exactly the scene's registered versions, with an explicitly selected document directory.
pub fn export(
    scene_bytes: Vec<u8>,
    asset_root: &Path,
    manufacturing: Option<&Path>,
) -> Result<Vec<u8>> {
    let scene = Scene::from_json(std::str::from_utf8(&scene_bytes).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mut files = BTreeMap::new();
    add(&mut files, "scene.json".into(), scene_bytes)?;
    for asset in &scene.assets {
        if let Some(version) = asset.filesystem_version {
            let result = AssetResult {
                asset: AssetVersion {
                    asset_id: asset.id.clone(),
                    version,
                },
                manifest_path: asset
                    .manifest_path
                    .clone()
                    .ok_or("Missing pinned manifest")?,
                source_digest: asset.source_digest.clone(),
            };
            crate::http::artifacts::verify(asset_root, &result).map_err(|e| e.to_string())?;
            let bytes = read_file(asset_root, &result.manifest_path)?;
            let manifest: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let parent = result
                .manifest_path
                .rsplit_once('/')
                .ok_or("Invalid manifest path")?
                .0;
            for record in manifest["files"]
                .as_array()
                .ok_or("Missing asset inventory")?
            {
                let name = record["path"].as_str().ok_or("Invalid asset inventory")?;
                let path = format!("{parent}/{name}");
                add(
                    &mut files,
                    format!("artifacts/{path}"),
                    read_file(asset_root, &path)?,
                )?;
            }
            add(
                &mut files,
                format!("artifacts/{}", result.manifest_path),
                bytes,
            )?;
        } else {
            return Err("Native packages require filesystem-pinned assets; portable OI imports must be published first".into());
        }
    }
    if let Some(root) = manufacturing {
        documents(root, "", &mut files)?;
    }
    // Reverify captured bytes, not a second mutable source read.
    validate(files.clone())?;
    let manifest = Manifest {
        schema: "forma.scene-package/1".into(),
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
pub fn decode(bytes: &[u8]) -> Result<Package> {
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
    if manifest.schema != "forma.scene-package/1" || manifest.files.len() != files.len() {
        return Err("Unsupported package version or inventory mismatch".into());
    }
    for (path, entry) in manifest.files {
        let data = files.get(&path).ok_or("Missing package member")?;
        if data.len() != entry.bytes || digest(data) != entry.sha256 {
            return Err("Package member hash/length mismatch".into());
        }
    }
    validate(files)
}
fn validate(files: BTreeMap<String, Vec<u8>>) -> Result<Package> {
    if files.get("scene.json").ok_or("Missing scene")?.len() > 8 * 1024 * 1024 {
        return Err("Scene exceeds 8 MiB".into());
    }
    let scene = Scene::from_json(
        std::str::from_utf8(files.get("scene.json").ok_or("Missing scene")?)
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if scene.assets.len() > 128 || scene.instances.len() + scene.regions.len() > 4096 {
        return Err("Scene exceeds service limits".into());
    }
    // Use the same native artifact verifier as publication and viewport loading.
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    for (path, data) in &files {
        if let Some(relative) = path.strip_prefix("artifacts/") {
            write_file(temp.path(), relative, data)?;
        } else if path != "scene.json" && !path.starts_with("manufacturing/") {
            return Err("Unknown package member namespace".into());
        }
    }
    let mut expected = HashSet::new();
    for asset in &scene.assets {
        let result = AssetResult {
            asset: AssetVersion {
                asset_id: asset.id.clone(),
                version: asset
                    .filesystem_version
                    .ok_or("Unpinned asset in native package")?,
            },
            manifest_path: asset.manifest_path.clone().ok_or("Missing manifest")?,
            source_digest: asset.source_digest.clone(),
        };
        let verified =
            crate::http::artifacts::verify(temp.path(), &result).map_err(|e| e.to_string())?;
        if verified.dimensions_xyz_m != asset.dimensions_xyz_m
            || verified.semantics != asset.semantics
        {
            return Err("Scene and artifact metadata disagree".into());
        }
        expected.insert(format!("artifacts/{}", result.manifest_path));
        let path = temp.path().join(&result.manifest_path);
        let m: serde_json::Value =
            serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        let parent = result.manifest_path.rsplit_once('/').unwrap().0;
        for f in m["files"].as_array().ok_or("Missing asset inventory")? {
            expected.insert(format!(
                "artifacts/{parent}/{}",
                f["path"].as_str().ok_or("Invalid artifact path")?
            ));
        }
    }
    if files
        .keys()
        .any(|p| p.starts_with("artifacts/") && !expected.contains(p))
    {
        return Err("Unregistered artifact in package".into());
    }
    Ok(Package { scene, files })
}
fn write_file(root: &Path, relative: &str, data: &[u8]) -> Result<()> {
    safe_path(relative)?;
    let path = root.join(relative);
    fs::create_dir_all(path.parent().ok_or("Missing parent")?).map_err(|e| e.to_string())?;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    f.write_all(data).map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())
}
/// Stable, filesystem-safe directory for scene-specific manufacturing attachments.
pub fn scene_key(id: &str) -> String {
    id.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}
impl Package {
    /// Write validated payload into a new empty staging directory, preserving all artifact bytes.
    pub fn materialize(&self, root: &Path) -> Result<()> {
        let key = scene_key(&self.scene.id);
        for (name, data) in &self.files {
            let dest = if name == "scene.json" {
                format!(".forma/scenes/{key}.json")
            } else if let Some(p) = name.strip_prefix("artifacts/") {
                format!("forma-workspace/{p}")
            } else {
                format!(
                    "forma-workspace/scene-data/{key}/{}",
                    name.strip_prefix("manufacturing/")
                        .ok_or("Unknown namespace")?
                )
            };
            write_file(root, &dest, data)?;
        }
        Ok(())
    }
}
/// Native CLI import commits one new directory; existing workspaces are never merged or overwritten.
pub fn cli(args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        Some("export") if args.len()==4 || args.len()==5 => {
            // export <scene.json> <asset-root> <output.forma.zip> [manufacturing-dir]
            let source=Path::new(&args[1]);let root=source.parent().unwrap_or(Path::new("."));
            let scene=read_file(root,source.file_name().and_then(|n|n.to_str()).ok_or("Invalid scene path")?)?;
            let parsed=Scene::from_json(std::str::from_utf8(&scene).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            let attached=Path::new(&args[2]).join("scene-data").join(scene_key(&parsed.id));
            let documents=match args.get(4).filter(|s|s.as_str()!="-") {
                Some(path)=>Some(Path::new(path)),None=>attached.exists().then_some(attached.as_path())
            };
            let bytes=export(scene,Path::new(&args[2]),documents)?;
            let destination=Path::new(&args[3]);
            let parent=destination.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let mut out=tempfile::NamedTempFile::new_in(parent).map_err(|e|e.to_string())?;
            out.write_all(&bytes).map_err(|e|e.to_string())?;out.as_file().sync_all().map_err(|e|e.to_string())?;
            out.persist_noclobber(destination).map_err(|e|e.to_string())?;
            println!("{}",serde_json::json!({"package":args[3],"bytes":bytes.len()}));Ok(())
        },
        Some("import") if args.len()==3 => {
            let path=Path::new(&args[1]);let mut bytes=Vec::new();fs::File::open(path).map_err(|e|e.to_string())?.take((MAX_PACKAGE+1) as u64).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
            let package=decode(&bytes)?;
            let dest=Path::new(&args[2]);if dest.exists(){return Err("Import requires a new workspace directory".into());}
            let parent=dest.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let stage=tempfile::tempdir_in(parent).map_err(|e|e.to_string())?;package.materialize(stage.path())?;
            // A sibling lock serializes package imports targeting this parent.
            let lock=fs::OpenOptions::new().create(true).truncate(false).write(true).open(parent.join(".forma-package-import.lock")).map_err(|e|e.to_string())?;
            fs2::FileExt::try_lock_exclusive(&lock).map_err(|e|e.to_string())?;
            if dest.exists(){return Err("Destination appeared during import".into());}
            fs::rename(stage.path(),dest).map_err(|e|e.to_string())?;
            println!("{}",serde_json::json!({"workspace":args[2],"scene_id":package.scene.id,"revision":package.scene.revision}));Ok(())
        },
        _=>Err("Usage: forma-service package export <scene.json> <asset-root> <output.forma.zip> [manufacturing-dir] | package import <input.forma.zip> <new-workspace>".into())
    }
}
