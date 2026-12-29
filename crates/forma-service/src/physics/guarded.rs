//! Fixed-tick task execution with a disposable MuJoCo world for every trial.
use super::{err, Engine, Error, Execution};
use forma_core::{
    execution::guarded::{GuardedExecution, MotionGuard},
    non_penetration::sweep::SweepRequest,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, Write},
    path::Path,
};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Snapshot {},
    Preview {},
    Tick {},
    MoveObstacle { request: SweepRequest },
}

struct Session {
    engine: Engine,
    run: GuardedExecution,
}

fn load_task(
    package: &Path,
    task: &Path,
) -> Result<(Engine, Execution, Value), Box<dyn std::error::Error>> {
    let root = package.parent().unwrap_or(Path::new("."));
    let config = serde_json::from_slice(&std::fs::read(root.join("configuration.json"))?)?;
    let engine = Engine::new(root, &config)?;
    // SAFETY: the engine owns the compiled model for this session.
    let dt = unsafe { (*engine.model).opt.timestep };
    let mut execution = Execution::new(
        &serde_json::from_slice(&std::fs::read(package)?)?,
        &serde_json::from_slice(&std::fs::read(task)?)?,
        &config,
        dt,
        engine.feedback(),
    )?;
    execution.start()?;
    Ok((engine, execution, config))
}

impl Session {
    fn handle(&mut self, line: &str) -> Result<Value, Error> {
        let command = serde_json::from_str(line).map_err(err)?;
        match command {
            Command::Snapshot {} => Ok(self.run.snapshot()),
            Command::MoveObstacle { request } => Ok(json!(self.run.move_obstacle(&request)?)),
            Command::Tick {} | Command::Preview {} => {
                let mut trial = self.engine.preview_copy()?;
                let (report, candidate) = self.run.trial_tick(&mut trial)?;
                let mut response = json!(report);
                response["committed"] = json!(false);
                if let Some(next) = candidate.filter(|_| matches!(command, Command::Tick {})) {
                    // Publish the exact mjData we verified, including solver warm start,
                    // velocities, controls and constraints. Scratch then frees the old data.
                    let mut scratch = trial.scratch;
                    std::mem::swap(&mut self.engine.data, &mut scratch.0);
                    self.run = next;
                    response["committed"] = json!(true);
                }
                Ok(response)
            }
        }
    }
}

/// Read one command per line, retaining the last committed world on rejection.
pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let [package, task, guard] = args else {
        return Err("Usage: forma-service guarded PACKAGE.json TASK.json GUARD.json".into());
    };
    let guard: MotionGuard = serde_json::from_slice(&std::fs::read(guard)?)?;
    let (engine, execution, config) = load_task(Path::new(package), Path::new(task))?;
    let mut session = Session {
        engine,
        run: GuardedExecution::new(execution, &config, guard)?,
    };
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let response = session
            .handle(&line?)
            .unwrap_or_else(|error| json!({"error": error}));
        writeln!(out, "{response}")?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::checkpoint::live_integration;

    fn integration(engine: &Engine) -> Vec<u64> {
        live_integration(engine)
            .unwrap()
            .into_iter()
            .map(f64::to_bits)
            .collect()
    }

    #[test]
    fn blocked_slide_resumes_with_identical_scheduler_and_mujoco_state() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        let load = || {
            load_task(
                &fixtures.join("runtime-slide/machine-package.json"),
                &fixtures.join("runtime-slide/task.json"),
            )
            .unwrap()
        };
        let (engine, execution, config) = load();
        let guard = serde_json::from_slice(
            &std::fs::read(fixtures.join("non-penetration/guarded-slide.json")).unwrap(),
        )
        .unwrap();
        let mut session = Session {
            engine,
            run: GuardedExecution::new(execution, &config, guard).unwrap(),
        };
        let (mut control_engine, mut control, _) = load();
        let dt = control.timestep_s();
        let mut withdrew = false;
        for _ in 0..1500 {
            if !control.is_running() {
                break;
            }
            let before = integration(&session.engine);
            let snapshot = session.run.snapshot();
            let mut preview = session.handle(r#"{"op":"preview"}"#).unwrap();
            assert_eq!(preview["committed"], false);
            assert_eq!(session.run.snapshot(), snapshot);
            assert_eq!(integration(&session.engine), before);
            let tick = session.handle(r#"{"op":"tick"}"#).unwrap();
            preview["committed"] = preview["accepted"].clone();
            assert_eq!(preview, tick);
            if tick["committed"] == false {
                assert!(!withdrew);
                assert_eq!(tick["sweep"]["decision"], "blocked");
                let feedback = &snapshot["execution"]["feedback"];
                let x = feedback["positions"]["slide"].as_f64().unwrap();
                // 25 mm minus the 10 mm panel, 1 mm combined shell radii and 2 mm gap.
                assert!((11.0..=12.0).contains(&x));
                assert_eq!(feedback["observations"]["max_penetration_mm"], 0.0);
                assert_eq!(session.handle(r#"{"op":"tick"}"#).unwrap(), tick);
                assert_eq!(session.run.snapshot(), snapshot);
                assert_eq!(integration(&session.engine), before);
                let withdraw = json!({"op":"move_obstacle","request":{
                    "scene_revision": snapshot["scene"]["revision"], "interpolation":"linear_xyz",
                    "frames":[{"id":"plate","end":{
                        "translation_m":[0.075,0,0],"rotation_xyz_deg":[0,0,0]
                    }}]
                }});
                let movement = session.handle(&withdraw.to_string()).unwrap();
                assert_eq!(movement["accepted_fraction"], 1.0);
                assert_eq!(integration(&session.engine), before);
                assert_eq!(session.run.snapshot()["execution"], snapshot["execution"]);
                withdrew = true;
                continue;
            }
            control.advance(dt, &mut control_engine).unwrap();
            assert_eq!(session.run.snapshot()["execution"], control.snapshot());
            assert_eq!(integration(&session.engine), integration(&control_engine));
        }
        assert!(withdrew);
        assert_eq!(control.status(), "completed");
    }
}
