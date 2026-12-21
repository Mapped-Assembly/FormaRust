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
    let runtime: Value = serde_json::from_str(&line)?;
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
    let manifest = forma_core::html::live_manifest(&files, &runtime, &names)?;
    run.pause_in_dwell(number, engine)?;
    // SAFETY: same live, exclusively held engine, mask and size for both calls.
    let state = unsafe {
        if (*engine.data).ncon != 0 {
            return Err("Active contacts cannot be exported at this save point".into());
        }
        let mask = mjtState_mjSTATE_INTEGRATION as i32;
        let mut values = vec![0.; mj_stateSize(engine.model, mask) as usize];
        mj_getState(engine.model, engine.data, values.as_mut_ptr(), mask);
        values
    };
    let checkpoint = serde_json::to_string(&run.save_dwell(&manifest, state)?)?;
    println!("{}", json!({"manifest":manifest,"checkpoint":checkpoint}));
    io::stdout().flush()?;
    line.clear();
    io::stdin().read_line(&mut line)?;
    Ok(())
}
