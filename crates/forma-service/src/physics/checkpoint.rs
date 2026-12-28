//! Emit one self-contained native continuation, then stay paused until the
//! exporter closes its pipe. No dependence on a server or a replay process.
use super::*;
use std::io::{self, Write};

pub(super) fn capture(
    root: &Path,
    config: &Value,
    mut run: Execution,
    engine: &mut Engine,
    number: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let input: Value = serde_json::from_str(&line)?;
    let (runtime, guided) = if let Some(runtime) = input.get("runtime") {
        (runtime, input.get("guided").cloned())
    } else {
        (&input, None)
    };
    if runtime["native_mujoco"] != engine_version() {
        return Err("Native engine revision mismatch".into());
    }
    let mut files = BTreeMap::new();
    for name in ["machine-package.json", "task.json", "configuration.json"]
        .into_iter()
        .chain(
            config["artifacts"]
                .as_array()
                .ok_or("Missing assets")?
                .iter()
                .filter_map(|a| a["path"].as_str()),
        )
    {
        files.insert(name.to_owned(), std::fs::read(root.join(name))?);
    }
    let names = engine
        .feedback()
        .observations
        .into_keys()
        .collect::<Vec<_>>();
    let manifest = forma_core::html::live_manifest(&files, runtime, &names)?;
    run.pause_in_dwell(number, engine)?;
    let state = integration(engine)?;
    let id = guided
        .as_ref()
        .and_then(|t| t["run_id"].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let job = forma_core::portable::Job::new(id, guided, run.save_dwell(&manifest, state)?)?;
    job.verify_cad_source(&manifest)?;
    let checkpoint = job.write();
    println!("{}", json!({"manifest":manifest,"checkpoint":checkpoint}));
    io::stdout().flush()?;
    line.clear();
    io::stdin().read_line(&mut line)?;
    Ok(())
}

pub(super) fn integration(engine: &Engine) -> Result<Vec<f64>, Box<dyn std::error::Error>> {
    // SAFETY: the engine owns this live data.
    if unsafe { (*engine.data).ncon } != 0 {
        return Err("Active contacts cannot be exported at this save point".into());
    }
    live_integration(engine)
}

// Live imports reconstruct all contacts and compare the complete solver state.
pub(super) fn live_integration(engine: &Engine) -> Result<Vec<f64>, Box<dyn std::error::Error>> {
    // SAFETY: same live, exclusively held engine, mask and size for both calls.
    unsafe {
        let mask = mjtState_mjSTATE_INTEGRATION as i32;
        let mut values = vec![0.; mj_stateSize(engine.model, mask) as usize];
        mj_getState(engine.model, engine.data, values.as_mut_ptr(), mask);
        Ok(values)
    }
}
