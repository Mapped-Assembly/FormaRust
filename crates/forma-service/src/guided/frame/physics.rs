//! Generate a standalone machine from a completed, verified CAD journal.
use super::{digest, read_file, Filesystem, Planner, Result, Run, Session};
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
    let (_, session, bundle) = verified(source, dir, motion)?;
    let (report, files) = forma_core::guided::studio::package(&session, bundle, motion)?;
    publish(dest, |tmp| {
        for (name, contents) in files {
            fs::write(tmp.join(name), contents)?;
        }
        Ok(())
    })?;
    Ok(report)
}

fn verified(source: &Path, dir: &Path, motion: Motion) -> Result<(Run, Session, String)> {
    let path = dir.join("frame.json");
    let turn: Value = serde_json::from_slice(&fs::read(source)?)?;
    let run = Run::restore(&turn)?;
    if run.turn() != turn || !path.is_file() {
        return Err("Require a verified guided source and frame.json".into());
    }
    let session = Session::open(&run, &path, Planner::for_motion(&run, motion)?)?;
    let assembly = &session.frame;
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
    Ok((run, session, bundle))
}

/// Keep the parent immutable and publish only a fully reopened revision.
pub(in crate::guided) fn resize(args: &[String]) -> Result<()> {
    let [source, dir, output, id, axis, value] = args else {
        return Err("Expected guided resize SOURCE.json CAD_DIR NEW_DIR COMPONENT AXIS MM".into());
    };
    let (run, parent, _) = verified(Path::new(source), Path::new(dir), Motion::Inspection)?;
    let mut next = parent.resize(&run, id, axis, value.parse()?)?;
    publish(Path::new(output), |tmp| {
        let mut solids = Vec::new();
        for (i, part) in next.accepted.iter().enumerate() {
            let name = part["component"]["id"]
                .as_str()
                .ok_or("Missing component ID")?;
            let step = next.frame.step(i)?;
            fs::write(tmp.join(format!("{:03}-{name}.step", i + 1)), &step)?;
            next.journal.files.push(digest(step.as_bytes()));
            solids.push(step);
        }
        let bundle = next.frame.assemble(&solids)?;
        fs::write(tmp.join("assembly.step"), &bundle)?;
        next.journal.assembly_sha256 = Some(digest(bundle.as_bytes()));
        next.save(&tmp.join("frame.json"))?;
        let source = tmp.join("source.json");
        fs::write(&source, serde_json::to_vec_pretty(&run.turn())?)?;
        let (_, checked, exported) = verified(&source, tmp, Motion::Inspection)?;
        forma_core::guided::studio::package(&checked, exported, Motion::Inspection)?;
        Ok(())
    })?;
    println!("{}", next.snapshot()?);
    Ok(())
}

fn publish(dest: &Path, write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    if dest.try_exists()? {
        return Err("Use a new machine output directory".into());
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let tmp = tempfile::tempdir_in(parent)?;
    write(tmp.path())?;
    fs::rename(tmp.path(), dest)?;
    Ok(())
}
