//! Native solid staging. Only the parent can install a verified directory into the workspace.
use super::{artifacts, AppState};
use forma_core::{
    jobs::{AssetResult, AssetVersion, AuthoringInput, AuthoringRequest, JobRequest},
    workbench::{solid_asset, Design},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub(crate) const SCHEMA: &str = "forma.authored-asset/2";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Resolve from trusted scene/ledger state, never from a digest supplied by a job.
pub(super) fn base_pin(state: &AppState, job: &JobRequest) -> Result<Option<AssetResult>> {
    let AuthoringRequest::Edit { base, .. } = &job.request else {
        return Ok(None);
    };
    let scenes = state.scenes.lock().map_err(|_| "Scene lock failed")?;
    if let Some(asset) = scenes.get(&job.scene_id).and_then(|s| {
        s.editor
            .scene()
            .assets
            .iter()
            .find(|a| a.id == base.asset_id && a.filesystem_version == Some(base.version))
    }) {
        return Ok(Some(AssetResult {
            asset: base.clone(),
            source_digest: asset.source_digest.clone(),
            manifest_path: asset.manifest_path.clone().ok_or("Missing base manifest")?,
        }));
    }
    drop(scenes);
    let jobs = state.jobs.lock().map_err(|_| "Ledger lock failed")?;
    Ok(Some(
        jobs.ledger
            .authored(&job.scene_id, base)
            .ok_or("Unknown base pin")?
            .clone(),
    ))
}

pub(super) fn validate_metadata(manifest: &Value, result: &AssetResult) -> Result<()> {
    let source = &manifest["provenance"];
    if source["author"] != "forma-solid"
        || ["job_id", "scene_id", "kernel_version"]
            .iter()
            .any(|key| source[*key].as_str().is_none_or(|s| s.trim().is_empty()))
    {
        return Err("Missing native authoring provenance".into());
    }
    let base: Option<AssetVersion> =
        serde_json::from_value(manifest.get("base").ok_or("Missing lineage")?.clone())?;
    match base {
        None if result.asset.version == 0 && source["base_digest"].is_null() => Ok(()),
        Some(pin)
            if pin.asset_id == result.asset.asset_id
                && pin.version < result.asset.version
                && source["base_digest"]
                    .as_str()
                    .and_then(|d| d.strip_prefix("sha256:"))
                    .is_some_and(|hex| {
                        hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
                    }) =>
        {
            Ok(())
        }
        _ => Err("Invalid native version lineage".into()),
    }
}

fn directory(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err("Expected a real directory".into());
    }
    Ok(())
}

fn next_version(root: &Path, base: &AssetVersion) -> Result<u64> {
    let mut last = base.version;
    for item in fs::read_dir(root.join("assets").join(&base.asset_id))? {
        if let Some(n) = item?
            .file_name()
            .to_str()
            .and_then(|s| s.strip_prefix('v'))
            .and_then(|s| s.parse::<u64>().ok())
        {
            last = last.max(n);
        }
    }
    Ok(last.checked_add(1).ok_or("Asset versions exhausted")?)
}

fn write(path: PathBuf, data: &[u8]) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(data)?;
    file.sync_all()
}

fn stage(
    root: &Path,
    stage: &Path,
    job: JobRequest,
    base: Option<AssetResult>,
) -> Result<AssetResult> {
    job.validate().map_err(|e| e.message)?;
    let (input, asset, prior) = match (&job.request, &base) {
        (AuthoringRequest::Generate { input }, None) => (
            input,
            AssetVersion {
                asset_id: uuid::Uuid::new_v4().to_string(),
                version: 0,
            },
            Value::Null,
        ),
        (AuthoringRequest::Edit { input, base: pin }, Some(old)) if pin == &old.asset => {
            // Resolve and verify the entire inventory before using the ID as a directory.
            let prior: Value = serde_json::from_slice(
                &artifacts::read_artifact(root, old, "specification").map_err(|e| e.message)?,
            )?;
            (
                input,
                AssetVersion {
                    asset_id: pin.asset_id.clone(),
                    version: next_version(root, pin)?,
                },
                prior,
            )
        }
        _ => return Err("Mismatched base pin".into()),
    };
    let AuthoringInput::Declarative { specification } = input else {
        return Err("Only declarative solid jobs are supported".into());
    };
    let mut spec = specification.clone();
    if spec.get("material").is_none() && prior.get("material").is_some() {
        spec["material"] = prior["material"].clone();
    }
    if let Some(label) = spec.get("material") {
        if label.as_str().is_none_or(|s| s.trim().is_empty()) {
            return Err("Invalid material label".into());
        }
    }
    let bytes = serde_json::to_vec(&spec)?;
    let solid = solid_asset::author(&bytes)?;
    let mut design = Design::default();
    design.edit(0, &solid.tree, false)?;
    if design.step()? != solid.step {
        return Err("Feature tree replay mismatch".into());
    }
    let relative = format!("assets/{}/v{}", asset.asset_id, asset.version);
    let dir = stage.join(&relative);
    fs::create_dir_all(&dir)?;
    let mut files = Vec::new();
    for (path, data) in [
        ("specification.json", bytes.as_slice()),
        ("model.step", solid.step.as_bytes()),
        ("model.stl", solid.stl.as_slice()),
        ("model.tree.json", solid.tree.as_bytes()),
    ] {
        write(dir.join(path), data)?;
        files.push(
            json!({"path":path,"bytes":data.len(),"sha256":format!("{:x}",Sha256::digest(data))}),
        );
    }
    let mut geometry = solid.receipt["geometry"].clone();
    geometry["authoritative"] = json!("model.step");
    geometry["preview"] = json!("model.stl");
    geometry["feature_tree"] = json!("model.tree.json");
    let manifest = serde_json::to_vec(&json!({
        "schema_id":SCHEMA,"asset":asset,"base":base.as_ref().map(|b|&b.asset),
        "coordinates":{"units":"mm","up_axis":"Z","handedness":"right"},
        "material":spec["material"], "geometry":geometry,"files":files,
        "provenance":{"author":"forma-solid","kernel_version":solid.receipt["kernel_version"],
            "job_id":job.job_id,"scene_id":job.scene_id,"expected_scene_revision":job.expected_scene_revision,
            "base_digest":base.as_ref().map(|b|&b.source_digest)}
    }))?;
    write(dir.join("manifest.json"), &manifest)?;
    let result = AssetResult {
        asset,
        manifest_path: format!("{relative}/manifest.json"),
        source_digest: format!("sha256:{:x}", Sha256::digest(&manifest)),
    };
    artifacts::verify(stage, &result).map_err(|e| e.message)?;
    Ok(result)
}

pub(crate) fn worker(root: &Path, staging: &Path) -> Result<()> {
    let (job, base) = serde_json::from_reader(io::stdin().take(80 * 1024))?;
    let result = stage(root, staging, job, base)?;
    println!("{}", json!({"result":result}));
    Ok(())
}

/// Called under the job lock after checking the job is still running.
pub(super) fn install(root: &Path, stage: &Path, result: &AssetResult) -> Result<()> {
    let mut parent = root.to_path_buf();
    for name in ["assets", &result.asset.asset_id] {
        parent.push(name);
        match fs::create_dir(&parent) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => directory(&parent)?,
            Err(e) => return Err(e.into()),
        }
    }
    let version = format!("v{}", result.asset.version);
    let dest = parent.join(&version);
    if dest.try_exists()? {
        return Err("Version already exists".into());
    }
    fs::rename(
        stage
            .join("assets")
            .join(&result.asset.asset_id)
            .join(version),
        dest,
    )?;
    Ok(())
}

#[test]
fn older_base_uses_the_highest_version_on_disk_for_this_asset() {
    let root = tempfile::tempdir().unwrap();
    let base = AssetVersion {
        asset_id: "plate".into(),
        version: 1,
    };
    let assets = root.path().join("assets");
    for path in ["plate/v1", "plate/v7", "other/v12"] {
        fs::create_dir_all(assets.join(path)).unwrap();
    }
    assert_eq!(next_version(root.path(), &base).unwrap(), 8);
    fs::create_dir(assets.join(format!("plate/v{}", u64::MAX))).unwrap();
    assert_eq!(
        next_version(root.path(), &base).unwrap_err().to_string(),
        "Asset versions exhausted"
    );
}
