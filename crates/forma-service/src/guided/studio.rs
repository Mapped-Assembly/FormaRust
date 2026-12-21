//! Loopback Studio. The browser never supplies a path, executable or model URL.
use super::{atomic_write, drive_with, frame, infer, save, Outcome, Result, Run};
use axum::{
    extract::{DefaultBodyLimit, Path as Param, Request, State},
    http::{header, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use forma_core::guided::cad::constraints::Motion;
use fs2::FileExt;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

struct Studio {
    root: PathBuf,
    assets: PathBuf,
    model: String,
    port: u16,
    host: String,
    busy: std::sync::Mutex<Option<Uuid>>,
}
type Shared = Arc<Studio>;
type Api<T> = std::result::Result<T, (StatusCode, String)>;
fn invalid(e: impl ToString) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, e.to_string())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Brief {
    brief: String,
    motion: Option<Motion>,
}

fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn write(path: &Path, v: Value) -> Result<()> {
    atomic_write(path, &serde_json::to_vec_pretty(&v)?)
}

fn select(s: &Studio, brief: &str) -> Result<Motion> {
    let task = json!({"kind":"motion","inputs":{"brief":brief},"findings":[],
        "instructions":"Choose the requested machine test. linear = a translating carriage on a fixed bed. index = a rotating table on a stationary base. inspection = rotate an entire rigid product for inspection. unsupported = any other moving mechanism, including multi-axis systems. Return only the matching motion.",
        "response_schema":{"type":"object","properties":{"motion":{"type":"string","enum":["linear","index","inspection","unsupported"]}},"required":["motion"],"additionalProperties":false}});
    match infer(s.port, &s.model, 90, &task)? {
        Outcome::Answer(a) if a["motion"] == "unsupported" => {
            Err("Unsupported mechanism. Choose a single-axis stage or rigid inspection.".into())
        }
        Outcome::Answer(a) => Ok(serde_json::from_value(a["motion"].clone())?),
        _ => Err("No valid motion selection. Check the local model and resume.".into()),
    }
}

// Narrow only missing dimensions. Fixed dimensions stay with the guided validator.
fn envelope(motion: Motion, action: &mut Value) {
    if action["kind"] != "refine_specification" {
        return;
    }
    let support = action["inputs"]["supports"]
        .as_object()
        .and_then(|m| m.values().next())
        .cloned();
    let fields = &mut action["response_schema"]["properties"];
    if fields.get("material").is_some() {
        fields["material"] = json!({"type":"string","enum":["steel","aluminum","brass","nylon"]});
    }
    if motion == Motion::Inspection {
        return;
    }
    if let Some(parent) = support {
        if let Some(t) = parent["dimensions_mm"]["thickness"].as_f64() {
            if fields.get("thickness_mm").is_some() {
                fields["thickness_mm"] = json!({"type":"number","enum":[t*0.5,t,t*1.5,t*2.]});
            }
        }
        for axis in ["width", "height"] {
            let key = format!("{axis}_mm");
            if let Some(size) = parent["dimensions_mm"][axis].as_f64().filter(|v| *v >= 10.) {
                if fields.get(&key).is_some() {
                    fields[&key] = json!({"type":"number","enum":[(size*0.5).floor(),(size*0.65).floor(),(size*0.75).floor()]});
                    if axis == "width" {
                        fields["mount_width_mm"] = json!({"type":"number","enum":[(size*0.25).floor(),(size*0.5).floor()]});
                    }
                }
            }
        }
    }
}

// A single centered guide replaces the first face mate at the home pose.
fn constrain(motion: Motion, index: usize, action: &mut Value) {
    let source = action["inputs"]["source"]
        .as_str()
        .unwrap_or("")
        .to_lowercase();
    let cut = ["pocket", "opening", "cut", "slot", "hole", "window"]
        .iter()
        .any(|word| source.contains(word));
    let fields = &mut action["response_schema"]["properties"];
    if motion != Motion::Inspection && index == 1 {
        if let Some(parents) = fields["mates"]["properties"].as_object_mut() {
            for mate in parents.values_mut() {
                *mate = json!({"type":"object","properties":{"parent_face":{"type":"string","enum":["top"]},"child_face":{"type":"string","enum":["bottom"]}},"required":["parent_face","child_face"],"additionalProperties":false});
            }
        }
    }
    if !cut {
        fields["features"] = json!({"enum":[[]]});
        action["inputs"]
            .as_object_mut()
            .unwrap()
            .remove("suggested_cut");
        action["instructions"]=json!("Use solid stock. Copy the mounting face from the source, defaulting to the parent top. Omit unrequested offsets and turns.");
    }
}

fn build(s: &Studio, dir: &Path) -> Result<()> {
    let meta = read(&dir.join("brief.json"))?;
    let policy = dir.join("motion.json");
    if !policy.exists() {
        let motion = if meta["motion"].is_null() {
            select(s, meta["brief"].as_str().ok_or("Missing brief")?)?
        } else {
            serde_json::from_value(meta["motion"].clone())?
        };
        write(&policy, json!(motion))?;
    }
    let motion = serde_json::from_value(read(&policy)?)?;
    let source = dir.join("source.json");
    let parts = dir.join("parts");
    let mut run = Run::restore(&read(&source)?)?;
    let port = s.port.to_string();
    drive_with(
        &mut run,
        &[port.clone(), s.model.clone(), "90".into()],
        |r| save(&source, r),
        |action| envelope(motion, action),
    )?;
    frame::assemble(
        "constraints",
        &[
            source.to_str().ok_or("Invalid workspace path")?.into(),
            parts.to_str().ok_or("Invalid parts path")?.into(),
            port,
            s.model.clone(),
        ],
        |index, action| constrain(motion, index, action),
    )?;
    frame::physics::compile(&source, &parts, &dir.join("machine"), motion)?;
    Ok(())
}

fn launch(s: Shared, id: Uuid, brief: Option<Brief>) -> Api<Json<Value>> {
    let dir = s.root.join(id.to_string());
    {
        let mut active = s.busy.lock().unwrap();
        if active.is_some() {
            return Err((StatusCode::CONFLICT, "A build is already running.".into()));
        }
        if let Some(b) = brief {
            let text = b.brief.trim();
            if text.is_empty() || text.len() > 4096 {
                return Err(invalid("Enter 1–4096 bytes of design text."));
            }
            let run = Run::new(&id.to_string(), text, 4).map_err(invalid)?;
            fs::create_dir(&dir).map_err(invalid)?;
            save(&dir.join("source.json"), &run).map_err(invalid)?;
            write(
                &dir.join("brief.json"),
                json!({"brief":text,"motion":b.motion,"model":s.model}),
            )
            .map_err(invalid)?;
        } else if !dir.join("brief.json").is_file() || dir.join("machine").exists() {
            return Err(invalid("No interrupted build with that ID."));
        }
        write(&dir.join("error.json"), Value::Null).map_err(invalid)?;
        *active = Some(id);
    }
    tokio::spawn(async move {
        let state = s.clone();
        let path = dir.clone();
        let result =
            tokio::task::spawn_blocking(move || build(&state, &path).map_err(|e| e.to_string()))
                .await;
        let error = match result {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(e),
            Err(_) => Some("Build interrupted".into()),
        };
        if let Some(message) = error {
            let _ = write(&dir.join("error.json"), json!(message));
        }
        *s.busy.lock().unwrap() = None;
    });
    Ok(Json(json!({"id":id.to_string()})))
}
async fn start(State(s): State<Shared>, Json(b): Json<Brief>) -> Api<Json<Value>> {
    launch(s, Uuid::new_v4(), Some(b))
}
fn parse(id: &str) -> Api<Uuid> {
    Uuid::parse_str(id).map_err(invalid)
}
async fn resume(State(s): State<Shared>, Param(id): Param<String>) -> Api<Json<Value>> {
    launch(s, parse(&id)?, None)
}
async fn history(State(s): State<Shared>) -> Api<Json<Value>> {
    let mut list = vec![];
    for entry in fs::read_dir(&s.root).map_err(invalid)?.flatten() {
        let Ok(id) = parse(&entry.file_name().to_string_lossy()) else {
            continue;
        };
        if let Ok(meta) = read(&entry.path().join("brief.json")) {
            list.push(json!({"id":id.to_string(),"brief":meta["brief"]}));
        }
    }
    Ok(Json(json!({"model":s.model,"port":s.port,"projects":list})))
}
async fn status(State(s): State<Shared>, Param(id): Param<String>) -> Api<Json<Value>> {
    let id = parse(&id)?;
    let dir = s.root.join(id.to_string());
    let busy = *s.busy.lock().unwrap() == Some(id);
    let meta = read(&dir.join("brief.json")).map_err(invalid)?;
    let src = read(&dir.join("source.json")).map_err(invalid)?;
    let cad = read(&dir.join("parts/frame.json")).unwrap_or_default();
    let motion = read(&dir.join("motion.json")).unwrap_or_default();
    let error = read(&dir.join("error.json")).unwrap_or_default();
    let done = dir.join("machine/task.json").is_file();
    Ok(Json(
        json!({"id":id.to_string(),"brief":meta["brief"],"model":meta["model"],"motion":motion,"busy":busy,"done":done,"error":error,
        "task":src["next_action"]["task_id"],"findings":src["next_action"]["findings"],"parts":src["decomposition"]["components"],
        "accepted":cad["accepted"],"feature":cad["next"]["task_id"],"cad_findings":cad["findings"],
        "exhausted":src["status"]=="exhausted"||cad["remaining_attempts"]==0,
        "attempts":src["continuation"]["state"]["attempts"].as_array().map_or(0,Vec::len)+cad["state"]["attempts"].as_array().map_or(0,Vec::len)}),
    ))
}

fn file(path: PathBuf) -> Api<Response> {
    let mime = match path.extension().and_then(|e| e.to_str()) {
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json",
        Some("step") => "application/step",
        _ => "application/octet-stream",
    };
    let bytes = fs::read(path).map_err(|_| (StatusCode::NOT_FOUND, "Missing artifact".into()))?;
    Ok(([(header::CONTENT_TYPE, mime)], bytes).into_response())
}
async fn artifact(
    State(s): State<Shared>,
    Param((id, name)): Param<(String, String)>,
) -> Api<Response> {
    let dir = s.root.join(parse(&id)?.to_string());
    match name.as_str() {
        "source.json" | "brief.json" => file(dir.join(name)),
        "frame.json" => file(dir.join("parts").join(name)),
        "machine-package.json"
        | "task.json"
        | "configuration.json"
        | "model.xml"
        | "assembly.step"
        | "cad.json" => file(dir.join("machine").join(name)),
        _ => Err(invalid("Unknown artifact")),
    }
}
const MODULES: [&str; 7] = [
    "index.js",
    "worker.js",
    "integration-state.js",
    "pkg/forma_wasm.js",
    "pkg/forma_wasm_bg.wasm",
    "node_modules/@mujoco/mujoco/mujoco.js",
    "node_modules/@mujoco/mujoco/mujoco.wasm",
];
async fn module(State(s): State<Shared>, Param(name): Param<String>) -> Api<Response> {
    if !MODULES.contains(&name.as_str()) {
        return Err(invalid("Unknown module"));
    }
    if name == "index.js" {
        let text = fs::read_to_string(s.assets.join(name))
            .map_err(invalid)?
            .replace(
                "'@mujoco/mujoco'",
                "'./node_modules/@mujoco/mujoco/mujoco.js'",
            );
        return Ok(([(header::CONTENT_TYPE, "text/javascript")], text).into_response());
    }
    file(s.assets.join(name))
}

fn denied(s: &Studio, req: &Request) -> bool {
    let value = |name| req.headers().get(name).and_then(|v| v.to_str().ok());
    value(header::HOST) != Some(s.host.as_str())
        || (req.method() == Method::POST
            && value(header::ORIGIN) != Some(format!("http://{}", s.host).as_str()))
}
async fn local(State(s): State<Shared>, req: Request, next: Next) -> Response {
    if denied(&s, &req) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // MuJoCo 4.1.0 Emscripten builds its JS invocation wrappers dynamically.
    // Allow that only in the pinned worker, never in the document.
    let worker = req.uri().path() == "/runtime/worker.js";
    let mut response = next.run(req).await;
    let h = response.headers_mut();
    h.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    h.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    let policy = if worker {
        "default-src 'self'; script-src 'self' 'unsafe-eval'; object-src 'none'"
    } else {
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'"
    };
    h.insert(header::CONTENT_SECURITY_POLICY, policy.parse().unwrap());
    response
}
/// Start a single-user local workspace over the existing guided journals.
pub(crate) async fn serve(args: &[String]) -> Result<()> {
    let [root, engine, model, rest @ ..] = args else {
        return Err("studio WORKSPACE MODEL_PORT MODEL [WEB_PORT [BROWSER_DIR]]".into());
    };
    let port = engine.parse::<u16>()?;
    let http = rest
        .first()
        .map(|v| v.parse::<u16>())
        .transpose()?
        .unwrap_or(0);
    if port == 0 || model.trim().is_empty() || rest.len() > 2 {
        return Err("Invalid Studio arguments".into());
    }
    let assets = rest
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| "bindings/browser".into());
    for f in MODULES {
        if !assets.join(f).is_file() {
            return Err(format!(
                "Missing {f}. Run scripts/studio.sh to build the browser runtime."
            )
            .into());
        }
    }
    fs::create_dir_all(root)?;
    let root = fs::canonicalize(root)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(root.join(".studio.lock"))?;
    lock.try_lock_exclusive().map_err(|_| "Workspace in use")?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", http)).await?;
    let host = listener.local_addr()?.to_string();
    let s = Arc::new(Studio {
        root,
        assets,
        model: model.clone(),
        port,
        host: host.clone(),
        busy: Default::default(),
    });
    let app = Router::new()
        .route(
            "/",
            get(|| async {
                axum::response::Html(include_str!("../../../../bindings/studio/index.html"))
            }),
        )
        .route(
            "/app.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../../../../bindings/studio/app.js"),
                )
            }),
        )
        .route(
            "/viewer.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../../../../bindings/studio/viewer.js"),
                )
            }),
        )
        .route(
            "/style.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    include_str!("../../../../bindings/studio/style.css"),
                )
            }),
        )
        .route("/runtime/{*name}", get(module))
        .route("/jobs", get(history).post(start))
        .route("/jobs/{id}", get(status))
        .route("/jobs/{id}/resume", post(resume))
        .route("/jobs/{id}/{name}", get(artifact))
        .layer(DefaultBodyLimit::max(16384))
        .layer(middleware::from_fn_with_state(s.clone(), local))
        .with_state(s);
    println!("Forma Studio  http://{host}");
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn propose_only_missing_dimensions() {
        let mut action = json!({
            "kind":"refine_specification",
            "inputs":{"fixed":{"width_mm":45},"supports":{"bed":{
                "dimensions_mm":{"width":120,"height":80,"thickness":12}
            }}},
            "response_schema":{"properties":{"height_mm":{},"thickness_mm":{},"mount_width_mm":{}}}
        });
        envelope(Motion::Linear, &mut action);
        let fields = &action["response_schema"]["properties"];
        assert!(fields.get("width_mm").is_none());
        assert_eq!(fields["height_mm"]["enum"], json!([40., 52., 60.]));
        assert_eq!(action["inputs"]["fixed"]["width_mm"], 45);
    }

    #[test]
    fn only_first_moving_mate_is_constrained() {
        let original = json!({
            "inputs":{"source":"carriage","suggested_cut":{}},
            "response_schema":{"properties":{
                "features":{"maxItems":5},"mates":{"properties":{"bed":{}}}
            }}
        });
        for (motion, i, lock) in [
            (Motion::Linear, 1, true),
            (Motion::Index, 1, true),
            (Motion::Inspection, 1, false),
            (Motion::Linear, 2, false),
        ] {
            let mut action = original.clone();
            constrain(motion, i, &mut action);
            let fields = &action["response_schema"]["properties"];
            assert_eq!(
                fields["mates"]["properties"]["bed"]["properties"]["parent_face"]["enum"]
                    == json!(["top"]),
                lock
            );
            assert_eq!(fields["features"]["enum"], json!([[]]));
            assert!(action["inputs"].get("suggested_cut").is_none());
        }
        let mut pocket = original;
        pocket["inputs"]["source"] = json!("carriage with pocket");
        constrain(Motion::Linear, 1, &mut pocket);
        assert_eq!(
            pocket["response_schema"]["properties"]["features"]["maxItems"],
            5
        );
    }
}
