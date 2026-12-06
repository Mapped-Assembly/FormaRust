//! Read-only artifact resolution against the existing authoritative scene and job ledger.
use super::{
    artifacts, ensure_recovered, job_recovery_required, missing, poisoned, storage_error, ApiError,
    ApiResult, AppState,
};
use axum::{
    extract::{Path as RoutePath, State},
    Json,
};
use forma_core::{
    jobs::{AssetResult, AssetVersion, JobState},
    Error,
};
use serde_json::{json, Value};
use std::path::Path;

fn resolve(
    root: Option<&Path>,
    result: &AssetResult,
    expected: Option<&forma_core::AssetReference>,
) -> Value {
    let verified = root
        .ok_or_else(|| {
            Error::new(
                "ARTIFACT_UNRESOLVED",
                "workspace",
                "Configure the original asset workspace",
            )
        })
        .and_then(|root| artifacts::verify(root, result))
        .and_then(|mut actual| {
            if let Some(expected) = expected {
                // Color is scene-owned appearance, not immutable CAD metadata.
                actual.color_rgb = expected.color_rgb;
                if &actual != expected {
                    return Err(Error::new(
                        "ARTIFACT_INVALID",
                        "manifest",
                        "Scene reference differs from verified manifest",
                    ));
                }
            }
            Ok(())
        });
    match verified {
        Ok(()) => {
            json!({"asset":result.asset,"manifest_path":result.manifest_path,"status":"resolved"})
        }
        Err(error) => {
            json!({"asset":result.asset,"manifest_path":result.manifest_path,"status":"unresolved","error":error,"next_step":"Restore the exact pinned manifest and artifact bytes under the configured asset workspace; do not substitute another version"})
        }
    }
}

pub(super) async fn scene_status(
    State(state): State<AppState>,
    RoutePath(id): RoutePath<String>,
) -> ApiResult {
    let scene = {
        let scenes = state.scenes.lock().map_err(|_| poisoned())?;
        ensure_recovered(&state)?;
        scenes.get(&id).ok_or_else(missing)?.editor.scene().clone()
    };
    let root = state.workspace;
    // Hashing geometry can be expensive. Do not hold scene/job locks while reading disk.
    let report = tokio::task::spawn_blocking(move || {
        let assets: Vec<_> = scene
            .assets
            .iter()
            .filter_map(|asset| {
                let version = asset.filesystem_version?;
                let result = AssetResult {
                    asset: AssetVersion {
                        asset_id: asset.id.clone(),
                        version,
                    },
                    manifest_path: asset.manifest_path.clone().unwrap_or_default(),
                    source_digest: asset.source_digest.clone(),
                };
                Some(resolve(root.as_deref(), &result, Some(asset)))
            })
            .collect();
        json!({"scene_id":scene.id,"scene_revision":scene.revision,"assets":assets})
    })
    .await
    .map_err(|e| storage_error(&e.to_string()))?;
    Ok(Json(report))
}

pub(super) async fn job_status(
    State(state): State<AppState>,
    RoutePath(id): RoutePath<String>,
) -> ApiResult {
    let job = {
        let runtime = state.jobs.lock().map_err(|_| poisoned())?;
        if runtime.recovery_required {
            return Err(job_recovery_required());
        }
        runtime
            .ledger
            .get(&id)
            .map_err(|e| ApiError::core(e, None))?
            .clone()
    };
    let root = state.workspace;
    let report = tokio::task::spawn_blocking(move || {
        let artifact = match &job.state {
            JobState::Succeeded { result, .. } => resolve(root.as_deref(), result, None),
            _ => json!({"status":"not_produced"}),
        };
        json!({"job":job,"artifact":artifact})
    })
    .await
    .map_err(|e| storage_error(&e.to_string()))?;
    Ok(Json(report))
}
