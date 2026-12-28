//! Trusted simulation experiment only. Never exposed as a world import.
use super::*;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn integration(engine: &Engine) -> Vec<f64> {
    // SAFETY: query and fill from the same live engine with the same mask.
    unsafe {
        let spec = mjtState_mjSTATE_INTEGRATION as i32;
        let mut values = vec![0.; mj_stateSize(engine.model, spec) as usize];
        mj_getState(engine.model, engine.data, values.as_mut_ptr(), spec);
        values
    }
}

pub(super) fn capture(engine: &Engine, run: &Execution, pin: &str) -> Result<Value> {
    Ok(
        json!({"engine":engine_version(),"state":integration(engine),
        "boundary":run.locator_boundary(pin)?}),
    )
}

pub(super) fn restore(
    engine: &mut Engine,
    run: &mut Execution,
    pin: &str,
    path: &str,
) -> Result<()> {
    let saved: Value = serde_json::from_slice(&live::read(Path::new(path), 2_000_000)?)?;
    let state: Vec<f64> = serde_json::from_value(saved["state"].clone())?;
    if engine_version() != "4.1.0"
        || saved["engine"] != engine_version()
        || state.len() != integration(engine).len()
        || !state.iter().all(|x| x.is_finite())
    {
        return Err("Invalid experiment state".into());
    }
    // SAFETY: exact checked vector size, exclusively owned fresh simulator.
    // Forward recomputes contact measurements. Restore the warm start again.
    unsafe {
        let spec = mjtState_mjSTATE_INTEGRATION as i32;
        mj_setState(engine.model, engine.data, state.as_ptr(), spec);
        mj_forward(engine.model, engine.data);
        mj_setState(engine.model, engine.data, state.as_ptr(), spec);
    }
    if state != integration(engine) {
        return Err("Incomplete restore".into());
    }
    run.restore_locator(
        pin,
        saved["boundary"].as_str().ok_or("Missing cursor")?,
        engine.feedback(),
    )?;
    Ok(())
}
