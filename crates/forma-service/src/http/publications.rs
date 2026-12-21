//! Durable publication of verified authored results. Lock order: scenes, jobs.
use super::*;
use forma_core::{
    edit::Receipt,
    jobs::{
        Application, AssetResult, AssetVersion, AuthoringRequest, JobFailure, JobState, SceneScope,
    },
    publication::{self, Placement},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Source {
    Job { job_id: String },
    Registered { asset: AssetVersion },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Publication {
    pub command_id: String,
    pub expected_scene_revision: u64,
    pub source: Source,
    pub placement: Placement,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    pub request: Publication,
    pub receipt: Receipt,
}

pub(super) async fn publish(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Result<Json<Publication>, JsonRejection>,
) -> ApiResult {
    transact(&state, &id, decode(body)?, false)
}
pub(super) async fn check(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Result<Json<Publication>, JsonRejection>,
) -> ApiResult {
    transact(&state, &id, decode(body)?, true)
}
fn transact(state: &AppState, id: &str, request: Publication, check_only: bool) -> ApiResult {
    let store = state
        .store
        .as_ref()
        .ok_or_else(|| storage_error("Publication requires --data-dir"))?;
    let workspace = state.workspace.as_ref().ok_or_else(|| {
        storage_error("Publication requires --asset-workspace and --openforma-python")
    })?;
    let mut scenes = state.scenes.lock().map_err(|_| poisoned())?;
    let mut runtime = state.jobs.lock().map_err(|_| poisoned())?;
    if runtime.recovery_required {
        return Err(job_recovery_required());
    }
    agent::allow_write(state, id)?;
    let session = scenes.get_mut(id).ok_or_else(missing)?;
    let scene = session.editor.scene();
    let fail = |code: &str, path: &str, msg: &str| {
        ApiError::core(Error::new(code, path, msg), Some(scene.revision))
    };
    let mut entries = store.publications().map_err(|e| storage_error(&e))?;
    if let Some(entry) = entries
        .iter()
        .find(|e| e.receipt.scene_id == id && e.receipt.command_id == request.command_id)
    {
        return if entry.request == request {
            Ok(Json(
                json!({"receipt":entry.receipt,"scene_revision":scene.revision}),
            ))
        } else {
            Err(fail(
                "COMMAND_ID_REUSED",
                "command_id",
                "Publication ID already has a different payload",
            ))
        };
    }
    if request.command_id.trim().is_empty()
        || request.command_id.len() > 512
        || session.commands.contains(&request.command_id)
    {
        return Err(fail(
            "COMMAND_ID_REUSED",
            "command_id",
            "Invalid or previously used command ID",
        ));
    }
    if entries.len() >= 4096 {
        return Err(fail(
            "PUBLICATION_LIMIT",
            "command_id",
            "Publication ledger full",
        ));
    }
    if !session.editor.capabilities().edits_enabled {
        return Err(fail(
            "SIMULATION_ACTIVE",
            "scene",
            "Pause before publishing",
        ));
    }
    let result = match &request.source {
        Source::Job { job_id } => {
            let job = runtime
                .ledger
                .get(job_id)
                .map_err(|e| ApiError::core(e, Some(scene.revision)))?;
            if job.request.scene_id != id {
                return Err(fail("SCOPE", "scene_id", "Job belongs to another scene"));
            }
            let scope_matches = match (&job.request.scope, &request.placement, &job.request.request)
            {
                (
                    SceneScope::Insert { instance_id },
                    Placement::Insert { instance },
                    AuthoringRequest::Generate { .. },
                ) => instance_id == &instance.id,
                (
                    SceneScope::Replace { instance_ids },
                    Placement::Replace {
                        instance_ids: selected,
                        base,
                    },
                    AuthoringRequest::Edit {
                        base: authored_base,
                        ..
                    },
                ) => {
                    let a: HashSet<_> = instance_ids.iter().collect();
                    let b: HashSet<_> = selected.iter().collect();
                    a == b && base == authored_base
                }
                _ => false,
            };
            if !scope_matches {
                return Err(fail(
                    "SCOPE",
                    "placement",
                    "Publication must match the job's explicit scope and base",
                ));
            }
            match &job.state {
                JobState::Succeeded {
                    result,
                    application,
                } if !matches!(application, Application::Applied { .. }) => result.clone(),
                _ => {
                    return Err(fail(
                        "JOB_TRANSITION",
                        "source",
                        "Job must have an unapplied successful result",
                    ))
                }
            }
        }
        Source::Registered { asset } => {
            let reference = scene
                .assets
                .iter()
                .find(|a| a.id == asset.asset_id && a.filesystem_version == Some(asset.version))
                .ok_or_else(|| {
                    fail(
                        "REFERENCE",
                        "source",
                        "Version is not registered in this scene",
                    )
                })?;
            AssetResult {
                asset: asset.clone(),
                manifest_path: reference.manifest_path.clone().unwrap(),
                source_digest: reference.source_digest.clone(),
            }
        }
    };
    let prepared = artifacts::verify(workspace, &result).and_then(|mut asset| {
        if let Some(registered) = scene
            .assets
            .iter()
            .find(|old| old.id == asset.id && old.filesystem_version == asset.filesystem_version)
        {
            asset.color_rgb = registered.color_rgb;
        }
        if let Placement::Replace { base, .. } = &request.placement {
            let old = scene
                .assets
                .iter()
                .find(|a| a.id == base.asset_id && a.filesystem_version == Some(base.version))
                .ok_or_else(|| Error::new("REFERENCE", "base", "Base version not registered"))?;
            let mut verified = artifacts::verify(
                workspace,
                &AssetResult {
                    asset: base.clone(),
                    manifest_path: old
                        .manifest_path
                        .clone()
                        .ok_or_else(|| Error::new("REFERENCE", "base", "Missing base manifest"))?,
                    source_digest: old.source_digest.clone(),
                },
            )?;
            // Appearance belongs to the scene, not the immutable CAD manifest.
            verified.color_rgb = old.color_rgb;
            asset.color_rgb = old.color_rgb;
            if &verified != old {
                return Err(Error::new(
                    "ARTIFACT_INVALID",
                    "base",
                    "Scene metadata differs from the verified base manifest",
                ));
            }
        }

        publication::prepare(
            scene,
            request.expected_scene_revision,
            asset,
            &request.placement,
            publication::check_dependencies,
        )
    });
    let candidate = match prepared {
        Ok(candidate) => candidate,
        Err(error) => {
            if !check_only {
                if let Source::Job { job_id } = &request.source {
                    let mut jobs = runtime.ledger.clone();
                    jobs.record_application(
                        job_id,
                        Application::Blocked {
                            error: JobFailure {
                                details: error.details.as_deref().cloned(),
                                code: error.code.clone(),
                                path: error.path.clone(),
                                message: error.message.clone(),
                                retryable: true,
                            },
                        },
                    )
                    .map_err(|e| ApiError::core(e, Some(scene.revision)))?;
                    if let Err(e) = store.save_jobs(&jobs) {
                        runtime.recovery_required = true;
                        return Err(storage_error(&e));
                    }
                    runtime.ledger = jobs;
                }
            }
            return Err(ApiError::core(error, Some(scene.revision)));
        }
    };
    limits(&candidate)?;
    if check_only {
        return Ok(Json(
            json!({"valid":true,"scene_revision":scene.revision,"candidate_revision":candidate.revision}),
        ));
    }
    let mut jobs = runtime.ledger.clone();
    if let Source::Job { job_id } = &request.source {
        jobs.record_application(
            job_id,
            Application::Applied {
                scene_revision: candidate.revision,
            },
        )
        .map_err(|e| ApiError::core(e, Some(scene.revision)))?;
    }
    let receipt = Receipt {
        command_id: request.command_id.clone(),
        scene_id: id.into(),
        previous_scene_revision: scene.revision,
        scene_revision: candidate.revision,
    };
    entries.push(Entry {
        request,
        receipt: receipt.clone(),
    });
    // A publication is an explicit history barrier. Revert through Registered publication,
    // which rechecks geometry/dependencies and creates a new revision without deleting assets.
    let editor = session
        .editor
        .publication_checkpoint(candidate.clone())
        .map_err(|e| ApiError::core(e, None))?;
    if let Err(e) = store.commit_publication(&candidate, &jobs, &entries) {
        runtime.recovery_required = true;
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "PUBLICATION_STORAGE",
            "data_dir",
            &format!("{e}; restart before retrying"),
        ));
    }
    runtime.ledger = jobs;
    session.editor = editor;
    Ok(Json(
        json!({"receipt":receipt,"scene_revision":candidate.revision}),
    ))
}
