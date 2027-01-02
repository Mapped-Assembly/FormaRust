//! CLI conversion and local HTTP entry point.
mod discovery;
mod guided;
mod http;
mod inventory;
#[cfg(feature = "mujoco")]
mod physics;
mod scene_package;
mod storage;
use std::{
    io::{self, Read, Write},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

/// Parse server options, bind loopback, and report the selected endpoint as one JSON line.
async fn serve(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut port = 0u16;
    let mut origins = Vec::new();
    let mut data_dir = None;
    #[cfg(feature = "compat-tests")]
    let mut python = None;
    #[cfg(not(feature = "compat-tests"))]
    let python = None;
    let mut workspace = None;
    let mut timeout = 300u64;
    let mut options = args.iter();
    while let Some(option) = options.next() {
        match option.as_str() {
            #[cfg(feature = "compat-tests")]
            "--openforma-python" => {
                python = Some(std::path::PathBuf::from(
                    options
                        .next()
                        .ok_or("--openforma-python requires an interpreter path")?,
                ))
            }
            "--asset-workspace" => {
                workspace = Some(std::path::PathBuf::from(
                    options
                        .next()
                        .ok_or("--asset-workspace requires a directory")?,
                ))
            }
            "--authoring-timeout" => {
                timeout = options
                    .next()
                    .ok_or("--authoring-timeout requires seconds")?
                    .parse()?
            }
            "--data-dir" => {
                data_dir = Some(std::path::PathBuf::from(
                    options.next().ok_or("--data-dir requires a directory")?,
                ))
            }
            "--port" => port = options.next().ok_or("--port requires a number")?.parse()?,
            "--allow-origin" => {
                let value = options.next().ok_or("--allow-origin requires an origin")?;
                http::validate_origin(value)?;
                origins.push(value.clone());
            }
            _ => return Err(format!("Unknown serve option: {option}").into()),
        }
    }
    if (python.is_some() && workspace.is_none()) || timeout == 0 || timeout > 3600 {
        return Err("Invalid authoring workspace or timeout (expected 1–3600 seconds)".into());
    }
    if workspace.is_some() && data_dir.is_none() {
        return Err("Authoring requires --data-dir for durable job recovery".into());
    }
    let shutdown = Arc::new(AtomicBool::new(false));
    let executor = workspace.map(|workspace| http::ExecutorConfig {
        python,
        workspace,
        timeout: std::time::Duration::from_secs(timeout),
        shutdown: shutdown.clone(),
    });
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| {
            format!("Cannot bind 127.0.0.1:{port}: {e}; use --port 0 for an available port")
        })?;
    let actual_port = listener.local_addr()?.port();
    let store = data_dir.map(storage::Store::new).transpose()?;
    let jobs = store
        .as_ref()
        .map(storage::Store::recover_jobs)
        .transpose()?
        .unwrap_or_default();
    let (app, worker, stop_agent) = http::router(actual_port, origins, store, jobs, executor);
    println!(
        "{}",
        serde_json::json!({"status":"ready","endpoint":format!("http://127.0.0.1:{actual_port}"),"protocol_version":"1"})
    );
    io::stdout().flush()?;
    let signal_shutdown = shutdown.clone();
    let result = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            #[cfg(unix)]
            {
                let mut term =
                    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                        .expect("SIGTERM handler");
                tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
            }
            #[cfg(not(unix))]
            {
                let _ = tokio::signal::ctrl_c().await;
            }
            signal_shutdown.store(true, Ordering::Relaxed);
        })
        .await;
    shutdown.store(true, Ordering::Relaxed);
    stop_agent();
    if let Some(worker) = worker {
        let _ = worker.join();
    }
    result?;
    Ok(())
}

/// Preserve the existing import/validation CLI while exposing the service.
async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1
        && matches!(
            args[0].as_str(),
            "capabilities" | "negotiate" | "scene-session"
        )
    {
        return discovery::run(&args[0]);
    }
    #[cfg(feature = "mujoco")]
    if args == ["electromechanical"] {
        return physics::drive::cli();
    }
    #[cfg(feature = "mujoco")]
    if args.first().is_some_and(|op| op == "spacer-cell") {
        return physics::spacer::cli(&args[1..]);
    }
    #[cfg(feature = "mujoco")]
    if args.first().is_some_and(|op| op == "cad-machine") {
        return physics::cad_machine::cli(&args[1..]);
    }
    if args == ["prepare-instance-cad"] {
        let mut input = String::new();
        io::stdin().take(1_048_577).read_to_string(&mut input)?;
        println!(
            "{}",
            forma_core::workbench::instance_asset::prepare(&input)?
        );
        return Ok(());
    }
    if args == ["assembly"] {
        let mut input = String::new();
        io::stdin().take(1_048_577).read_to_string(&mut input)?;
        if input.len() > 1_048_576 {
            return Err("Assembly input exceeds 1 MiB".into());
        }
        println!("{}", forma_core::workbench::assembly_transaction(&input)?);
        return Ok(());
    }
    if args.len() == 2 && args[0] == "inspect-cad" {
        let mut bytes = Vec::new();
        io::stdin().take(16_777_217).read_to_end(&mut bytes)?;
        if bytes.len() > 16_777_216 {
            return Err("CAD input exceeds 16 MiB".into());
        }
        let query = std::fs::read_to_string(&args[1])?;
        println!(
            "{}",
            forma_core::workbench::inspection::inspect(&bytes, &query)?
        );
        return Ok(());
    }
    #[cfg(feature = "mujoco")]
    if args.len() == 3 && args[0] == "asset-slide" {
        let mut input = String::new();
        io::stdin().read_to_string(&mut input)?;
        let scene = forma_core::Scene::from_json(&input)?;
        println!(
            "{}",
            physics::asset_slide::simulate(args[1].as_ref(), &scene, &args[2])?
        );
        return Ok(());
    }
    if args.len() == 3 && args[0] == "stage-solid" {
        return http::native::worker(args[1].as_ref(), args[2].as_ref());
    }
    if args.first().is_some_and(|s| s == "studio") {
        return guided::studio::serve(&args[1..]).await;
    }
    if args.first().is_some_and(|s| s == "guided") {
        return guided::cli(&args[1..]);
    }
    if args.first().is_some_and(|s| s == "package") {
        return scene_package::cli(&args[1..]).map_err(Into::into);
    }
    if args.first().is_some_and(|s| s == "serve") {
        return serve(&args[1..]).await;
    }
    #[cfg(feature = "mujoco")]
    if args.first().is_some_and(|s| s == "live") {
        return physics::live::cli(&args[1..]);
    }
    if args.first().is_some_and(|s| s == "interactive") {
        #[cfg(feature = "mujoco")]
        {
            return physics::interactive(&args[1..]);
        }
        #[cfg(not(feature = "mujoco"))]
        {
            return Err("Build forma-service with --features mujoco for native execution".into());
        }
    }
    if args.first().is_some_and(|s| {
        matches!(
            s.as_str(),
            "execute" | "guarded" | "stream" | "rolling" | "job" | "navigate"
        )
    }) {
        #[cfg(feature = "mujoco")]
        {
            if args[0] == "guarded" {
                return physics::guarded::run(&args[1..]);
            }
            if args[0] == "job" {
                return physics::job(&args[1..]);
            }
            if args[0] == "navigate" {
                return physics::navigation::run(&args[1..]);
            }
            if args[0] == "rolling" {
                return physics::rolling(&args[1..]);
            }
            if args[0] == "stream" {
                return physics::stream(&args[1..]);
            }
            return physics::execute(&args[1..]);
        }
        #[cfg(not(feature = "mujoco"))]
        {
            return Err("Build forma-service with --features mujoco for native execution".into());
        }
    }
    if args.len() == 2 && matches!(args[0].as_str(), "inventory" | "schedule") {
        return inventory::run(std::path::Path::new(&args[1]), args[0] == "schedule");
    }
    if args.as_slice() == ["factory"] {
        let mut input = String::new();
        io::stdin().read_to_string(&mut input)?;
        println!("{}", forma_core::factory::run_json(&input));
        return Ok(());
    }
    if args.as_slice() == ["audit-lifecycle"] {
        let mut input = String::new();
        io::stdin().read_to_string(&mut input)?;
        println!("{}", forma_core::lifecycle::audit_json(&input)?);
        return Ok(());
    }
    if args.as_slice() == ["plan-production"] {
        let order: forma_core::production::Order = serde_json::from_reader(io::stdin().lock())?;
        println!("{}", serde_json::to_string(&order.plan()?)?);
        return Ok(());
    }
    if args.as_slice() == ["eco-verify"] {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Evidence {
            request: forma_core::eco::EvaluationRequest,
            result: serde_json::Value,
        }
        let evidence: Evidence = serde_json::from_reader(io::stdin().lock())?;
        // The reference input is supplied independently, never taken from the claim.
        let request = evidence.request;
        let measured = request.document.evaluate(request.scene.as_ref())?;
        if measured != evidence.result {
            return Err("ECO_MISMATCH: evidence differs from the recomputed study".into());
        }
        println!(
            "{}",
            serde_json::json!({"verified":true,"study_id": request.document.id})
        );
        return Ok(());
    }
    if args.as_slice() == ["eco-evaluate"] {
        let mut input = String::new();
        io::stdin().read_to_string(&mut input)?;
        let request: forma_core::eco::EvaluationRequest = serde_json::from_str(&input)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&request.document.evaluate(request.scene.as_ref())?)?
        );
        return Ok(());
    }
    if args.as_slice() == ["surface-revision"] {
        let surface: forma_core::non_penetration::Surface =
            serde_json::from_reader(io::stdin().lock())?;
        println!("{}", surface.revision());
        return Ok(());
    }
    if args.as_slice() == ["verify-sweep"] {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Trial {
            scene: forma_core::Scene,
            request: forma_core::non_penetration::sweep::SweepRequest,
        }
        let trial: Trial = serde_json::from_reader(io::stdin().lock())?;
        let report = trial
            .scene
            .verify_sweep(&trial.request)
            .map_err(|e| serde_json::to_string(&e).expect("serializable diagnostic"))?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        if !report.path_verified {
            return Err("Full requested sweep was not verified".into());
        }
        return Ok(());
    }
    if args.as_slice() == ["check-fit"] {
        let scene: forma_core::Scene = serde_json::from_reader(io::stdin().lock())?;
        let report = scene
            .compile_non_penetration()
            .map_err(|e| serde_json::to_string(&e).expect("serializable diagnostic"))?
            .ok_or("Scene has no non_penetration policy")?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    let valid = matches!(args.as_slice(), [mode, _] if mode == "import-oi")
        || matches!(args.as_slice(), [mode] if mode == "validate");
    if !valid {
        return Err("Usage: forma-service serve [--port 0] [--allow-origin http://localhost:5173] | import-oi <scene-id> | validate | check-fit | verify-sweep | surface-revision | inventory <directory> | schedule <directory> | factory | audit-lifecycle | plan-production | eco-evaluate | eco-verify | package export/import (see docs/native-scene-packages.md) | execute or stream <package.json> <task.json> | guarded <package.json> <task.json> <guard.json> | navigate <configuration.json> <request.json> | rolling new or resume <package.json> <tasks.json> <directory>".into());
    }
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let scene = if args[0] == "import-oi" {
        forma_core::oi::import(&input, &args[1])?
    } else {
        forma_core::Scene::from_json(&input)?
    };
    println!("{}", scene.to_json()?);
    Ok(())
}
#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
