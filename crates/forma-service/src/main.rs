//! CLI conversion and local HTTP entry point.
mod http;
mod storage;
use std::io::{self, Read, Write};

/// Parse server options, bind loopback, and report the selected endpoint as one JSON line.
async fn serve(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut port = 0u16;
    let mut origins = Vec::new();
    let mut data_dir = None;
    let mut options = args.iter();
    while let Some(option) = options.next() {
        match option.as_str() {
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
    let app = http::router(actual_port, origins, store, jobs);
    println!(
        "{}",
        serde_json::json!({"status":"ready","endpoint":format!("http://127.0.0.1:{actual_port}"),"protocol_version":"1"})
    );
    io::stdout().flush()?;
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

/// Preserve the existing import/validation CLI while exposing the service.
async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|s| s == "serve") {
        return serve(&args[1..]).await;
    }
    let valid = matches!(args.as_slice(), [mode, _] if mode == "import-oi")
        || matches!(args.as_slice(), [mode] if mode == "validate");
    if !valid {
        return Err("Usage: forma-service serve [--port 0] [--allow-origin http://localhost:5173] | import-oi <scene-id> | validate".into());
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
