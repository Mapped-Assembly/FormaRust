//! Local HTTP protocol over one authoritative Editor per loaded scene.
mod agent;
pub(crate) mod artifacts;
mod eco;
mod executor;
pub(crate) mod native;
mod packages;
pub(crate) mod publications;
mod recovery;
mod runtime;
use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Path, Request, State},
    http::{header, HeaderValue, Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
pub use executor::ExecutorConfig;
use forma_core::{
    edit::{Command, Editor},
    jobs::{JobRequest, Jobs, JOB_VERSION, MAX_JOBS},
    Error, Scene, SCHEMA_VERSION,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

const MAX_SCENES: usize = 16;
const MAX_ENTITIES: usize = 4096;
const MAX_ASSETS: usize = 128;
const MAX_COMMANDS: usize = 512;
const MAX_BODY: usize = 8 * 1024 * 1024;

struct Session {
    editor: Editor,
    commands: HashSet<String>,
}
#[derive(Clone)]
struct AppState {
    agent: agent::Slot,
    scenes: Arc<Mutex<HashMap<String, Session>>>,
    origins: Vec<String>,
    hosts: Vec<String>,
    store: Option<Arc<crate::storage::Store>>,
    jobs: Arc<Mutex<JobRuntime>>,
    authoring_backend: Option<&'static str>,
    runtime_adapter_token: Option<String>,
    workspace_id: String,
    session_id: String,
    workspace: Option<std::path::PathBuf>,
}

struct JobRuntime {
    ledger: Jobs,
    recovery_required: bool,
}

struct ApiError {
    status: StatusCode,
    error: Error,
    revision: Option<u64>,
}
impl ApiError {
    fn new(status: StatusCode, code: &str, path: &str, message: &str) -> Self {
        Self {
            status,
            error: Error::new(code, path, message),
            revision: None,
        }
    }
    fn core(error: Error, revision: Option<u64>) -> Self {
        let status = match error.code.as_str() {
            "JOB_ID_REUSED" | "JOB_TRANSITION" | "JOB_LIMIT" | "REVISION_CONFLICT"
            | "COMMAND_ID_REUSED" | "SIMULATION_ACTIVE" | "NOTHING_TO_UNDO" | "NOTHING_TO_REDO" => {
                StatusCode::CONFLICT
            }
            "JOB_NOT_FOUND" => StatusCode::NOT_FOUND,
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        };
        Self {
            status,
            error,
            revision,
        }
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({"error":self.error,"scene_revision":self.revision})),
        )
            .into_response()
    }
}
type ApiResult = Result<Json<Value>, ApiError>;

#[derive(Deserialize)]
#[serde(tag = "format", rename_all = "snake_case", deny_unknown_fields)]
enum LoadScene {
    Oi { scene_id: String, document: Value },
    Native { document: Box<Scene> },
}

/// Validate exact local browser origins; no wildcard, credentials, paths or queries.
pub fn validate_origin(origin: &str) -> Result<(), String> {
    let uri: Uri = origin.parse().map_err(|_| "Invalid origin")?;
    let host = uri.host().ok_or("Origin requires host")?;
    if !matches!(uri.scheme_str(), Some("http" | "https"))
        || !matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1")
        || uri.authority().is_some_and(|a| a.as_str().contains('@'))
        || uri.path_and_query().is_some_and(|p| p.as_str() != "/")
        || origin.ends_with('/')
    {
        return Err(
            "Origin must be an exact local http(s) origin, e.g. http://localhost:5173".into(),
        );
    }
    Ok(())
}

/// Construct the local API after the actual ephemeral/configured port is known.
pub fn router(
    port: u16,
    origins: Vec<String>,
    store: Option<crate::storage::Store>,
    jobs: Jobs,
    executor: Option<ExecutorConfig>,
) -> (Router, Option<std::thread::JoinHandle<()>>, impl FnOnce()) {
    let workspace_id = store
        .as_ref()
        .map(|s| s.workspace_id.clone())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let state = AppState {
        agent: Default::default(),
        workspace_id,
        session_id: uuid::Uuid::new_v4().to_string(),
        scenes: Arc::new(Mutex::new(HashMap::new())),
        origins,
        store: store.map(Arc::new),
        jobs: Arc::new(Mutex::new(JobRuntime {
            ledger: jobs,
            recovery_required: false,
        })),
        authoring_backend: executor.as_ref().map(|config| {
            if config.python.is_some() {
                "legacy"
            } else {
                "rust"
            }
        }),
        runtime_adapter_token: std::env::var("FORMA_RUNTIME_ADAPTER_TOKEN")
            .ok()
            .filter(|v| v.len() >= 32),
        workspace: executor.as_ref().map(|e| e.workspace.clone()),
        hosts: vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")],
    };
    let worker = executor.map(|config| executor::spawn(state.clone(), config));
    let agent_slot = state.agent.clone();
    let router = Router::new()
        .route("/health", get(health))
        .route("/v1/agent/machine", post(agent::open))
        .route("/v1/agent/history", get(agent::history::list))
        .route("/v1/agent/history/{id}", get(agent::history::get))
        .route("/v1/agent/sessions", post(agent::start))
        .route("/v1/agent/sessions/{id}", get(agent::status))
        .route("/v1/agent/sessions/{id}/control", post(agent::control))
        .route("/v1/agent/sessions/{id}/cancel", post(agent::cancel))
        .route("/v1/capabilities", get(capabilities))
        .route("/v1/eco/evaluate", post(eco::evaluate))
        .route(
            "/v1/jobs",
            post(submit_job).layer(DefaultBodyLimit::max(65536)),
        )
        .route("/v1/jobs/{id}", get(get_job))
        .route("/v1/jobs/{id}/artifact-status", get(recovery::job_status))
        .route("/v1/jobs/{id}/cancel", post(cancel_job))
        .route(
            "/v1/scene-packages/import",
            post(packages::import).layer(DefaultBodyLimit::max(crate::scene_package::MAX_PACKAGE)),
        )
        .route("/v1/scenes/{id}/package", post(packages::export))
        .route("/v1/scenes", post(load))
        .route("/v1/scenes/{id}", get(snapshot))
        .route(
            "/v1/scenes/{id}/artifact-status",
            get(recovery::scene_status),
        )
        .route("/v1/scenes/{id}/capabilities", get(scene_capabilities))
        .route("/v1/scenes/{id}/commands", post(apply))
        .route("/v1/scenes/{id}/runtime-detach", post(runtime::detach))
        .route(
            "/v1/scenes/{id}/assets/{asset}/versions/{version}/{kind}",
            get(asset_artifact),
        )
        .route("/v1/scenes/{id}/save", post(save))
        .route("/v1/scenes/{id}/publications", post(publications::publish))
        .route(
            "/v1/scenes/{id}/publication-check",
            post(publications::check),
        )
        .route("/v1/saved-scenes/{id}/open", post(open_saved))
        .fallback(|| async {
            ApiError::new(
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                "path",
                "Unknown endpoint",
            )
        })
        .method_not_allowed_fallback(|| async {
            ApiError::new(
                StatusCode::METHOD_NOT_ALLOWED,
                "METHOD",
                "method",
                "Unsupported HTTP method",
            )
        })
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn_with_state(state.clone(), browser_guard))
        .with_state(state);
    (router, worker, move || agent::shutdown(agent_slot))
}

async fn browser_guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if state
        .jobs
        .lock()
        .map(|r| r.recovery_required)
        .unwrap_or(true)
    {
        return job_recovery_required().into_response();
    }
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok());
    if !host.is_some_and(|v| state.hosts.iter().any(|h| h == v)) {
        return ApiError::new(
            StatusCode::FORBIDDEN,
            "HOST",
            "Host",
            "Use the reported loopback endpoint",
        )
        .into_response();
    }
    let origin = request.headers().get(header::ORIGIN).cloned();
    if let Some(value) = &origin {
        if !value
            .to_str()
            .ok()
            .is_some_and(|v| state.origins.iter().any(|o| o == v))
        {
            return ApiError::new(
                StatusCode::FORBIDDEN,
                "ORIGIN",
                "Origin",
                "Browser origin is not explicitly allowed",
            )
            .into_response();
        }
    }
    // Identity is a concurrency precondition, not an authentication credential.
    // Writes always require it; identity-aware reads also reject another session.
    if request.method() != Method::OPTIONS {
        let workspace = request
            .headers()
            .get("x-forma-workspace")
            .and_then(|v| v.to_str().ok());
        let session = request
            .headers()
            .get("x-forma-session")
            .and_then(|v| v.to_str().ok());
        let guarded = request.method() == Method::POST || workspace.is_some() || session.is_some();
        if guarded
            && (workspace != Some(state.workspace_id.as_str())
                || session != Some(state.session_id.as_str()))
        {
            let code = if workspace.is_none() || session.is_none() {
                "IDENTITY_REQUIRED"
            } else {
                "IDENTITY_MISMATCH"
            };
            let mut response = ApiError::new(StatusCode::CONFLICT, code, "identity",
                "Reconnect explicitly and review the authoritative scene before sending new commands").into_response();
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            if let Some(origin) = origin {
                response
                    .headers_mut()
                    .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
                response
                    .headers_mut()
                    .insert(header::VARY, HeaderValue::from_static("Origin"));
            }
            return response;
        }
    }
    let mut response = if request.method() == Method::OPTIONS {
        let method = request
            .headers()
            .get(header::ACCESS_CONTROL_REQUEST_METHOD)
            .and_then(|v| v.to_str().ok());
        let headers = request
            .headers()
            .get(header::ACCESS_CONTROL_REQUEST_HEADERS)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if origin.is_none()
            || !matches!(method, Some("GET" | "POST"))
            || headers.split(',').any(|s| {
                !s.trim().is_empty()
                    && !["content-type", "x-forma-workspace", "x-forma-session"]
                        .iter()
                        .any(|h| s.trim().eq_ignore_ascii_case(h))
            })
        {
            ApiError::new(
                StatusCode::FORBIDDEN,
                "PREFLIGHT",
                "headers",
                "Only GET/POST and Content-Type are allowed",
            )
            .into_response()
        } else {
            StatusCode::NO_CONTENT.into_response()
        }
    } else {
        next.run(request).await
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(origin) = origin {
        response
            .headers_mut()
            .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        response
            .headers_mut()
            .insert(header::VARY, HeaderValue::from_static("Origin"));
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, OPTIONS"),
        );
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("Content-Type, X-Forma-Workspace, X-Forma-Session"),
        );
    }
    response
}
fn decode<T>(body: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    body.map(|Json(v)| v).map_err(|e| {
        ApiError::new(
            e.status(),
            if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                "BODY_LIMIT"
            } else {
                "JSON"
            },
            "body",
            &e.body_text(),
        )
    })
}
fn missing() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "SCENE_NOT_FOUND",
        "scene_id",
        "Load this scene before requesting it",
    )
}
fn poisoned() -> ApiError {
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "STATE",
        "service",
        "Scene lock failed; restart the service",
    )
}
fn limits(scene: &Scene) -> Result<(), ApiError> {
    if scene.instances.len() + scene.regions.len() > MAX_ENTITIES || scene.assets.len() > MAX_ASSETS
    {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ENTITY_LIMIT",
            "scene",
            "Scene permits at most 4096 entities and 128 asset versions",
        ));
    }
    Ok(())
}
async fn health(State(state): State<AppState>) -> Json<Value> {
    Json(
        json!({"identity":{"version":"1","workspace_id":state.workspace_id,"session_id":state.session_id},"status":"ready","protocol_version":"1","schema_version":SCHEMA_VERSION,"durable":state.store.is_some()}),
    )
}
fn http_host(state: &AppState) -> forma_core::capabilities::Host {
    forma_core::capabilities::Host::Http(state.authoring_backend.is_some() && state.store.is_some())
}
async fn capabilities(State(state): State<AppState>) -> Json<Value> {
    Json(
        json!({"host":http_host(&state).report(None),"eco":{"schema_id":"forma.eco/1","models":["water_budget","conservative_tracer"],"endpoint":"/v1/eco/evaluate","execution":"deterministic_batch","step_days":1,"max_cells":forma_core::eco::MAX_CELLS,"persistent_environment_state":false},"identity_required_for_writes":true,"identity_version":"1","protocol_version":"1","schema_versions":[SCHEMA_VERSION,"0.2.0","0.3.0"],"asset_publication":{"enabled":state.authoring_backend.is_some() && state.store.is_some(),"source_coordinates":{"units":"mm","up_axis":"Z","handedness":"right"},"point_to_scene":"[x,z,-y]/1000","dependency_policy":"semantic_evidence_required_runtime_bindings_blocked","revert":"registered_publication","history_barrier":true},
        "scene_packages":{"schema":"forma.scene-package/1","enabled":state.workspace.is_some() && state.store.is_some(),"import_policy":"empty_workspace","max_bytes":crate::scene_package::MAX_PACKAGE},"asset_artifacts":{"registered_versions":true,"resolution_status":true,"formats":["binary_stl","forma.solid-asset/1","step","tree"]},"load_formats":["oi","native"],"operations":["set_instance_transform","create_region","set_region_bounds","undo","redo","set_dependency","remove_dependency","set_non_penetration","set_non_penetration_phase"],
        "region_frames":["scene","parent"],"physical_geometry_edits":false,"dependency_reconciliation":{"semantic_contract":"forma.semantics/1","runtime_adapter_available":false,"origin_change_policy":"reject"},
        "max_scenes":MAX_SCENES,"max_entities":MAX_ENTITIES,"max_assets":MAX_ASSETS,"max_commands_per_scene":MAX_COMMANDS,"max_body_bytes":MAX_BODY,
        "durable":state.store.is_some(),"active_simulation_supported":false,
        "asset_jobs":{"job_version":JOB_VERSION,"operations":["generate","edit"],"authoring_backend":state.authoring_backend,"executor_available":state.authoring_backend.is_some(),"supported_inputs":["forma.solid-asset/1"],"prompt_provider_available":false,"max_jobs":MAX_JOBS,"max_request_bytes":65536,"durable":state.store.is_some()}}),
    )
}
async fn load(
    State(state): State<AppState>,
    body: Result<Json<LoadScene>, JsonRejection>,
) -> ApiResult {
    let scene = match decode(body)? {
        LoadScene::Oi { scene_id, document } => {
            // Check collection sizes before core graph validation.
            for (key, maximum) in [("instances", MAX_ENTITIES), ("assets", MAX_ASSETS)] {
                if document[key].as_array().is_some_and(|a| a.len() > maximum) {
                    return Err(ApiError::new(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "ENTITY_LIMIT",
                        key,
                        "Too many entities",
                    ));
                }
            }
            forma_core::oi::import(&document.to_string(), &scene_id)
                .map_err(|e| ApiError::core(e, None))?
        }
        LoadScene::Native { document } => *document,
    };
    limits(&scene)?;
    let editor = Editor::new(scene).map_err(|e| ApiError::core(e, None))?;
    let mut scenes = state.scenes.lock().map_err(|_| poisoned())?;
    ensure_recovered(&state)?;
    let id = editor.scene().id.clone();
    if let Some(store) = &state.store {
        let saved = store.open_optional(&id).map_err(|e| storage_error(&e))?;
        let published = store
            .publications()
            .map_err(|e| storage_error(&e))?
            .iter()
            .any(|e| e.receipt.scene_id == id);
        // A client's cached snapshot is never an alternative durable authority,
        // even when this scene has only layout edits and no publications.
        if saved.as_ref().is_some_and(|saved| saved != editor.scene())
            || (published && saved.is_none())
        {
            return Err(ApiError::core(
                Error::new(
                    "REVISION_CONFLICT",
                    "scene",
                    "Reopen the durable scene before publishing or editing",
                ),
                None,
            ));
        }
    }
    if scenes.contains_key(&id) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "SCENE_EXISTS",
            "scene_id",
            "Scene already loaded; loading never replaces state or history",
        ));
    }
    if scenes.len() >= MAX_SCENES {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "SCENE_LIMIT",
            "scene_id",
            "Session scene limit reached",
        ));
    }
    let result = json!({"scene":editor.scene()});
    scenes.insert(
        id,
        Session {
            editor,
            commands: HashSet::new(),
        },
    );
    Ok(Json(result))
}
async fn snapshot(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult {
    let scenes = state.scenes.lock().map_err(|_| poisoned())?;
    ensure_recovered(&state)?;
    let session = scenes.get(&id).ok_or_else(missing)?;
    Ok(Json(json!({"scene":session.editor.scene()})))
}
async fn scene_capabilities(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult {
    let scenes = state.scenes.lock().map_err(|_| poisoned())?;
    ensure_recovered(&state)?;
    let session = scenes.get(&id).ok_or_else(missing)?;
    Ok(Json(
        json!({"host":http_host(&state).report(Some(&session.editor)),"capabilities":session.editor.capabilities(),"scene_revision":session.editor.scene().revision}),
    ))
}
async fn apply(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Result<Json<Command>, JsonRejection>,
) -> ApiResult {
    let command = decode(body)?;
    if command.scene_id != id {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "SCENE",
            "scene_id",
            "Path and command scene IDs differ",
        ));
    }
    let mut scenes = state.scenes.lock().map_err(|_| poisoned())?;
    ensure_recovered(&state)?;
    agent::allow_write(&state, &id)?;
    let session = scenes.get_mut(&id).ok_or_else(missing)?;
    if let Some(store) = &state.store {
        if store
            .publications()
            .map_err(|e| storage_error(&e))?
            .iter()
            .any(|e| e.receipt.scene_id == id && e.receipt.command_id == command.command_id)
        {
            return Err(ApiError::core(
                Error::new(
                    "COMMAND_ID_REUSED",
                    "command_id",
                    "ID reserved by a publication",
                ),
                Some(session.editor.scene().revision),
            ));
        }
    }
    let known = session.commands.contains(&command.command_id);
    if !known && session.commands.len() >= MAX_COMMANDS {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "COMMAND_LIMIT",
            "command_id",
            "Session command limit reached; save a snapshot before restarting",
        ));
    }
    if !known
        && matches!(
            &command.action,
            forma_core::edit::Operation::CreateRegion { .. }
        )
        && session.editor.scene().instances.len() + session.editor.scene().regions.len()
            >= MAX_ENTITIES
    {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ENTITY_LIMIT",
            "action",
            "Entity limit reached",
        ));
    }
    if let forma_core::edit::Operation::ReplaceOi { document } = &command.action {
        if document["instances"]
            .as_array()
            .is_some_and(|a| a.len() > MAX_ENTITIES)
            || document["assets"]
                .as_array()
                .is_some_and(|a| a.len() > MAX_ASSETS)
        {
            return Err(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "ENTITY_LIMIT",
                "document",
                "Too many entities",
            ));
        }
    }
    let command_id = command.command_id.clone();
    let receipt = session
        .editor
        .apply(command)
        .map_err(|e| ApiError::core(e, Some(session.editor.scene().revision)))?;
    session.commands.insert(command_id);
    Ok(Json(
        json!({"receipt":receipt,"scene_revision":session.editor.scene().revision}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveRequest {
    expected_scene_revision: u64,
}
fn storage_error(message: &str) -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "STORAGE",
        "data_dir",
        message,
    )
}
async fn save(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Result<Json<SaveRequest>, JsonRejection>,
) -> ApiResult {
    let request = decode(body)?;
    let store = state
        .store
        .as_ref()
        .ok_or_else(|| storage_error("Start service with --data-dir to enable persistence"))?;
    let scenes = state.scenes.lock().map_err(|_| poisoned())?;
    ensure_recovered(&state)?;
    let scene = scenes.get(&id).ok_or_else(missing)?.editor.scene();
    if request.expected_scene_revision != scene.revision {
        return Err(ApiError::core(
            Error::new(
                "REVISION_CONFLICT",
                "expected_scene_revision",
                "Refresh before saving",
            ),
            Some(scene.revision),
        ));
    }
    store.save(scene).map_err(|e| storage_error(&e))?;
    Ok(Json(json!({"scene_id":id,"saved_revision":scene.revision})))
}
async fn open_saved(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult {
    let store = state
        .store
        .as_ref()
        .ok_or_else(|| storage_error("Start service with --data-dir to enable persistence"))?;
    let scene = store.open(&id).map_err(|e| storage_error(&e))?;
    load(
        State(state),
        Ok(Json(LoadScene::Native {
            document: Box::new(scene),
        })),
    )
    .await
}

/// Commit a candidate ledger before exposing its outcome; fail closed on uncertain writes.
fn mutate_jobs(
    state: &AppState,
    mutation: impl FnOnce(&mut Jobs) -> Result<forma_core::jobs::Job, Error>,
) -> ApiResult {
    let mut runtime = state.jobs.lock().map_err(|_| poisoned())?;
    if runtime.recovery_required {
        return Err(job_recovery_required());
    }
    let mut candidate = runtime.ledger.clone();
    let job = mutation(&mut candidate).map_err(|e| ApiError::core(e, None))?;
    if candidate != runtime.ledger {
        if let Some(store) = &state.store {
            if let Err(error) = store.save_jobs(&candidate) {
                runtime.recovery_required = true;
                return Err(ApiError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "JOB_STORAGE",
                    "data_dir",
                    &format!("{error}; restart to recover the durable ledger before retrying"),
                ));
            }
        }
        runtime.ledger = candidate;
    }
    Ok(Json(json!({"job":job})))
}
fn job_recovery_required() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "JOB_RECOVERY_REQUIRED",
        "data_dir",
        "A job write failed; restart to reconcile disk state before reading or changing jobs",
    )
}
async fn submit_job(
    State(state): State<AppState>,
    body: Result<Json<JobRequest>, JsonRejection>,
) -> ApiResult {
    let request = decode(body)?;
    mutate_jobs(&state, |jobs| jobs.submit(request))
}
async fn get_job(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult {
    let runtime = state.jobs.lock().map_err(|_| poisoned())?;
    if runtime.recovery_required {
        return Err(job_recovery_required());
    }
    let job = runtime
        .ledger
        .get(&id)
        .map_err(|e| ApiError::core(e, None))?;
    Ok(Json(json!({"job":job})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelJob {}
async fn cancel_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Result<Json<CancelJob>, JsonRejection>,
) -> ApiResult {
    decode(body)?;
    mutate_jobs(&state, |jobs| jobs.cancel(&id))
}

fn ensure_recovered(state: &AppState) -> Result<(), ApiError> {
    if state.jobs.lock().map_err(|_| poisoned())?.recovery_required {
        Err(job_recovery_required())
    } else {
        Ok(())
    }
}

/// Serve only registered, exact-version artifacts under the configured workspace.
async fn asset_artifact(
    State(state): State<AppState>,
    Path((id, asset_id, version, kind)): Path<(String, String, u64, String)>,
) -> Result<Response, ApiError> {
    let scenes = state.scenes.lock().map_err(|_| poisoned())?;
    ensure_recovered(&state)?;
    let scene = scenes.get(&id).ok_or_else(missing)?.editor.scene();
    let asset = scene
        .assets
        .iter()
        .find(|a| a.id == asset_id && a.filesystem_version == Some(version))
        .ok_or_else(|| {
            ApiError::core(
                Error::new(
                    "REFERENCE",
                    "asset",
                    "Version is not registered in this scene",
                ),
                Some(scene.revision),
            )
        })?;
    let root = state
        .workspace
        .as_ref()
        .ok_or_else(|| storage_error("Asset workspace not configured"))?;
    let result = forma_core::jobs::AssetResult {
        asset: forma_core::jobs::AssetVersion { asset_id, version },
        source_digest: asset.source_digest.clone(),
        manifest_path: asset
            .manifest_path
            .clone()
            .ok_or_else(|| storage_error("Missing manifest"))?,
    };
    let bytes = artifacts::read_artifact(root, &result, &kind)
        .map_err(|e| ApiError::core(e, Some(scene.revision)))?;
    let content_type = if kind == "specification" || kind == "tree" {
        "application/json"
    } else {
        "application/octet-stream"
    };
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}
