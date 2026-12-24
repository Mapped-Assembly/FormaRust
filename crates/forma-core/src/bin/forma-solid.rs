//! One-shot OpenForma backend. The caller owns a fresh staging directory.
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::process::ExitCode;

fn run() -> Result<(), String> {
    if std::env::args_os().len() != 1 {
        return Err("Expected a solid specification on stdin and no arguments".into());
    }
    let mut input = Vec::new();
    io::stdin()
        .take(65_537)
        .read_to_end(&mut input)
        .map_err(|e| e.to_string())?;
    if input.len() > 65_536 {
        return Err("Specification exceeds 64 KiB".into());
    }
    let asset = forma_core::workbench::solid_asset::author(&input)?;
    for (path, data) in [
        ("model.step", asset.step.as_bytes()),
        ("model.stl", asset.stl.as_slice()),
        ("model.tree.json", asset.tree.as_bytes()),
    ] {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .and_then(|mut f| f.write_all(data))
            .map_err(|e| format!("{path}: {e}"))?;
    }
    println!("{}", asset.receipt);
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("forma-solid: {message}");
            ExitCode::FAILURE
        }
    }
}
