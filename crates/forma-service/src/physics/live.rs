//! Explicit native simulation continuation. Only a fresh temporary directory
//! receives archive bytes. Existing files are never replaced.
use super::*;
use forma_core::{
    archive,
    execution::{
        instance::AgentCommand,
        live::{Cursor, Files, INPUTS},
    },
};
use std::{
    fs,
    io::{Read, Write},
};

fn read(path: &Path, limit: usize) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err("Live input exceeds limit".into());
    }
    Ok(bytes)
}

pub fn cli(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    const USAGE:&str="live inspect SAVE | live resume|next SAVE TICKS NEW_SAVE | live move FOLDER_OR_SAVE INSTANCE POSITION_JSON TICKS NEW_SAVE";
    let [op, input, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let (mut goal, steps, output) = match (op.as_str(), rest) {
        ("inspect", []) => (None, 0, None),
        ("resume" | "next", [steps, out]) => (None, steps.parse::<u64>()?, Some(out)),
        ("move", [id, position, steps, out]) => (
            Some((id.clone(), serde_json::from_str::<Value>(position)?)),
            steps.parse::<u64>()?,
            Some(out),
        ),
        _ => return Err(USAGE.into()),
    };
    if engine_version() != "4.1.0" {
        return Err("Requires MuJoCo 4.1.0".into());
    }
    let path = Path::new(input);
    let (files, cursor) = if path.is_dir() && goal.is_some() {
        let mut files = Files::new();
        for name in INPUTS {
            files.insert(name.into(), read(&path.join(name), archive::MAX_FILE)?);
        }
        (files, None)
    } else {
        let (files, cursor) = Cursor::read(&read(path, archive::MAX_PACKAGE)?)?;
        (files, Some(cursor))
    };
    let stage = tempfile::tempdir()?;
    fs::write(stage.path().join("model.xml"), &files["model.xml"])?;
    let package = serde_json::from_slice(&files["machine-package.json"])?;
    let config = serde_json::from_slice(&files["configuration.json"])?;
    let observation = serde_json::from_slice(&files["observation.json"])?;
    let mut engine = Engine::new(stage.path(), &config)?;
    let dt = unsafe { (*engine.model).opt.timestep };
    let mut run =
        Execution::for_observation(&package, &config, dt, engine.feedback(), &observation)?;
    let mut remaining = Vec::new();
    if let Some(cursor) = cursor {
        if goal.is_none() {
            remaining = cursor.remaining().to_vec();
        }
        if op == "next" {
            if remaining.is_empty() {
                return Err("No remaining steps".into());
            }
            goal = Some((
                cursor.last_instance().ok_or("Missing target")?.to_owned(),
                serde_json::to_value(remaining.remove(0))?,
            ));
        }
        run.reconstruct_live(&cursor, &mut engine)?;
        let values = cursor.verified_state(&checkpoint::integration(&engine)?)?;
        // SAFETY: exact vector length and all values verified against this engine.
        unsafe {
            mj_setState(
                engine.model,
                engine.data,
                values.as_ptr(),
                mjtState_mjSTATE_INTEGRATION as i32,
            );
        }
    }
    if let Some((id, position)) = goal {
        let revision = run.runtime_revision().ok_or("Expected interactive run")?;
        let target = run.agent_command(AgentCommand::Attach {
            instance_id: id,
            nonce: uuid::Uuid::new_v4().to_string(),
            revision,
        })?;
        run.agent_command(serde_json::from_value(json!({"op":"goal","session_id":target["session_id"],"revision":revision,"position":position}))?)?;
    }
    run.advance_live(steps, &mut engine)?;
    let bytes = run.save_live(files, checkpoint::integration(&engine)?, remaining)?;
    let (_, cursor) = Cursor::read(&bytes)?;
    if let Some(out) = output {
        let dest = Path::new(out);
        let mut temp = tempfile::NamedTempFile::new_in(dest.parent().unwrap_or(Path::new(".")))?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist_noclobber(dest)?;
    }
    let snapshot = run.snapshot();
    println!(
        "{}",
        json!({"factory":snapshot["factory"],"remaining":cursor.remaining(),"tick":cursor.tick(),"revision":run.runtime_revision(),"status":run.status(),"positions":snapshot["feedback"]["positions"],"receipts":snapshot["receipts"]})
    );
    Ok(())
}
