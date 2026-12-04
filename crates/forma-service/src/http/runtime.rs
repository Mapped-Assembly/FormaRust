//! Trusted control-host detach. Browsers and generic commands cannot remove guards.
use super::*;
use axum::http::HeaderMap;
use forma_core::dependencies::{DependencyKind, RuntimeOwner};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Detach {
    expected_scene_revision: u64,
    dependency_id: String,
    instance_id: String,
    asset_id: String,
    asset_version: u64,
    runtime_owner: RuntimeOwner,
}

/// Commit only a configured owner's exact pin; disk failure preserves the live guard.
pub(super) async fn detach(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Json<Detach>, JsonRejection>,
) -> ApiResult {
    let supplied = headers
        .get("x-forma-runtime-adapter")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let authorized = state.runtime_adapter_token.as_ref().is_some_and(|key| {
        key.len() == supplied.len()
            && key
                .bytes()
                .zip(supplied.bytes())
                .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                == 0
    });
    if !authorized || headers.contains_key(header::ORIGIN) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "RUNTIME_OWNER_REQUIRED",
            "adapter",
            "Only the configured control host may detach",
        ));
    }
    let request = decode(body)?;
    let store = state.store.as_ref().ok_or_else(|| {
        ApiError::new(
            StatusCode::CONFLICT,
            "DURABILITY_REQUIRED",
            "store",
            "Detach requires a durable scene",
        )
    })?;
    let mut scenes = state.scenes.lock().map_err(|_| poisoned())?;
    ensure_recovered(&state)?;
    let session = scenes.get_mut(&id).ok_or_else(missing)?;
    let current = session.editor.scene();
    if current.revision != request.expected_scene_revision {
        return Err(ApiError::core(
            Error::new(
                "REVISION_CONFLICT",
                "scene",
                "Review current scene before retrying detach",
            ),
            Some(current.revision),
        ));
    }
    let dep = current
        .dependencies
        .iter()
        .find(|d| d.id == request.dependency_id);
    let instance = current
        .instances
        .iter()
        .find(|i| i.id == request.instance_id);
    if !dep.is_some_and(|d| {
        d.kind == DependencyKind::Runtime
            && d.instance_id == request.instance_id
            && d.entity_id == request.instance_id
            && d.runtime_owner.as_ref() == Some(&request.runtime_owner)
    }) || !instance.is_some_and(|i| {
        i.asset_id == request.asset_id && i.asset_version == Some(request.asset_version)
    }) {
        return Err(ApiError::core(
            Error::new(
                "RUNTIME_BINDING",
                "dependency",
                "Runtime owner or immutable pin differs",
            ),
            Some(current.revision),
        ));
    }
    let mut candidate = current.clone();
    candidate.revision = candidate.revision.checked_add(1).ok_or_else(poisoned)?;
    candidate
        .dependencies
        .retain(|d| d.id != request.dependency_id);
    let next = session
        .editor
        .publication_checkpoint(candidate)
        .map_err(|e| ApiError::core(e, Some(current.revision)))?;
    if let Err(error) = store.save(next.scene()) {
        // Save can fail after rename/fsync: require restart instead of exposing ambiguous state.
        state.jobs.lock().map_err(|_| poisoned())?.recovery_required = true;
        return Err(storage_error(&error));
    }
    session.editor = next;
    Ok(Json(
        json!({"detached":true,"scene":session.editor.scene()}),
    ))
}
