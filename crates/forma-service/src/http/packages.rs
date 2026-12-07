//! HTTP adapter for native packages; OI never rewrites pinned scenes or CAD manifests.
use super::*;
use crate::scene_package;
use axum::body::Bytes;
use std::fs;
fn failure(message: &str) -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "PACKAGE_INVALID",
        "package",
        message,
    )
}
/// Capture one authoritative revision and its exact registered immutable artifacts.
pub(super) async fn export(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Result<Json<SaveRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let request = decode(body)?;
    let scenes = state.scenes.lock().map_err(|_| poisoned())?;
    ensure_recovered(&state)?;
    let scene = scenes.get(&id).ok_or_else(missing)?.editor.scene();
    if request.expected_scene_revision != scene.revision {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "REVISION_CONFLICT",
            "revision",
            "Refresh before exporting",
        ));
    }
    let root = state
        .workspace
        .as_ref()
        .ok_or_else(|| failure("Asset workspace required"))?;
    let docs = root.join("scene-data").join(scene_package::scene_key(&id));
    let bytes = scene_package::export(
        scene
            .to_json()
            .map_err(|e| ApiError::core(e, None))?
            .into_bytes(),
        root,
        docs.exists().then_some(docs.as_path()),
    )
    .map_err(|e| failure(&e))?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=scene.forma.zip",
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}
/// Restore into an unused workspace only; no merging, ID rewriting or version replacement.
pub(super) async fn import(State(state): State<AppState>, bytes: Bytes) -> ApiResult {
    let package = scene_package::decode(&bytes).map_err(|e| failure(&e))?;
    let editor = Editor::new(package.scene.clone()).map_err(|e| ApiError::core(e, None))?;
    let mut scenes = state.scenes.lock().map_err(|_| poisoned())?;
    ensure_recovered(&state)?;
    let mut jobs = state.jobs.lock().map_err(|_| poisoned())?;
    let store = state
        .store
        .as_ref()
        .ok_or_else(|| failure("Durable scene store required"))?;
    let root = state
        .workspace
        .as_ref()
        .ok_or_else(|| failure("Asset workspace required"))?;
    if !scenes.is_empty()
        || jobs.ledger != Jobs::default()
        || store.has_scenes().map_err(|e| failure(&e))?
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "WORKSPACE_NOT_EMPTY",
            "workspace",
            "Import into a fresh service workspace; existing scenes and jobs are never replaced",
        ));
    }
    if root.exists()
        && (fs::symlink_metadata(root)
            .map_err(|e| failure(&e.to_string()))?
            .file_type()
            .is_symlink()
            || !root.is_dir()
            || fs::read_dir(root)
                .map_err(|e| failure(&e.to_string()))?
                .next()
                .is_some())
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "WORKSPACE_NOT_EMPTY",
            "workspace",
            "Asset workspace must be empty",
        ));
    }
    let parent = root
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    fs::create_dir_all(parent).map_err(|e| failure(&e.to_string()))?;
    let stage = tempfile::tempdir_in(parent).map_err(|e| failure(&e.to_string()))?;
    package.materialize(stage.path()).map_err(|e| failure(&e))?;
    let prepared = stage.path().join("forma-workspace");
    fs::create_dir_all(&prepared).map_err(|e| failure(&e.to_string()))?;
    if root.exists() {
        fs::remove_dir(root).map_err(|e| failure(&e.to_string()))?;
    }
    fs::rename(&prepared, root).map_err(|e| failure(&e.to_string()))?;
    if let Err(e) = store.save(&package.scene) {
        // Atomic replacement may succeed before directory fsync fails. Retain referenced assets.
        jobs.recovery_required = true;
        return Err(failure(&format!("{e}; scene save outcome uncertain, artifacts retained. Restart and inspect this workspace before retrying")));
    }
    let id = package.scene.id.clone();
    scenes.insert(
        id.clone(),
        Session {
            editor,
            commands: HashSet::new(),
        },
    );
    Ok(Json(
        json!({"scene_id":id,"revision":package.scene.revision,"files":package.files.len(),"manufacturing_files":package.files.keys().filter(|p|p.starts_with("manufacturing/")).count()}),
    ))
}
