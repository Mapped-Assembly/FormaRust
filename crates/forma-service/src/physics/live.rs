//! Explicit native simulation continuation. Only verified inputs enter the MuJoCo VFS. Standalone exports never overwrite an existing file.
use super::live_slot::Slot;
use super::*;
use forma_core::{
    archive,
    execution::{
        instance::AgentCommand,
        live::{fork_checkpoint, read_inputs, Cursor},
    },
    live_checkpoint::LiveCheckpoint,
};
use std::{
    fs,
    io::{Read, Write},
};

pub(super) fn read(path: &Path, limit: usize) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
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
    if args.first().is_some_and(|arg| arg == "project") {
        return super::live_project::execute(&args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "html") {
        return super::live_html::export(&args[1..]);
    }
    let (reply, _) = execute(args, false)?;
    println!("{reply}");
    Ok(())
}

/// Reconstruct the source in a private native engine before embedding it.
pub(super) fn validated_world(path: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let (reply, bytes) = execute(&["inspect".into(), path.into()], true)?;
    if reply["status"] != "running" {
        return Err(
            "live html requires an in-flight move. Save with live move before completion.".into(),
        );
    }
    Ok(bytes)
}

type Restored = (
    Execution,
    Engine,
    Value,
    forma_core::observation::ObservationRequest,
);

/// Reconstruct only in a fresh engine, checking the full integration vector
/// before handing the owner to either CLI execution or an offline export.
pub(super) fn restore(
    files: &forma_core::execution::live::Files,
    cursor: Option<&Cursor>,
) -> Result<Restored, Box<dyn std::error::Error>> {
    let package = serde_json::from_slice(&files["machine-package.json"])?;
    let config = serde_json::from_slice(&files["configuration.json"])?;
    let observation: forma_core::observation::ObservationRequest =
        serde_json::from_slice(&files["observation.json"])?;
    let mut engine = Engine::from_inputs(files, &config)?;
    let dt = unsafe { (*engine.model).opt.timestep };
    let mut run =
        Execution::for_observation(&package, &config, dt, engine.feedback(), &observation)?;
    if let Some(cursor) = cursor {
        run.reconstruct_live(cursor, &mut engine)?;
        // SAFETY: the live model is valid. Size the prefixes before qvel and
        // qacc_warmstart from the compiled model, including any history.
        let (velocity, warmstart) = unsafe {
            (
                mj_stateSize(engine.model, mjtState_mjSTATE_QVEL as i32 - 1) as usize,
                mj_stateSize(engine.model, mjtState_mjSTATE_WARMSTART as i32 - 1) as usize,
            )
        };
        let values = cursor.verified_replay(
            &checkpoint::live_integration(&engine)?,
            &engine.metadata(),
            velocity,
            warmstart,
        )?;
        // SAFETY: exact vector length and all values verified against this engine.
        unsafe {
            mj_setState(
                engine.model,
                engine.data,
                values.as_ptr(),
                mjtState_mjSTATE_INTEGRATION as i32,
            );
        }
        cursor.verified_state(&checkpoint::live_integration(&engine)?)?;
    }
    Ok((run, engine, config, observation))
}

/// Use the same scoped, revision-checked goal for direct and project entry.
pub(super) fn submit_goal(
    run: &mut Execution,
    id: String,
    position: Value,
) -> Result<(), Box<dyn std::error::Error>> {
    let revision = run.runtime_revision().ok_or("Expected interactive run")?;
    let target = run.agent_command(AgentCommand::Attach {
        instance_id: id,
        nonce: uuid::Uuid::new_v4().to_string(),
        revision,
    })?;
    run.agent_command(serde_json::from_value(json!({"op":"goal","session_id":target["session_id"],"revision":revision,"position":position}))?)?;
    Ok(())
}

fn execute(
    args: &[String],
    for_html: bool,
) -> Result<(Value, Vec<u8>), Box<dyn std::error::Error>> {
    const USAGE:&str="live html [--expect-manifest PREVIOUS.json] SAVE KIT OUTPUT.html [VARIANT_SAVE] | live html --delivery PARENT BLOCKED RECOVERED PLAN.json KIT OUTPUT.html | live fork SAVE_OR_SLOT NEW_SAVE | live inventory SAVE NEW_SAVE | live import SAVE SLOT | live recover SLOT NEW_SAVE | live inspect|observe SAVE_OR_SLOT | live hold SAVE TICKS NEW_SAVE | live resume SAVE TICKS NEW_SAVE [--benchmark-out FILE] | live next SAVE TICKS NEW_SAVE | live move FOLDER_OR_SAVE INSTANCE POSITION_JSON TICKS NEW_SAVE";
    let [op, input, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let (rest, benchmark_out) = match rest {
        [_, save, flag, report] if op == "resume" && flag == "--benchmark-out" => {
            let path = Path::new(report);
            if path == Path::new(save) || path.try_exists()? {
                return Err("Use a separate, new file for --benchmark-out".into());
            }
            (&rest[..2], Some(path))
        }
        _ => (rest, None),
    };
    let (mut goal, steps, output) = match (op.as_str(), rest) {
        ("import", [_]) => (None, 0, None),
        ("recover" | "inventory" | "fork", [out]) => (None, 0, Some(out)),
        ("inspect" | "observe", []) => (None, 0, None),
        ("resume" | "next" | "hold", [steps, out]) => (None, steps.parse::<u64>()?, Some(out)),
        ("move", [id, position, steps, out]) => (
            Some((id.clone(), serde_json::from_str::<Value>(position)?)),
            steps.parse::<u64>()?,
            Some(out),
        ),
        _ => return Err(USAGE.into()),
    };
    let path = Path::new(input);
    let slot = op == "recover" || Slot::exists(path);
    let (files, cursor) = if !slot && path.is_dir() && goal.is_some() {
        let files = read_inputs(|name| crate::scene_package::read_file(path, name))?;
        (files, None)
    } else {
        let mut bytes = if slot {
            Slot::open(path, false)?.load(op == "recover")?
        } else {
            read(path, archive::MAX_PACKAGE)?
        };
        if op == "fork" {
            bytes = fork_checkpoint(&bytes, &uuid::Uuid::new_v4().simple().to_string())?;
        }
        let (files, checkpoint) = LiveCheckpoint::read(&bytes, for_html)?;
        match checkpoint {
            LiveCheckpoint::Machine(cursor) => (files, Some(*cursor)),
            LiveCheckpoint::Study(mut study) => {
                if !matches!(op.as_str(), "inspect" | "resume") || benchmark_out.is_some() || slot {
                    return Err("Use live inspect or live resume for this study".into());
                }
                study.advance(steps)?;
                let bytes = study.save()?;
                if let Some(out) = output {
                    publish(Path::new(out), &bytes)?;
                }
                return Ok((study.snapshot(), bytes));
            }
        }
    };
    if engine_version() != "4.1.0" {
        return Err("Requires MuJoCo 4.1.0".into());
    }
    let (mut run, mut engine, config, mut observation) = restore(&files, cursor.as_ref())?;
    if for_html {
        super::live_html::visible_geoms(&engine, config.get("live_program").is_some())?;
    }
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
    }
    if let Some((id, position)) = goal {
        submit_goal(&mut run, id, position)?;
    }
    if op == "observe" {
        observation.identity.runtime_revision = run.runtime_revision().ok_or("Missing revision")?;
        let mut observed = serde_json::to_value(observation.project_execution(&config, &run)?)?;
        let snapshot = run.snapshot();
        if let Some(lineage) = snapshot.get("lineage") {
            observed["run_id"] = snapshot["target"]["run_id"].clone();
            observed["lineage"] = lineage.clone();
        }
        return Ok((observed, Vec::new()));
    }
    // Execute a bounded sequence on this one owner, without a save or reload
    // between operations. The export is published before replies are emitted.
    let mut trace = Vec::new();
    let mut measurement = None;
    if op == "inventory" {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Input {
            Advance(u64),
            Request(String),
        }
        let inputs: Vec<Input> = serde_json::from_reader(std::io::stdin().lock())?;
        if inputs.is_empty() || inputs.len() > 1024 {
            return Err("Expected 1 to 1024 live inputs".into());
        }
        run.live_inventory(r#""inspect""#)?;
        for input in inputs {
            match input {
                Input::Advance(n) => run.advance_live(n, &mut engine)?,
                Input::Request(raw) => trace.push(run.live_inventory(&raw)?),
            }
        }
    } else if op == "hold" {
        if config.get("instance_controls").is_some() || config.get("cartesian").is_none() {
            return Err("Live hold requires an idle Cartesian workcell".into());
        }
        let dt = unsafe { (*engine.model).opt.timestep };
        if steps == 0 || steps > 100_000 || steps as f64 * dt > 2. {
            return Err("Hold requires 1 tick to 2 seconds".into());
        }
        for _ in 0..steps {
            run.wait(dt, &mut engine)?;
        }
    } else if let Some(path) = benchmark_out {
        // Time only the requested continuation, excluding reconstruction and
        // checkpoint I/O. A terminal receipt can stop motion before the limit.
        let mut cost = benchmark::Cost::default();
        let initial_time = run.time_s();
        let start = std::time::Instant::now();
        run.advance_live(
            steps,
            &mut benchmark::Measured {
                engine: &mut engine,
                cost: &mut cost,
            },
        )?;
        measurement = Some((path, cost, start.elapsed(), run.time_s() - initial_time));
    } else {
        run.advance_live(steps, &mut engine)?;
    }
    let bytes = run.save_live(files, checkpoint::live_integration(&engine)?, remaining)?;
    let (_, cursor) = Cursor::read(&bytes)?;
    if op == "import" {
        Slot::open(Path::new(&rest[0]), true)?.publish(&bytes)?;
    }
    if let Some(out) = output {
        publish(Path::new(out), &bytes)?;
    }
    if let Some((path, cost, wall, simulated)) = measurement {
        let metrics = cost.report(
            &json!(run.status()),
            run.timestep_s(),
            simulated,
            wall,
            &bytes,
        );
        publish(path, &serde_json::to_vec_pretty(&metrics)?)?;
    }
    let snapshot = run.snapshot();
    let mut result = json!({"factory":snapshot["factory"],"remaining":cursor.remaining(),"tick":cursor.tick(),"revision":run.runtime_revision(),"status":run.status(),"positions":snapshot["feedback"]["positions"],"receipts":snapshot["receipts"]});
    if let Some(program) = snapshot.get("program") {
        result["program"] = program.clone();
    }
    if let Some(id) = snapshot["target"].get("run_id") {
        result["run_id"] = id.clone();
    }
    if let Some(lineage) = snapshot.get("lineage") {
        result["lineage"] = lineage.clone();
        result["requests"] = snapshot["requests"].clone();
        for receipt in result["requests"].as_array_mut().unwrap() {
            if let Some(target) = receipt["target"].as_object_mut() {
                target.remove("session_id");
            }
        }
    }
    if op == "inventory" {
        result["inventory_replies"] = json!(trace);
    }
    Ok((result, bytes))
}

pub(super) fn publish(dest: &Path, bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut temp = tempfile::NamedTempFile::new_in(dest.parent().unwrap_or(Path::new(".")))?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(dest)?;
    Ok(())
}
