//! Import only the inert data island. No script, URL, command or host from the
//! HTML file is evaluated. All paths are relative to a fresh staging directory.
use super::*;
use crate::guided::{atomic_write, drive};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use forma_core::{guided::Run, portable::Job};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Strings = BTreeMap<String, String>;

fn hash(raw: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(raw))
}
fn read(path: &Path) -> Result<String> {
    if fs::metadata(path)?.len() > 256 * 1024 * 1024 {
        return Err("Portable file exceeds 256 MiB".into());
    }
    Ok(fs::read_to_string(path)?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    modules: Strings,
    cases: Vec<Case>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    label: String,
    manifest: Value,
    files: Strings,
    checkpoint: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Store {
    manifest: Value,
    files: Strings,
    checkpoint: String,
}

impl Store {
    fn import(path: &Path) -> Result<Self> {
        const MARK: &str = r#"<script type="application/json" id="forma-data">"#;
        let html = read(path)?;
        let (_, body) = html.split_once(MARK).ok_or("Missing portable data")?;
        if body.contains(MARK) {
            return Err("Ambiguous portable data".into());
        }
        let (payload, _) = body
            .split_once("</script>")
            .ok_or("Incomplete portable data")?;
        let mut doc: Payload = serde_json::from_str(payload)?;
        if doc.cases.len() != 1 {
            return Err("Expected one portable case".into());
        }
        let c = doc.cases.pop().unwrap();
        let paths = [
            ("adapter", "runtime/index.js"),
            ("integration", "runtime/integration-state.js"),
            ("glue", "runtime/pkg/forma_wasm.js"),
            ("rust", "runtime/pkg/forma_wasm_bg.wasm"),
            ("engine", "runtime/node_modules/@mujoco/mujoco/mujoco.js"),
            ("physics", "runtime/node_modules/@mujoco/mujoco/mujoco.wasm"),
        ];
        let runtime = &c.manifest["runtime"];
        if c.label.is_empty()
            || doc.modules.len() != paths.len()
            || runtime["wasm_sha256"] != runtime["modules"]["runtime/pkg/forma_wasm_bg.wasm"]
        {
            return Err("Invalid runtime manifest".into());
        }
        for (name, file) in paths {
            let bytes = B64.decode(doc.modules.get(name).ok_or("Missing runtime module")?)?;
            if runtime["modules"][file] != hash(bytes) {
                return Err("Damaged runtime module".into());
            }
        }
        Ok(Self {
            files: c.files,
            manifest: c.manifest,
            checkpoint: String::from_utf8(B64.decode(c.checkpoint)?)?,
        })
    }

    fn checked(&self) -> Result<Job> {
        if self.manifest["checkpoint_sha256"] != hash(&self.checkpoint) {
            return Err("Damaged checkpoint".into());
        }
        let job = Job::read(&self.checkpoint)?;
        job.verify_cad_source(&self.manifest)?;
        Ok(job)
    }

    fn save(&mut self, path: &Path, job: &Job) -> Result<()> {
        self.checkpoint = job.write();
        self.manifest["checkpoint_sha256"] = json!(hash(&self.checkpoint));
        atomic_write(path, &serde_json::to_vec(self)?)
    }

    fn restore(&self, job: &Job) -> Result<(Engine, Execution)> {
        if self.manifest["files"].as_object().map(|v| v.len()) != Some(self.files.len()) {
            return Err("Incomplete project files".into());
        }
        let root = tempfile::tempdir()?;
        let mut files = BTreeMap::new();
        for (name, encoded) in &self.files {
            if name.contains([':', '\\']) || name.split('/').any(|p| matches!(p, "" | "." | "..")) {
                return Err("Unsafe project path".into());
            }
            let bytes = B64.decode(encoded)?;
            if self.manifest["files"][name] != hash(&bytes) {
                return Err("Project file digest mismatch".into());
            }
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, &bytes)?;
            files.insert(name.clone(), bytes);
        }
        let parse = |name: &str| -> Result<Value> {
            Ok(serde_json::from_slice(
                files.get(name).ok_or("Missing project input")?,
            )?)
        };
        let cfg = parse("configuration.json")?;
        let package = parse("machine-package.json")?;
        let task = parse("task.json")?;
        let engine = Engine::new(root.path(), &cfg)?;
        let initial = engine.feedback();
        let keys = initial.observations.keys().cloned().collect::<Vec<_>>();
        let mut manifest = self.manifest.clone();
        manifest
            .as_object_mut()
            .ok_or("Missing manifest")?
            .remove("checkpoint_sha256");
        let mut expected = forma_core::html::live_manifest(&files, &manifest["runtime"], &keys)?;
        // The original dwell exporter had no capabilities block. Preserve
        // those saves but verify the entire block when the exporter supplied it.
        if manifest.get("capabilities").is_none() {
            expected.as_object_mut().unwrap().remove("capabilities");
        }
        if manifest["runtime"]["native_mujoco"] != engine_version() || expected != manifest {
            return Err("Incompatible project manifest".into());
        }
        let mut run = Execution::new(
            &package,
            &task,
            &cfg,
            unsafe { (*engine.model).opt.timestep },
            initial,
        )?;
        let sim = job.simulation();
        let values = sim.integration();
        // SAFETY: size and mask come from this exact engine. Reinstall after
        // forward to retain the solver warm start. Neither operation steps time.
        unsafe {
            let spec = mjtState_mjSTATE_INTEGRATION as i32;
            if values.len() != mj_stateSize(engine.model, spec) as usize
                || values.iter().any(|v| !v.is_finite())
            {
                return Err("Invalid integration state".into());
            }
            mj_setState(engine.model, engine.data, values.as_ptr(), spec);
            mj_forward(engine.model, engine.data);
            mj_setState(engine.model, engine.data, values.as_ptr(), spec);
            for b in &engine.bindings {
                let control = sim.control(&b.id).ok_or("Missing saved control")?;
                if (*(*engine.data).ctrl.add(b.a) - control * b.factor).abs() > 1e-10 {
                    return Err("Controller and actuator disagree".into());
                }
            }
        }
        if checkpoint::integration(&engine)? != values {
            return Err("Incomplete integration restore".into());
        }
        run.restore_dwell(&manifest, sim.clone(), engine.feedback())?;
        Ok((engine, run))
    }
}

/// Native portable job CLI. Only an explicit run command can call a model.
pub fn job(args: &[String]) -> Result<()> {
    const USAGE: &str = "job import FILE.html JOB.json [--fork] | job show JOB.json | job run JOB.json PORT MODEL [TIMEOUT [CALLS]] | job simulate JOB.json";
    let (op, path, rest) = match args {
        [op, _html, dest, flags @ ..]
            if op == "import" && (flags.is_empty() || flags == ["--fork"]) =>
        {
            (op, dest, &args[1..])
        }
        [op, path, rest @ ..] if matches!(op.as_str(), "show" | "run" | "simulate") => {
            (op, path, rest)
        }
        _ => return Err(USAGE.into()),
    };
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(format!("{path}.lock"))?;
    lock.try_lock_exclusive().map_err(|_| "Portable job busy")?;
    let path = Path::new(path);
    let mut store: Store = if op == "import" {
        Store::import(Path::new(&rest[0]))?
    } else {
        serde_json::from_str(&read(path)?)?
    };
    let mut job = store.checked()?;
    let (mut engine, mut run) = store.restore(&job)?;
    let tick = job.simulation().tick();
    match op.as_str() {
        "import" => {
            let fork = rest.len() == 3;
            if path.try_exists()? {
                let previous: Store = serde_json::from_str(&read(path)?)?;
                if fork || !previous.checked()?.accepts(&job) {
                    return Err(
                        "Stale or divergent job. Import to a new file with --fork to keep both."
                            .into(),
                    );
                }
            }
            if fork {
                job.fork(uuid::Uuid::new_v4().to_string());
            }
            store.save(path, &job)?;
        }
        "show" if rest.is_empty() => {}
        "run" => {
            let mut guided = Run::restore(job.guided().ok_or("No guided turn")?)?;
            // An absent listener is not an attempted answer. Once dispatched,
            // the existing guided policy accounts for timeout/interruption.
            if !guided.completed() && (2..=4).contains(&rest.len()) {
                let port = rest[0].parse::<u16>()?;
                std::net::TcpStream::connect_timeout(
                    &([127, 0, 0, 1], port).into(),
                    std::time::Duration::from_secs(2),
                )
                .map_err(|_| "Local model unavailable. Checkpoint unchanged.")?;
            }
            drive(&mut guided, rest, |r| {
                job.advance(Some(r.turn()), job.simulation().clone())?;
                store.save(path, &job)
            })?;
        }
        "simulate" if rest.is_empty() => {
            if run.snapshot()["status"] != "completed" {
                run.start()?;
                while run.is_running() {
                    run.advance(0.02, &mut engine)?;
                }
                let sim = run.save_dwell(&store.manifest, checkpoint::integration(&engine)?)?;
                job.advance(job.guided().cloned(), sim)?;
                store.save(path, &job)?;
            }
        }
        _ => return Err(USAGE.into()),
    }
    println!(
        "{}",
        json!({"job":job,"restored_tick":tick,"report":run.snapshot(),"engine_version":engine_version()})
    );
    Ok(())
}
