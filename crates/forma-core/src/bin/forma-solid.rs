//! One-shot OpenForma backend. The caller owns a fresh staging directory.
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::process::ExitCode;

fn run() -> Result<(), String> {
    let features = std::env::args_os().len() == 2
        && std::env::args_os().nth(1).is_some_and(|s| s == "features");
    let generate = std::env::args_os().len() == 2
        && std::env::args_os().nth(1).is_some_and(|s| s == "generate");
    if !generate && !features && std::env::args_os().len() != 1 {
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
    if generate {
        let (step, report) = forma_core::workbench::generators::generate(&input)?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open("model.step")
            .and_then(|mut f| f.write_all(step.as_bytes()))
            .map_err(|e| e.to_string())?;
        println!("{report}");
        return Ok(());
    }
    if features {
        let scene = forma_core::workbench::editable::apply(
            &mut Default::default(),
            0,
            std::str::from_utf8(&input).map_err(|e| e.to_string())?,
        )?;
        println!("{scene}");
        return Ok(());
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
