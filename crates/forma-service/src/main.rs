//! Bootstrap service boundary: validated stdin/stdout conversion, not an HTTP server.
use std::io::{self, Read};

/// Convert a source scene or validate an existing snapshot without mutating external state.
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let valid = matches!(args.as_slice(), [mode, _] if mode == "import-oi")
        || matches!(args.as_slice(), [mode] if mode == "validate");
    if !valid {
        return Err("Usage: forma-service import-oi <scene-id> | validate (JSON on stdin)".into());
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
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
