//! Fixed-tick task execution with a disposable MuJoCo world for every trial.
use super::{
    checkpoint::live_integration,
    compatible_engine, err,
    ffi::{mj_forward, mj_getState, mj_setState, mj_stateSize, mjtState_mjSTATE_INTEGRATION},
    Engine, Error,
};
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
    Checkpoint {},
    Restore { checkpoint: String },
    Preview {},
    Tick {},
    MoveObstacle { request: SweepRequest },
}

struct Session {
    engine: Engine,
    run: GuardedExecution,
}

impl Session {
    fn load(
        package: &Path,
        task: &Path,
        guard: MotionGuard,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let root = package.parent().unwrap_or(Path::new("."));
        let config = serde_json::from_slice(&std::fs::read(root.join("configuration.json"))?)?;
        let engine = Engine::new(root, &config)?;
        // SAFETY: the engine owns the compiled model for this session.
        let dt = unsafe { (*engine.model).opt.timestep };
        let run = GuardedExecution::start(
            &serde_json::from_slice(&std::fs::read(package)?)?,
            &serde_json::from_slice(&std::fs::read(task)?)?,
            &config,
            dt,
            engine.feedback(),
            guard,
        )?;
        Ok(Self { engine, run })
    }

    fn check_abi() -> Result<(), Error> {
        const _: () = assert!(mjtState_mjSTATE_INTEGRATION == 32767);
        if compatible_engine() != Some("4.1.0") {
            return Err(err("Guarded checkpoints require MuJoCo 4.1.0"));
        }
        Ok(())
    }

    /// Restore on independent data. No tick or callback can see a partially
    /// installed engine, even when the scheduler rejects the proposed state.
    fn restore(&mut self, checkpoint: &str) -> Result<(), Error> {
        Self::check_abi()?;
        let saved = self.run.read_checkpoint(checkpoint)?;
        let values = saved.integration();
        let mask = mjtState_mjSTATE_INTEGRATION as i32;
        let model = self.engine.model;
        let mut scratch = self.engine.preview_copy()?.scratch;
        // SAFETY: both buffers use the exact state length for this model and
        // mask. Scratch owns its data and binding indices were checked on load.
        unsafe {
            if values.len() != mj_stateSize(model, mask) as usize
                || values.iter().any(|v| !v.is_finite())
            {
                return Err(err("Invalid guarded integration state"));
            }
            mj_setState(model, scratch.0, values.as_ptr(), mask);
            mj_forward(model, scratch.0);
            // Forward reconstructs derived observations but changes the warm start.
            mj_setState(model, scratch.0, values.as_ptr(), mask);
            let mut actual = vec![0.; values.len()];
            mj_getState(model, scratch.0, actual.as_mut_ptr(), mask);
            if actual
                .iter()
                .zip(values)
                .any(|(a, b)| a.to_bits() != b.to_bits())
            {
                return Err(err("Incomplete guarded integration restore"));
            }
            for b in &self.engine.bindings {
                let control = saved
                    .control(&b.id)
                    .ok_or_else(|| err("Missing saved control"))?;
                if (*(*scratch.0).ctrl.add(b.a) - control * b.factor).abs() > 1e-10 {
                    return Err(err("Controller and actuator disagree"));
                }
            }
        }
        let feedback = self.engine.feedback_for(scratch.0);
        if let Some(fault) = &feedback.fault {
            return Err(err(fault));
        }
        let run = self.run.restore(saved, feedback)?;
        std::mem::swap(&mut self.engine.data, &mut scratch.0);
        self.run = run;
        Ok(())
    }

    fn handle(&mut self, line: &str) -> Result<Value, Error> {
        let command = serde_json::from_str(line).map_err(err)?;
        match command {
            Command::Snapshot {} => Ok(self.run.snapshot()),
            Command::Checkpoint {} => {
                Self::check_abi()?;
                let integration = live_integration(&self.engine).map_err(err)?;
                Ok(json!({"checkpoint":self.run.checkpoint(integration)?}))
            }
            Command::Restore { checkpoint } => {
                self.restore(&checkpoint)?;
                Ok(json!({"restored":true}))
            }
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
    let mut session = Session::load(Path::new(package), Path::new(task), guard)?;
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
    use forma_core::execution::Execution;

    fn integration(engine: &Engine) -> Vec<u64> {
        live_integration(engine)
            .unwrap()
            .into_iter()
            .map(f64::to_bits)
            .collect()
    }

    fn slide() -> Session {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        let guard = serde_json::from_slice(
            &std::fs::read(fixtures.join("non-penetration/guarded-slide.json")).unwrap(),
        )
        .unwrap();
        Session::load(
            &fixtures.join("runtime-slide/machine-package.json"),
            &fixtures.join("runtime-slide/task.json"),
            guard,
        )
        .unwrap()
    }

    #[test]
    fn guarded_restart_resumes_the_same_tick_and_preserves_the_block() {
        let mut source = slide();
        for _ in 0..32 {
            assert_eq!(
                source.handle(r#"{"op":"tick"}"#).unwrap()["committed"],
                true
            );
        }
        let capture = source.handle(r#"{"op":"checkpoint"}"#).unwrap();
        let mut fresh = slide();
        let before = (fresh.run.snapshot(), integration(&fresh.engine));
        let text = capture["checkpoint"].as_str().unwrap();
        let restore = |s: &str| json!({"op":"restore","checkpoint":s}).to_string();
        assert!(fresh.handle(&restore(&text[..text.len() - 1])).is_err());
        assert_eq!((fresh.run.snapshot(), integration(&fresh.engine)), before);
        assert_eq!(
            fresh.handle(&restore(text)).unwrap(),
            json!({"restored":true})
        );
        assert_eq!(fresh.run.snapshot()["accepted_tick"], 32);
        assert_eq!(fresh.run.snapshot(), source.run.snapshot());
        assert_eq!(integration(&fresh.engine), integration(&source.engine));
        for _ in 0..100 {
            let tick = source.handle(r#"{"op":"tick"}"#).unwrap();
            assert_eq!(fresh.handle(r#"{"op":"tick"}"#).unwrap(), tick);
            assert_eq!(fresh.run.snapshot(), source.run.snapshot());
            assert_eq!(integration(&fresh.engine), integration(&source.engine));
            if tick["committed"] == false {
                assert_eq!(tick["sweep"]["decision"], "blocked");
                assert!(fresh.handle(&restore(text)).is_err());
                assert_eq!(fresh.run.snapshot(), source.run.snapshot());
                assert_eq!(integration(&fresh.engine), integration(&source.engine));
                let held = source.handle(r#"{"op":"checkpoint"}"#).unwrap();
                let mut resumed = slide();
                resumed
                    .handle(&restore(held["checkpoint"].as_str().unwrap()))
                    .unwrap();
                assert_eq!(resumed.handle(r#"{"op":"tick"}"#).unwrap(), tick);
                assert_eq!(resumed.run.snapshot(), source.run.snapshot());
                assert_eq!(integration(&resumed.engine), integration(&source.engine));
                return;
            }
        }
        panic!("Expected an obstruction on the protected slide");
    }

    #[test]
    fn blocked_slide_resumes_with_identical_scheduler_and_mujoco_state() {
        let mut session = slide();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/runtime-slide");
        let input =
            |name: &str| serde_json::from_slice(&std::fs::read(root.join(name)).unwrap()).unwrap();
        let config = input("configuration.json");
        let mut control_engine = Engine::new(&root, &config).unwrap();
        // SAFETY: the control engine owns this model.
        let dt = unsafe { (*control_engine.model).opt.timestep };
        let mut control = Execution::new(
            &input("machine-package.json"),
            &input("task.json"),
            &config,
            dt,
            control_engine.feedback(),
        )
        .unwrap();
        control.start().unwrap();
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
