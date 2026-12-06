//! Batch environmental evaluation against the existing scene authority.
use super::*;
use forma_core::eco::Document;

/// Evaluate under the scene lock so an edit cannot race revision validation.
/// Derived results are returned directly; no independent environmental store exists.
pub(super) async fn evaluate(
    State(state): State<AppState>,
    body: Result<Json<Document>, JsonRejection>,
) -> ApiResult {
    let document = decode(body)?;
    let scenes = state.scenes.lock().map_err(|_| poisoned())?;
    ensure_recovered(&state)?;
    let scene = document
        .scene
        .as_ref()
        .map(|binding| {
            scenes
                .get(&binding.id)
                .map(|s| s.editor.scene())
                .ok_or_else(missing)
        })
        .transpose()?;
    let result = document
        .evaluate(scene)
        .map_err(|e| ApiError::core(e, scene.map(|s| s.revision)))?;
    Ok(Json(result))
}
