//! Pinned XYZ gantry instructions. Only the ordinary execution scheduler
//! writes controls. Evidence is generated from fresh, scoped feedback.
use super::*;
use crate::observation::{Observation, ObservationRequest};
use crate::trajectory::{resolve_parameters, TrajectoryGoal};

#[cfg(test)]
mod tests;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Step {
    MoveSceneM([f64; 3]),
    Gripper(Invocation),
    WaitS(f64),
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    protocol: String,
    steps: Vec<Step>,
}

#[derive(Clone)]
pub(super) struct Program {
    recipe: Recipe,
    config: Value,
    request: ObservationRequest,
    axes: [String; 3],
    sample_ticks: u64,
    step: usize,
    elapsed_ticks: u64,
    command: Value,
    frames: Vec<Observation>,
    trial: crate::locator::Trial,
    verdict: Option<Value>,
}

impl Program {
    pub(super) fn bind(
        run: &Execution,
        config: &Value,
        request: &ObservationRequest,
        initial: Observation,
    ) -> Result<Self, Error> {
        let recipe: Recipe = serde_json::from_value(config["live_program"].clone())
            .map_err(|_| fail("Invalid gantry program"))?;
        let sample_ticks = (0.020 / run.timestep).round();
        if recipe.protocol != "locator-v1"
            || recipe.steps.is_empty()
            || recipe.steps.len() > 256
            || (sample_ticks * run.timestep - 0.020).abs() > 1e-12
            || !run
                .interactive
                .as_ref()
                .is_some_and(|s| s.target.is_none() && s.stock.is_none())
        {
            return Err(fail(
                "Expected exclusive gantry with 20 ms observation cadence",
            ));
        }
        let axes: [String; 3] = serde_json::from_value(config["cartesian"]["axes"].clone())
            .map_err(|_| fail("Expected Cartesian XYZ axes"))?;
        if !axes.iter().all(|id| {
            config["definition"]["axes"].as_array().is_some_and(|axes| {
                axes.iter()
                    .any(|a| a["axis_id"] == *id && a["unit"] == "mm")
            })
        }) {
            return Err(fail("Expected linear XYZ axes in millimetres"));
        }
        // The model validator establishes the XYZ chain. The observation
        // must use the same axis order, site and calibrated body identities.
        let origin = request
            .frame
            .point_mm(axes.each_ref().map(|id| run.feedback.positions[id]))?;
        if initial
            .tcp_scene_m
            .is_none_or(|tcp| tcp.iter().zip(origin).any(|(a, b)| (a - b).abs() > 1e-9))
            || request.scope.tcp_site.as_deref() != config["cartesian"]["site"].as_str()
            || !crate::locator::calibration()
                .map_err(fail)?
                .stops
                .iter()
                .map(String::as_str)
                .chain(["bed", "blank"])
                .all(|id| request.scope.bodies.get(id).map(String::as_str) == Some(id))
        {
            return Err(fail("Inconsistent gantry observation bindings"));
        }
        let program = Self {
            recipe,
            config: config.clone(),
            request: request.clone(),
            axes,
            sample_ticks: sample_ticks as u64,
            step: 0,
            elapsed_ticks: 0,
            command: Value::Null,
            frames: vec![],
            trial: crate::locator::Trial::new(initial).map_err(fail)?,
            verdict: None,
        };
        // Reject even a malformed late instruction before any physical work.
        for step in &program.recipe.steps {
            match step {
                Step::Gripper(action) => {
                    run.preview_action(
                        &action.action_id,
                        action.parameters.clone(),
                        &request.scope.gripper_axes,
                    )?;
                }
                Step::MoveSceneM(p) => {
                    program.move_action(run, *p)?;
                }
                Step::WaitS(s) => {
                    let ticks = s / run.timestep;
                    if *s > 2. || ticks < 1. || (ticks - ticks.round()).abs() > 1e-8 {
                        return Err(fail("Program waits require whole ticks and at most 2 s"));
                    }
                }
            }
        }
        Ok(program)
    }

    // This profile's TCP is the origin of three successive, unrotated
    // linear slides. IK is seeded from the current measured axes each time.
    fn move_action(&self, run: &Execution, p: [f64; 3]) -> Result<Invocation, Error> {
        let solution =
            crate::ik::solve_scoped(&self.config, &self.request, &run.feedback, p, None, |q| {
                Ok(crate::ik::Pose {
                    position: self.axes.each_ref().map(|id| q[id]),
                    tool_z: [0., 0., 1.],
                })
            })?;
        let goal = TrajectoryGoal {
            action_id: self.config["cartesian"]["action_id"]
                .as_str()
                .ok_or_else(|| fail("Missing Cartesian action"))?
                .into(),
            epoch: self.request.identity.epoch.clone(),
            expected_revision: self.request.identity.runtime_revision,
            parameters: Map::new(),
            position_scene_m: Some(p),
            tool_z_scene: None,
        };
        let parameters =
            resolve_parameters(run, &self.config, &self.request, &goal, Some(&solution))?;
        Ok(Invocation {
            action_id: goal.action_id,
            parameters,
        })
    }

    fn begin(&mut self, run: &mut Execution) -> Result<(), Error> {
        let auth = &self.request.identity;
        self.elapsed_ticks = 0;
        let step = &self.recipe.steps[self.step];
        let action = match *step {
            Step::WaitS(_) => {
                self.command = json!({"op":"wait","epoch":auth.epoch,"expected_revision":auth.runtime_revision});
                run.status = "running".into();
                return Ok(());
            }
            Step::MoveSceneM(p) => self.move_action(run, p)?,
            Step::Gripper(ref action) => action.clone(),
        };
        let request = ActionRequest {
            request_id: format!("program-{:03}", self.step),
            epoch: auth.epoch.clone(),
            expected_revision: auth.runtime_revision,
            action_id: action.action_id,
            parameters: action.parameters,
        };
        if let Step::MoveSceneM(p) = step {
            self.command = json!({"op":"move_end_effector","action":request,"position_scene_m":p});
            run.dispatch(request)?;
        } else {
            self.command = json!({"op":"set_gripper","action":request});
            run.dispatch_gripper(request, &self.request.scope.gripper_axes)?;
        }
        Ok(())
    }

    fn tick(&mut self, run: &mut Execution, physics: &mut impl Physics) -> Result<(), Error> {
        self.elapsed_ticks += 1;
        let step = &self.recipe.steps[self.step];
        if let Step::WaitS(seconds) = *step {
            // Maintain all actuator controls through the same validated step
            // as Execution::wait, including the final sample of each dwell.
            run.sample(physics)?;
            if self.elapsed_ticks >= (seconds / run.timestep).round() as u64 {
                run.status = "waiting_for_action".into();
            }
        } else {
            run.integrate_tick(physics)?;
        }
        let done = run.status == "waiting_for_action";
        if done || self.elapsed_ticks.is_multiple_of(self.sample_ticks) {
            self.request.identity.runtime_revision = run.runtime_revision().unwrap();
            self.frames
                .push(self.request.project_execution(&self.config, run)?);
        }
        if !done {
            return Ok(());
        }
        if let Step::MoveSceneM(target) = step {
            // Match the Cartesian endpoint tolerance of the interactive host.
            if !self
                .frames
                .last()
                .and_then(|f| f.tcp_scene_m)
                .is_some_and(|actual| {
                    actual
                        .iter()
                        .zip(target)
                        .map(|(a, b)| (a - b).powi(2))
                        .sum::<f64>()
                        .sqrt()
                        <= 0.002
                })
            {
                run.error
                    .get_or_insert_with(|| "Unverified Cartesian endpoint".into());
            }
        }
        if let Some(err) = &run.error {
            self.verdict = Some(json!({"status":"inconclusive","error":err}));
            return Ok(());
        }
        self.trial.record(&self.command, &self.frames);
        self.frames.clear();
        self.step += 1;
        if self.step == self.recipe.steps.len() {
            self.verdict = Some(self.trial.verdict(self.request.identity.runtime_revision));
        } else {
            self.begin(run)?;
        }
        Ok(())
    }

    pub(super) fn started(&self) -> bool {
        !self.command.is_null()
    }

    pub(super) fn snapshot(&self) -> Value {
        let status = self.verdict.as_ref().map_or_else(
            || {
                if !self.started() {
                    "ready"
                } else {
                    "running"
                }
            },
            |v| v["status"].as_str().unwrap_or("inconclusive"),
        );
        json!({"protocol":self.recipe.protocol,"status":status,"step":self.step,
               "steps":self.recipe.steps.len(),"max_x_error_m":self.trial.max_x_error_m(),"verdict":self.verdict})
    }
}

impl Execution {
    /// Authorize the pinned program once, without integrating a solver step.
    pub fn start_program(&mut self) -> Result<(), Error> {
        if self.status != "waiting_for_action" || self.runtime_revision() != Some(0) {
            return Err(fail("Expected fresh workcell"));
        }
        self.with_program(|p, run| p.begin(run))
    }

    pub(super) fn tick_program(&mut self, physics: &mut impl Physics) -> Result<(), Error> {
        self.with_program(|p, run| p.tick(run, physics))
    }

    // The program is the only writer. While installed it blocks external
    // dispatch and waits. Preserve the caller's clock over internal dispatch.
    fn with_program(
        &mut self,
        f: impl FnOnce(&mut Program, &mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut program = self
            .interactive
            .as_mut()
            .and_then(|s| s.program.take())
            .ok_or_else(|| fail("Missing gantry program"))?;
        let remainder = self.remainder;
        let result = f(&mut program, self);
        self.remainder = remainder;
        self.interactive.as_mut().unwrap().program = Some(program);
        result
    }
}
