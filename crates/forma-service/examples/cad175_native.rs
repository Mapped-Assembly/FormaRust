//! Headless P4 host for the shared CAD and spring response experiment.
#[allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    dead_code,
    clippy::all
)]
#[path = "../src/physics/ffi.rs"]
mod ffi;
#[path = "../../../scripts/cad175/geometry.rs"]
mod geometry;
use serde_json::{json, Value};
use std::{ffi::CString, io::Read, time::Instant};

fn simulate(xml: &str) -> Result<Value, String> {
    let file = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
    std::fs::write(file.path(), xml).map_err(|e| e.to_string())?;
    let path =
        CString::new(file.path().as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    let mut error = [0; 1024];
    let mut samples = Vec::new();
    // SAFETY: load only our generated MJCF. Check allocation and state size before
    // reading the two doubles. No borrowed engine pointers escape this scope.
    unsafe {
        if ffi::mj_version() != ffi::mjVERSION_HEADER as i32 {
            return Err("Expected MuJoCo 4.1.0".into());
        }
        let model = ffi::mj_loadXML(path.as_ptr(), std::ptr::null(), error.as_mut_ptr(), 1024);
        if model.is_null() {
            return Err(std::ffi::CStr::from_ptr(error.as_ptr())
                .to_string_lossy()
                .into_owned());
        }
        let mask = (ffi::mjtState_mjSTATE_QPOS | ffi::mjtState_mjSTATE_QVEL) as i32;
        if ffi::mj_stateSize(model, mask) != 2 {
            ffi::mj_deleteModel(model);
            return Err("Unexpected state size".into());
        }
        let data = ffi::mj_makeData(model);
        if data.is_null() {
            ffi::mj_deleteModel(model);
            return Err("Missing MjData".into());
        }
        for _ in 0..4 {
            for _ in 0..50 {
                ffi::mj_step(model, data);
            }
            let mut state = [0.; 2];
            ffi::mj_getState(model, data, state.as_mut_ptr(), mask);
            samples.push(state.map(|v| v * 1000.));
        }
        ffi::mj_deleteData(data);
        ffi::mj_deleteModel(model);
    }
    Ok(json!(samples))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let mut times = vec![];
    let mut last = Value::Null;
    for _ in 0..6 {
        let start = Instant::now();
        let mut out = geometry::evaluate(&input).unwrap_or_else(|error| json!({"error":error}));
        let cad = start.elapsed().as_secs_f64() * 1000.;
        let start = Instant::now();
        if let Some(xml) = out["xml"].as_str() {
            out["motion"] = simulate(xml)?;
        }
        times.push([cad, start.elapsed().as_secs_f64() * 1000.]);
        if !last.is_null() && last != out {
            return Err("Nondeterministic native result".into());
        }
        last = out;
    }
    last["times"] = json!(times);
    let status = std::fs::read_to_string("/proc/self/status")?;
    last["peak_kib"] = json!(status
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
        .ok_or("Missing peak RSS")?
        .split_whitespace()
        .nth(1)
        .ok_or("Missing RSS value")?
        .parse::<u64>()?);
    println!("{last}");
    Ok(())
}
