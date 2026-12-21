//! Generate a standalone machine from a completed, verified CAD journal.
use super::{digest, read_file, Assembly, Filesystem, Planner, Result, Run, Session};
use forma_core::guided::cad::constraints::Motion;
use serde_json::Value;
use std::{fs, path::Path};

pub(in crate::guided) fn export(args: &[String]) -> Result<()> {
    let [source, cad, output] = args else {
        return Err("Expected guided physics SOURCE.json CAD_DIR NEW_MACHINE_DIR".into());
    };
    let report = compile(
        Path::new(source),
        Path::new(cad),
        Path::new(output),
        Motion::Inspection,
    )?;
    println!("{report}");
    Ok(())
}

pub(in crate::guided) fn compile(
    source: &Path,
    dir: &Path,
    dest: &Path,
    motion: Motion,
) -> Result<Value> {
    let path = dir.join("frame.json");
    let turn: Value = serde_json::from_slice(&fs::read(source)?)?;
    let run = Run::restore(&turn)?;
    if run.turn() != turn || !path.is_file() {
        return Err("Require a verified guided source and frame.json".into());
    }
    let session = Session::open(&run, &path, Planner::Constraints(Assembly::new(&run)?))?;
    let Planner::Constraints(assembly) = &session.frame else {
        unreachable!()
    };
    let journal = &session.journal;
    if journal.files.len() != session.accepted.len() || journal.assembly_sha256.is_none() {
        return Err("Incomplete STEP export".into());
    }
    // Regenerate from replayed feature decisions. Matching only the hashes in
    // the input journal would allow unrelated STEP geometry to be substituted.
    let mut solids = vec![];
    for (i, hash) in journal.files.iter().enumerate() {
        let id = session.accepted[i]["component"]["id"]
            .as_str()
            .ok_or("Missing part ID")?;
        let step = assembly.step(i)?;
        let file = dir.join(format!("{:03}-{id}.step", i + 1));
        if read_file(&file)?.as_ref() != Some(&step) || &digest(step.as_bytes()) != hash {
            return Err(format!("STEP mismatch for {id}").into());
        }
        solids.push(step);
    }
    let bundle = assembly.assemble(&solids)?;
    if read_file(&dir.join("assembly.step"))?.as_ref() != Some(&bundle)
        || Some(digest(bundle.as_bytes())) != journal.assembly_sha256
    {
        return Err("Assembly STEP mismatch".into());
    }
    let (report, files) = forma_core::guided::studio::package(&session, bundle, motion)?;
    if dest.try_exists()? {
        return Err("Use a new machine output directory".into());
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let tmp = tempfile::tempdir_in(parent)?;
    for (name, contents) in files {
        fs::write(tmp.path().join(name), contents)?;
    }
    fs::rename(tmp.path(), dest)?;
    Ok(report)
}
