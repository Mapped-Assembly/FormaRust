//! Thin browser exports of the same Rust execution authority used by native hosts.
use forma_core::{
    execution::{Execution, Feedback, Physics},
    Error,
};
use std::collections::BTreeMap;
use wasm_bindgen::prelude::*;

mod buffer;
mod guarded;
mod live;
struct Engine(js_sys::Function, Option<buffer::Buffer>);

impl Engine {
    fn new(step: js_sys::Function) -> Result<Self, Error> {
        let buffer = buffer::Buffer::layout(&step)?;
        Ok(Self(step, buffer))
    }
}
impl Physics for Engine {
    fn recycle(&mut self, previous: Feedback) {
        if let Some(buf) = &mut self.1 {
            buf.recycle(previous);
        }
    }
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        if let Some(buffer) = &mut self.1 {
            return buffer.step(&self.0, controls);
        }
        // Compatibility for external hosts using the original low-level callback.
        let result = self
            .0
            .call1(
                &JsValue::NULL,
                &JsValue::from_str(&serde_json::to_string(controls).unwrap()),
            )
            .map_err(|e| Error::new("PHYSICS", "step", &format!("{e:?}")))?;
        serde_json::from_str(
            &result
                .as_string()
                .ok_or_else(|| Error::new("PHYSICS", "step", "Expected feedback JSON"))?,
        )
        .map_err(|e| Error::new("PHYSICS", "step", &e.to_string()))
    }
}
fn js_error(e: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&e.to_string()).into()
}
// Retain Error identity and Display text for callers that catch the original methods.
fn core_error(error: Error) -> JsValue {
    let thrown = js_error(&error);
    let details = error
        .details
        .as_deref()
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    for (key, value) in [
        ("code", JsValue::from_str(&error.code)),
        ("path", JsValue::from_str(&error.path)),
        (
            "details",
            js_sys::JSON::parse(&details.to_string()).unwrap_or(JsValue::NULL),
        ),
    ] {
        let _ = js_sys::Reflect::set(&thrown, &JsValue::from_str(key), &value);
    }
    thrown
}
/// Owns task state and physics stepping; JavaScript receives only commands and snapshots.
#[wasm_bindgen]
pub struct Runtime {
    execution: Execution,
    engine: Engine,
    config: serde_json::Value,
    diagnostic_scope: Option<std::collections::BTreeSet<String>>,
    diagnostic_bodies: std::collections::BTreeMap<String, String>,
    geometry_bodies: std::collections::BTreeMap<String, String>,
    preview_request: Option<serde_json::Value>,
}
#[wasm_bindgen]
impl Runtime {
    /// Construct the same persistent, host-authorized execution authority as native.
    pub fn interactive(
        package: &str,
        config: &str,
        request: &str,
        timestep: f64,
        initial: &str,
        step: js_sys::Function,
        geometry_bodies: &str,
    ) -> Result<Runtime, JsValue> {
        let package = serde_json::from_str(package).map_err(js_error)?;
        let config: serde_json::Value = serde_json::from_str(config).map_err(js_error)?;
        let request: forma_core::observation::ObservationRequest =
            serde_json::from_str(request).map_err(js_error)?;
        let initial = serde_json::from_str(initial).map_err(js_error)?;
        let execution = Execution::for_observation(&package, &config, timestep, initial, &request)
            .map_err(js_error)?;
        Ok(Self {
            execution,
            engine: Engine::new(step).map_err(js_error)?,
            config,
            diagnostic_scope: Some(request.scope.geoms.clone()),
            diagnostic_bodies: request.scope.bodies.clone(),
            geometry_bodies: serde_json::from_str(geometry_bodies).map_err(js_error)?,
            preview_request: Some(serde_json::to_value(&request).map_err(js_error)?),
        })
    }
    /// Route an agent request without stepping outside the owning worker clock.
    pub fn agent_command(&mut self, raw: &str) -> Result<String, JsValue> {
        let command = serde_json::from_str(raw).map_err(js_error)?;
        self.execution
            .agent_command(command)
            .map(|v| v.to_string())
            .map_err(js_error)
    }
    /// Dispatch a revision-checked package action through the shared scheduler.
    pub fn dispatch(&mut self, action: &str) -> Result<String, JsValue> {
        let receipt = self
            .execution
            .dispatch(serde_json::from_str(action).map_err(js_error)?)
            .map_err(core_error)?;
        self.finish_dispatch(receipt)
    }
    /// Dispatch only an action whose targets are within the host's gripper scope.
    pub fn set_gripper(&mut self, action: &str, request: &str) -> Result<String, JsValue> {
        let request: forma_core::observation::ObservationRequest =
            serde_json::from_str(request).map_err(js_error)?;
        let receipt = self
            .execution
            .dispatch_gripper(
                serde_json::from_str(action).map_err(js_error)?,
                &request.scope.gripper_axes,
            )
            .map_err(js_error)?;
        self.finish_dispatch(receipt)
    }
    fn finish_dispatch(&mut self, receipt: serde_json::Value) -> Result<String, JsValue> {
        if receipt["status"] == "accepted" {
            while self.execution.is_running() {
                if self.execution.advance(0.02, &mut self.engine).is_err() {
                    break;
                }
            }
        }
        let current = receipt["request_id"]
            .as_str()
            .and_then(|id| self.execution.request_receipt(id))
            .ok_or_else(|| js_error("Missing request receipt"))?;
        let mut receipt = current.clone();
        receipt
            .as_object_mut()
            .ok_or_else(|| js_error("Invalid receipt"))?
            .remove("feedback");
        if receipt["status"] == "faulted" {
            receipt["fault_diagnostic"] = self.diagnostic_value();
        }
        serde_json::to_string(&receipt).map_err(js_error)
    }
    fn diagnostic_value(&self) -> serde_json::Value {
        match &self.diagnostic_scope {
            Some(scope) => self
                .execution
                .scoped_fault_diagnostic_with_bodies(
                    scope,
                    &self.diagnostic_bodies,
                    &self.geometry_bodies,
                )
                .unwrap_or_default(),
            None => self
                .execution
                .fault_diagnostic()
                .cloned()
                .unwrap_or_default(),
        }
    }
    /// Read the retained diagnostic without advancing or resuming the engine.
    pub fn fault_diagnostic(&self) -> String {
        self.diagnostic_value().to_string()
    }
    /// Explicitly initialize a stationary interactive scene before its first action.
    pub fn settle(&mut self, epoch: &str, revision: u64) -> Result<String, JsValue> {
        let scope = self
            .diagnostic_scope
            .as_ref()
            .ok_or_else(|| js_error("Missing interactive scope"))?;
        forma_core::planning::settle(
            &mut self.execution,
            epoch,
            revision,
            scope,
            &mut self.engine,
            |_| Ok(()),
        )
        .map(|result| result.to_string())
        .map_err(js_error)
    }
    /// Hold current actuator controls for a bounded, revision-checked physics interval.
    pub fn wait(&mut self, epoch: &str, revision: u64, seconds: f64) -> Result<(), JsValue> {
        if self.execution.runtime_epoch() != Some(epoch)
            || self.execution.runtime_revision() != Some(revision)
        {
            return Err(js_error("Stale wait request"));
        }
        self.execution
            .wait(seconds, &mut self.engine)
            .map_err(js_error)
    }
    /// Execute one duration wait and read observations at Rust-owned tick offsets.
    pub fn wait_recorded(
        &mut self,
        epoch: &str,
        revision: u64,
        seconds: f64,
        request: &str,
    ) -> Result<String, JsValue> {
        if self.execution.runtime_epoch() != Some(epoch)
            || self.execution.runtime_revision() != Some(revision)
        {
            return Err(js_error("Stale wait request"));
        }
        // Validate the host-bound observation scope before any physical steps.
        self.observe(request)?;
        let mut request: forma_core::observation::ObservationRequest =
            serde_json::from_str(request).map_err(js_error)?;
        let config = &self.config;
        let observations = self
            .execution
            .wait_recorded(seconds, &mut self.engine, |state| {
                request.identity.runtime_revision = state.runtime_revision().unwrap_or(revision);
                request.project_execution(config, state)
            })
            .map_err(js_error)?;
        let observations = observations
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .map_err(js_error)?;
        serde_json::to_string(&observations).map_err(js_error)
    }
    /// Use the shared model-independent solver with a disposable host scratch FK callback.
    pub fn check_reachability(
        &self,
        request: &str,
        goal: &str,
        fk: js_sys::Function,
    ) -> Result<String, JsValue> {
        if self.execution.status() != "waiting_for_action" {
            return Err(js_error("Runtime not idle"));
        }
        let request = serde_json::from_str(request).map_err(js_error)?;
        let goal: serde_json::Value = serde_json::from_str(goal).map_err(js_error)?;
        let result = forma_core::ik::solve_scoped(
            &self.config,
            &request,
            self.execution.observation_feedback().map_err(js_error)?,
            serde_json::from_value(goal["position_scene_m"].clone()).map_err(js_error)?,
            serde_json::from_value(goal["tool_z_scene"].clone()).map_err(js_error)?,
            |q| {
                let value = fk
                    .call1(
                        &JsValue::NULL,
                        &JsValue::from_str(&serde_json::to_string(q).unwrap()),
                    )
                    .map_err(|e| Error::new("IK", "scratch", &format!("{e:?}")))?;
                let value: serde_json::Value = serde_json::from_str(
                    &value
                        .as_string()
                        .ok_or_else(|| Error::new("IK", "scratch", "Missing pose"))?,
                )
                .map_err(|e| Error::new("IK", "scratch", &e.to_string()))?;
                Ok(forma_core::ik::Pose {
                    position: serde_json::from_value(value["position"].clone())
                        .map_err(|e| Error::new("IK", "scratch", &e.to_string()))?,
                    tool_z: serde_json::from_value(value["tool_z"].clone())
                        .map_err(|e| Error::new("IK", "scratch", &e.to_string()))?,
                })
            },
        )
        .map_err(js_error)?;
        serde_json::to_string(&result).map_err(js_error)
    }
    /// Forecast one movement, or search candidates with a host reset callback.
    pub fn check_trajectory_feasibility(
        &self,
        request: &str,
        goal: &str,
        fk: js_sys::Function,
        step: js_sys::Function,
        reset: Option<js_sys::Function>,
    ) -> Result<String, JsValue> {
        let request: forma_core::observation::ObservationRequest =
            serde_json::from_str(request).map_err(js_error)?;
        if self.preview_request.as_ref() != Some(&serde_json::to_value(&request).map_err(js_error)?)
        {
            return Err(js_error("Preview scope must match trusted runtime scope"));
        }
        let goal: forma_core::trajectory::TrajectoryGoal =
            serde_json::from_str(goal).map_err(js_error)?;
        forma_core::trajectory::validate_goal(&self.execution, &self.config, &request, &goal)
            .map_err(js_error)?;
        let solved = if let Some(position) = goal.position_scene_m {
            match forma_core::ik::solve_scoped(
            &self.config, &request, self.execution.observation_feedback().map_err(js_error)?,
            position, goal.tool_z_scene,
            |q| {
                let input = serde_json::to_string(q).map_err(|e|Error::new("IK","scratch",&e.to_string()))?;
                let raw = fk.call1(&JsValue::NULL,&JsValue::from_str(&input))
                    .map_err(|e|Error::new("IK","scratch",&format!("{e:?}")))?;
                let raw = raw.as_string().ok_or_else(||Error::new("IK","scratch","Missing pose"))?;
                let pose: serde_json::Value = serde_json::from_str(&raw)
                    .map_err(|e|Error::new("IK","scratch",&e.to_string()))?;
                Ok(forma_core::ik::Pose{
                    position:serde_json::from_value(pose["position"].clone()).map_err(|e|Error::new("IK","scratch",&e.to_string()))?,
                    tool_z:serde_json::from_value(pose["tool_z"].clone()).map_err(|e|Error::new("IK","scratch",&e.to_string()))?,
                })
            },
        ) {
            Ok(solved)=>Some(solved),
            Err(error) if error.code=="IK"=>return Ok(serde_json::json!({"status":"ik_not_established","executed":false,"preview_only":true,"path_verified":false,"runtime_revision":goal.expected_revision,"reason":error.message}).to_string()),
            Err(error)=>return Err(js_error(error)),
            }
        } else {
            None
        };

        let result = if let Some(reset) = reset {
            forma_core::planning::plan(
                &self.execution,
                &self.config,
                &request,
                &goal,
                solved.as_ref(),
                &self.geometry_bodies,
                || {
                    reset.call0(&JsValue::NULL).map_err(|_| {
                        Error::new("PHYSICS", "plan", "Cannot reset disposable state")
                    })?;
                    Engine::new(step.clone())
                },
            )
        } else {
            forma_core::trajectory::preview(
                &self.execution,
                &self.config,
                &request,
                &goal,
                solved.as_ref(),
                &mut Engine::new(step).map_err(js_error)?,
                &self.geometry_bodies,
            )
        }
        .map_err(js_error)?;
        Ok(result.to_string())
    }
    /// Evaluate an authorized grasp with trusted disposable host callbacks.
    pub fn check_grasp_feasibility(
        &self,
        request: &str,
        goal: &str,
        fk: js_sys::Function,
        collision: js_sys::Function,
        step: Option<js_sys::Function>,
    ) -> Result<String, JsValue> {
        let request: forma_core::observation::ObservationRequest =
            serde_json::from_str(request).map_err(js_error)?;
        if self.preview_request.as_ref() != Some(&serde_json::to_value(&request).map_err(js_error)?)
        {
            return Err(js_error("Preview scope must match trusted runtime scope"));
        }
        let goal: forma_core::grasp::GraspGoal = serde_json::from_str(goal).map_err(js_error)?;
        let preview = forma_core::grasp::prepare(&self.execution, &self.config, &request, &goal)
            .map_err(js_error)?;
        let solved = match forma_core::ik::solve_scoped(
            &self.config, &request, self.execution.observation_feedback().map_err(js_error)?,
            goal.position_scene_m, goal.tool_z_scene,
            |q| {
                let input = serde_json::to_string(q).map_err(|e|Error::new("IK","scratch",&e.to_string()))?;
                let raw = fk.call1(&JsValue::NULL,&JsValue::from_str(&input))
                    .map_err(|e|Error::new("IK","scratch",&format!("{e:?}")))?;
                let raw = raw.as_string().ok_or_else(||Error::new("IK","scratch","Missing pose"))?;
                let pose: serde_json::Value = serde_json::from_str(&raw)
                    .map_err(|e|Error::new("IK","scratch",&e.to_string()))?;
                Ok(forma_core::ik::Pose{
                    position:serde_json::from_value(pose["position"].clone()).map_err(|e|Error::new("IK","scratch",&e.to_string()))?,
                    tool_z:serde_json::from_value(pose["tool_z"].clone()).map_err(|e|Error::new("IK","scratch",&e.to_string()))?,
                })
            },
        ) {
            Ok(solved)=>solved,
            Err(error) if error.code=="IK"=>return Ok(serde_json::json!({"status":"ik_not_established","executed":false,"dynamic_grasp_verified":false,"path_verified":false,"runtime_revision":goal.expected_revision,"reason":error.message}).to_string()),
            Err(error)=>return Err(js_error(error)),
        };
        let targets = serde_json::from_value(solved["targets"].clone()).map_err(js_error)?;
        let mut result = forma_core::grasp::screen(&preview, &targets, |q| {
            let input = serde_json::to_string(q)
                .map_err(|e| Error::new("GRASP_FEASIBILITY", "scratch", &e.to_string()))?;
            let raw = collision
                .call1(&JsValue::NULL, &JsValue::from_str(&input))
                .map_err(|e| Error::new("GRASP_FEASIBILITY", "scratch", &format!("{e:?}")))?;
            serde_json::from_str(&raw.as_string().ok_or_else(|| {
                Error::new("GRASP_FEASIBILITY", "scratch", "Missing collision sample")
            })?)
            .map_err(|e| Error::new("GRASP_FEASIBILITY", "scratch", &e.to_string()))
        })
        .map_err(js_error)?;
        result["runtime_revision"] = serde_json::json!(goal.expected_revision);
        result["epoch"] = serde_json::json!(goal.epoch);
        result["ik"] = solved;
        if goal.dynamic {
            result["dynamic"] = if let Some(step) = step {
                forma_core::grasp::dynamic_preview(
                    &self.execution,
                    &self.config,
                    &request,
                    &goal,
                    &targets,
                    &mut Engine::new(step).map_err(js_error)?,
                    &self.geometry_bodies,
                )
                .map_err(js_error)?
            } else {
                serde_json::json!({"status":"unavailable","executed":false,"dynamic_grasp_verified":false,"reason":"Host did not supply an isolated integration-state copy"})
            };
        }
        Ok(result.to_string())
    }
    /// Construct a validated paused runtime around a low-level MuJoCo stepping binding.
    #[wasm_bindgen(constructor)]
    pub fn new(
        package: &str,
        task: &str,
        config: &str,
        timestep: f64,
        initial: &str,
        step: js_sys::Function,
    ) -> Result<Runtime, JsValue> {
        let package = serde_json::from_str(package).map_err(js_error)?;
        let task = serde_json::from_str(task).map_err(js_error)?;
        let config = serde_json::from_str(config).map_err(js_error)?;
        let initial = serde_json::from_str(initial).map_err(js_error)?;
        Ok(Self {
            execution: Execution::new(&package, &task, &config, timestep, initial)
                .map_err(js_error)?,
            engine: Engine::new(step).map_err(js_error)?,
            config,
            diagnostic_scope: None,
            diagnostic_bodies: Default::default(),
            geometry_bodies: Default::default(),
            preview_request: None,
        })
    }
    /// Revalidate both halves of a portable job before exposing them to the page.
    pub fn restore_job(
        &mut self,
        manifest: &str,
        checkpoint: &str,
        feedback: &str,
    ) -> Result<Option<String>, JsValue> {
        let job = forma_core::portable::Job::read(checkpoint).map_err(js_error)?;
        let manifest = serde_json::from_str(manifest).map_err(js_error)?;
        job.verify_cad_source(&manifest).map_err(js_error)?;
        self.execution
            .restore_dwell(
                &manifest,
                job.simulation().clone(),
                serde_json::from_str(feedback).map_err(js_error)?,
            )
            .map_err(js_error)?;
        Ok(job.guided().map(|turn| turn.to_string()))
    }

    /// Seal one new revision using the live Rust scheduler at this boundary.
    pub fn save_job(
        &self,
        manifest: &str,
        checkpoint: &str,
        guided: Option<String>,
        state: &str,
    ) -> Result<String, JsValue> {
        let mut job = forma_core::portable::Job::read(checkpoint).map_err(js_error)?;
        let sim = self
            .execution
            .save_dwell(
                &serde_json::from_str(manifest).map_err(js_error)?,
                serde_json::from_str(state).map_err(js_error)?,
            )
            .map_err(js_error)?;
        job.advance(
            guided
                .map(|v| serde_json::from_str(&v))
                .transpose()
                .map_err(js_error)?,
            sim,
        )
        .map_err(js_error)?;
        Ok(job.write())
    }

    /// Start bounded-history, repeated shaft motion from the validated home pose.
    pub fn repeat_shaft(&mut self, rate: u32) -> Result<(), JsValue> {
        self.execution.repeat_shaft(rate).map_err(js_error)
    }
    pub fn queue_shaft_rate(&mut self, rate: u32) -> Result<(), JsValue> {
        self.execution.queue_shaft_rate(rate).map_err(js_error)
    }
    pub fn shaft_progress(&self) -> String {
        self.execution.shaft_progress().to_string()
    }
    pub fn save_shaft(&self) -> Result<String, JsValue> {
        self.execution.save_shaft().map_err(js_error)
    }
    pub fn restore_shaft(&mut self, cursor: &str, actual: &str) -> Result<(), JsValue> {
        self.execution
            .restore_shaft(cursor, serde_json::from_str(actual).map_err(js_error)?)
            .map_err(js_error)
    }
    /// Resume the Rust-owned simulation clock.
    pub fn start(&mut self) -> Result<(), JsValue> {
        self.execution.start().map_err(js_error)
    }
    /// Pause simulation and task dwell together.
    pub fn pause(&mut self) {
        self.execution.pause();
    }
    /// Stop permanently.
    pub fn cancel(&mut self) {
        self.execution.cancel();
    }
    /// Advance local physics, bounded by the Rust scheduler.
    pub fn advance(&mut self, seconds: f64) -> Result<(), JsValue> {
        self.execution
            .advance(seconds, &mut self.engine)
            .map_err(js_error)
    }
    /// Project current physics feedback using a trusted host observation request.
    pub fn observe(&self, request: &str) -> Result<String, JsValue> {
        let mut request: forma_core::observation::ObservationRequest =
            serde_json::from_str(request).map_err(js_error)?;
        if self.config.get("instance_controls").is_some()
            && self.preview_request.as_ref()
                != Some(&serde_json::to_value(&request).map_err(js_error)?)
        {
            return Err(js_error("Cannot change the bound observation scope"));
        }
        if let Some(revision) = self.execution.runtime_revision() {
            request.identity.runtime_revision = revision;
        }
        let observation = request
            .project_execution(&self.config, &self.execution)
            .map_err(js_error)?;
        serde_json::to_string(&observation).map_err(js_error)
    }
    /// Read authoritative state, including completion receipts.
    pub fn snapshot(&self) -> String {
        let mut snapshot = self.execution.snapshot();
        if self.diagnostic_scope.is_some() && snapshot["status"] == "faulted" {
            snapshot["fault_diagnostic"] = self.diagnostic_value();
            snapshot["feedback_valid"] = serde_json::json!(false);
            snapshot.as_object_mut().unwrap().remove("feedback");
            for key in ["requests", "receipts"] {
                if let Some(receipts) = snapshot[key].as_array_mut() {
                    for receipt in receipts {
                        receipt.as_object_mut().unwrap().remove("feedback");
                        receipt.as_object_mut().unwrap().remove("observations");
                        if receipt.get("fault_diagnostic").is_some() {
                            receipt["fault_diagnostic"] = self.diagnostic_value();
                        }
                    }
                }
            }
        }
        snapshot.to_string()
    }
}

/// Pin one explicitly authored physical surface for use in a scene rule.
#[wasm_bindgen]
pub fn surface_revision(input: &str) -> Result<String, JsValue> {
    let surface: forma_core::non_penetration::Surface =
        serde_json::from_str(input).map_err(js_error)?;
    Ok(surface.revision())
}

/// Browser binding of the existing authoritative scene editor, not a second editor.
#[wasm_bindgen]
pub struct Scene {
    editor: forma_core::edit::Editor,
}
#[wasm_bindgen]
impl Scene {
    /// Assign an ID on OI import or require that exact ID when reopening a snapshot.
    #[wasm_bindgen(constructor)]
    pub fn new(document: &str, id: &str) -> Result<Scene, JsValue> {
        let value: serde_json::Value = serde_json::from_str(document).map_err(js_error)?;
        let scene = if value["format"] == "astra.scene" {
            forma_core::oi::import(document, id)
        } else {
            forma_core::Scene::reopen(document, id)
        }
        .map_err(core_error)?;
        Ok(Self {
            editor: forma_core::edit::Editor::new(scene).map_err(core_error)?,
        })
    }
    /// Read current static fit evidence or JSON null for an unguarded scene.
    pub fn non_penetration_report(&self) -> Result<String, JsValue> {
        let fit = self
            .editor
            .scene()
            .compile_non_penetration()
            .map_err(core_error)?;
        serde_json::to_string(&fit).map_err(js_error)
    }
    /// Verify one physical interval without advancing the editor.
    pub fn verify_sweep(&self, request: &str) -> Result<String, JsValue> {
        let request = serde_json::from_str(request).map_err(js_error)?;
        let report = self
            .editor
            .scene()
            .verify_sweep(&request)
            .map_err(core_error)?;
        serde_json::to_string(&report).map_err(js_error)
    }
    /// Preview the exact pose transition, including a shortened segment's proof.
    pub fn preview_motion(&self, request: &str) -> Result<String, JsValue> {
        let request = serde_json::from_str(request).map_err(js_error)?;
        let report = self
            .editor
            .scene()
            .preview_motion(&request)
            .map_err(core_error)?;
        serde_json::to_string(&report).map_err(js_error)
    }
    /// Commit only proven motion and retain the verified pose for the next request.
    pub fn advance_motion(&mut self, request: &str) -> Result<String, JsValue> {
        let request = serde_json::from_str(request).map_err(js_error)?;
        let report = self.editor.advance_motion(&request).map_err(core_error)?;
        serde_json::to_string(&report).map_err(js_error)
    }
    /// Diagnostic interpolation for the viewer. A pose may be obstructed.
    pub fn sample_sweep(&self, request: &str, u: f64) -> Result<String, JsValue> {
        let request = serde_json::from_str(request).map_err(js_error)?;
        let pose = self
            .editor
            .scene()
            .sample_sweep(&request, u)
            .map_err(core_error)?;
        serde_json::to_string(&pose).map_err(js_error)
    }
    /// Read protected world triangles in millimetres at a diagnostic sweep fraction.
    pub fn inspection_meshes(&self, request: &str, u: f64) -> Result<String, JsValue> {
        let request = serde_json::from_str(request).map_err(js_error)?;
        let meshes = self
            .editor
            .scene()
            .inspection_meshes(&request, u)
            .map_err(core_error)?;
        serde_json::to_string(&meshes).map_err(js_error)
    }
    /// Read a serialized immutable snapshot.
    pub fn snapshot(&self) -> String {
        serde_json::to_string(self.editor.scene()).unwrap()
    }
    /// Read available commands from the Rust core.
    pub fn capabilities(&self) -> String {
        serde_json::to_string(&self.editor.capabilities()).unwrap()
    }
    /// Commit a revision-checked edit, retaining Rust undo/redo and retry semantics.
    pub fn apply(&mut self, command: &str) -> Result<String, JsValue> {
        let command = forma_core::edit::Command::from_json(command).map_err(core_error)?;
        serde_json::to_string(&self.editor.apply(command).map_err(core_error)?).map_err(js_error)
    }
}

/// Validate a compiled MuJoCo model through the shared native/WASM contract.
#[wasm_bindgen]
pub fn bind_model(config: &str, model: &str) -> Result<String, JsValue> {
    let c = serde_json::from_str(config).map_err(js_error)?;
    let m = serde_json::from_str(model).map_err(js_error)?;
    serde_json::to_string(&forma_core::physics::bind(&c, &m).map_err(js_error)?).map_err(js_error)
}
/// Validate initial gravity load through the same core used by native execution.
#[wasm_bindgen]
pub fn check_neutral(
    config: &str,
    model: &str,
    bindings: &str,
    bias: Vec<f64>,
) -> Result<(), JsValue> {
    forma_core::physics::neutral(
        &serde_json::from_str(config).map_err(js_error)?,
        &serde_json::from_str(model).map_err(js_error)?,
        &serde_json::from_str::<Vec<forma_core::physics::Binding>>(bindings).map_err(js_error)?,
        &bias,
    )
    .map_err(js_error)
}
/// Validate artifact bytes in Rust before the engine can consume them.
#[wasm_bindgen]
pub fn verify_asset(path: &str, bytes: &[u8], sha256: &str) -> Result<(), JsValue> {
    forma_core::physics::verify_asset(path, bytes, sha256).map_err(js_error)
}

/// Resolve only verified MJCF dependencies using the shared native input contract.
#[wasm_bindgen]
pub fn prepare_model(config: &str, xml: &str) -> Result<String, JsValue> {
    let c = serde_json::from_str(config).map_err(js_error)?;
    serde_json::to_string(&forma_core::physics::prepare(&c, xml).map_err(js_error)?)
        .map_err(js_error)
}

/// Audit recorded inventory, including hidden contents, without a physics engine.
#[wasm_bindgen]
pub fn audit_lifecycle(input: &str) -> Result<String, JsValue> {
    forma_core::lifecycle::audit_json(input).map_err(js_error)
}

/// Rust-owned physical inventory for an opted-in simulation.
#[wasm_bindgen]
pub struct Lifecycle {
    ledger: forma_core::lifecycle::Ledger,
}

#[wasm_bindgen]
impl Lifecycle {
    /// Start from an opening manifest with no events, or replay saved history.
    #[wasm_bindgen(constructor)]
    pub fn new(history: &str) -> Result<Lifecycle, JsValue> {
        let history = serde_json::from_str(history).map_err(js_error)?;
        let ledger = forma_core::lifecycle::Ledger::replay(history).map_err(js_error)?;
        Ok(Self { ledger })
    }

    /// Commit one validated operation, returning the revision as a BigInt.
    pub fn apply(&mut self, event: &str) -> Result<u64, JsValue> {
        let event = serde_json::from_str(event).map_err(js_error)?;
        self.ledger.apply(event).map_err(js_error)
    }

    /// Compare the host's full physical inventory with the current revision.
    pub fn verify(&self, observed: &str) -> Result<(), JsValue> {
        let observed: Vec<_> = serde_json::from_str(observed).map_err(js_error)?;
        self.ledger.verify(&observed).map_err(js_error)
    }

    /// Return all contributing IDs, including the requested identity.
    pub fn lineage(&self, id: &str) -> Result<String, JsValue> {
        let ids = self.ledger.lineage(id).map_err(js_error)?;
        serde_json::to_string(&ids).map_err(js_error)
    }

    /// Export history, active locations and the index of all identities.
    pub fn snapshot(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.ledger).map_err(js_error)
    }
}

/// Run the portable virtual scheduler without a DOM, service or physics adapter.
#[wasm_bindgen]
pub fn factory(input: &str) -> String {
    forma_core::factory::run_json(input)
}

/// Inspect or answer a guided turn offline. Only the journal is authoritative.
#[wasm_bindgen]
pub fn guided_turn(
    checkpoint: &str,
    submission: Option<String>,
    recover: bool,
) -> Result<String, JsValue> {
    let turn = serde_json::from_str(checkpoint).map_err(js_error)?;
    let mut run = forma_core::guided::Run::restore(&turn).map_err(js_error)?;
    if recover {
        let id = run
            .inflight()
            .ok_or_else(|| js_error("No interrupted inference"))?
            .to_owned();
        run.finish(&id, forma_core::guided::Outcome::Interrupted)
            .map_err(js_error)?;
    }
    if let Some(answer) = submission {
        run.submit(&serde_json::from_str(&answer).map_err(js_error)?)
            .map_err(js_error)?;
    }
    serde_json::to_string(&run.turn()).map_err(js_error)
}

/// An isolated local design session. No network, filesystem or native service.
#[wasm_bindgen]
pub struct Studio(forma_core::guided::studio::StudioJob);

#[wasm_bindgen]
impl Studio {
    /// Create a guided machine from a blank workspace.
    #[wasm_bindgen(constructor)]
    pub fn new(id: &str, brief: &str, motion: &str) -> Result<Self, JsValue> {
        forma_core::guided::studio::StudioJob::start(id, brief, motion)
            .map(Self)
            .map_err(js_error)
    }
    /// Validate and resume an IndexedDB checkpoint.
    pub fn restore(checkpoint: &str) -> Result<Self, JsValue> {
        forma_core::guided::studio::StudioJob::restore(checkpoint)
            .map(Self)
            .map_err(js_error)
    }
    /// A lossless journal including accepted STEP files.
    pub fn checkpoint(&self) -> Result<String, JsValue> {
        self.0.checkpoint().map_err(js_error)
    }
    /// Return a local model request or the completed machine files.
    pub fn next(&mut self, model: &str) -> Result<String, JsValue> {
        self.0.next(model).map(|v| v.to_string()).map_err(js_error)
    }
    /// Apply one JSON completion to the reserved task.
    pub fn answer(&mut self, raw: &str) -> Result<(), JsValue> {
        self.0.answer(raw).map_err(js_error)
    }
}

/// Stock dimensions and machining profiles for the browser parts library.
#[wasm_bindgen]
pub fn part_recipes() -> String {
    forma_core::guided::cad::catalog::RECIPES.to_owned()
}

/// Create a replayable Studio checkpoint with explicit operator dimensions.
#[wasm_bindgen]
pub fn catalog_checkpoint(
    id: &str,
    name: &str,
    material: &str,
    w: f64,
    h: f64,
    t: f64,
    bore: f64,
) -> Result<String, JsValue> {
    forma_core::guided::studio::catalog_checkpoint(id, name, material, [w, h, t], bore)
        .map_err(js_error)
}

/// Generate an entire pinned test machine in the browser, with binary-safe file transfer.
#[wasm_bindgen]
pub struct RadialCase(BTreeMap<String, String>);

#[wasm_bindgen]
impl RadialCase {
    /// Generate the EC 45 educational reconstruction in this browser.
    pub fn ec45() -> Result<RadialCase, JsValue> {
        forma_core::guided::cad::radial::motor::build()
            .map(Self)
            .map_err(js_error)
    }
    /// Compile the drawing-based PR4 case, including the home-pose STEP.
    pub fn pr4() -> Result<RadialCase, JsValue> {
        forma_core::guided::cad::radial::pump::build()
            .map(Self)
            .map_err(js_error)
    }
    #[wasm_bindgen(constructor)]
    pub fn new(banks: usize, rate: u32, mode: &str) -> Result<RadialCase, JsValue> {
        forma_core::guided::cad::radial::build(banks, rate, mode)
            .map(Self)
            .map_err(js_error)
    }

    pub fn file(&self, key: &str) -> Result<Vec<u8>, JsValue> {
        self.0
            .get(key)
            .map(|s| s.as_bytes().to_vec())
            .ok_or_else(|| JsValue::from_str("Unknown machine file"))
    }
}

/// Star-connected BLDC bridge. The browser supplies measured MuJoCo hinge state.
#[wasm_bindgen]
#[derive(Default)]
pub struct MotorDrive(forma_core::guided::cad::radial::motor::drive::Drive);

#[wasm_bindgen]
impl MotorDrive {
    /// Start with zero winding currents.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }
    /// Net torque in N m for the next 20 µs step.
    pub fn torque(
        &mut self,
        angle: f64,
        omega: f64,
        bus: f64,
        brake: f64,
        inertia: f64,
    ) -> Result<f64, JsValue> {
        self.0
            .step(angle, omega, bus, brake, inertia)
            .map_err(js_error)
    }
    /// Read averaged dynamometer and instantaneous phase measurements.
    pub fn readings(&self) -> Vec<f64> {
        self.0.readings()
    }
}

/// Prepare a scoped Workbench plate edit without modifying a live simulation.
#[wasm_bindgen]
pub fn prepare_instance_cad(input: &str) -> Result<String, JsValue> {
    forma_core::workbench::instance_asset::prepare(input).map_err(js_error)
}

/// Persistent parametric document for the offline workbench.
#[wasm_bindgen]
#[derive(Default)]
pub struct CadDocument(forma_core::workbench::Design);
#[wasm_bindgen]
impl CadDocument {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }
    pub fn edit(&mut self, revision: u32, json: &str, preview: bool) -> Result<String, JsValue> {
        self.0.edit(revision, json, preview).map_err(js_error)
    }
    pub fn finish_glb(
        &self,
        owner: u32,
        id: &str,
        resolution: u32,
        budget: u32,
    ) -> Result<Vec<u8>, JsValue> {
        self.0
            .finish_glb(owner, id, resolution, budget)
            .map_err(js_error)
    }
    pub fn finish_stack(&self, owner: u32, id: &str, u: f64, v: f64) -> Result<String, JsValue> {
        self.0.finish_stack(owner, id, u, v).map_err(js_error)
    }
    pub fn finish_map(
        &self,
        owner: u32,
        id: &str,
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, JsValue> {
        self.0
            .finish_map(owner, id, width, height)
            .map_err(js_error)
    }
    pub fn finish_channels(
        &self,
        owner: u32,
        id: &str,
        u: f64,
        v: f64,
        footprint: f64,
    ) -> Result<String, JsValue> {
        self.0
            .finish_channels(owner, id, u, v, footprint)
            .map_err(js_error)
    }
    pub fn finish_tile(
        &self,
        owner: u32,
        id: &str,
        size: u32,
        width_mm: f64,
    ) -> Result<Vec<f32>, JsValue> {
        self.0
            .finish_tile(owner, id, size, width_mm)
            .map_err(js_error)
    }
    pub fn finish_sample(&self, owner: u32, id: &str, u: f64, v: f64) -> Result<String, JsValue> {
        self.0.finish_sample(owner, id, u, v).map_err(js_error)
    }
    pub fn finish_phase(&self, owner: u32, layer_id: &str) -> Result<f64, JsValue> {
        self.0.finish_phase(owner, layer_id).map_err(js_error)
    }
    /// Evaluate, project or intersect on the committed sheet.
    pub fn surface_query(&self, id: u32, request: &str) -> Result<String, JsValue> {
        self.0.surface_query(id, request).map_err(js_error)
    }
    /// Export a driven box tree or planar four-bar and its joint mapping.
    pub fn joint_model(&self) -> Result<String, JsValue> {
        self.0.joint_model().map_err(js_error)
    }
    pub fn step(&self) -> Result<String, JsValue> {
        self.0.step().map_err(js_error)
    }
}

#[wasm_bindgen]
impl CadDocument {
    /// Read STEP stock into a candidate design without changing the revision.
    pub fn read_step(&self, text: &str) -> Result<String, JsValue> {
        forma_core::workbench::Design::import_step(text).map_err(js_error)
    }
    /// Request a candidate solid with a per-import STEP repair budget.
    pub fn read_step_with_healing(&self, text: &str, tolerance_mm: f64) -> Result<String, JsValue> {
        forma_core::workbench::Design::import_step_with_healing(text, tolerance_mm)
            .map_err(js_error)
    }
    /// Recreate a guided machine as editable features, checking the original poses and volumes.
    pub fn from_guided(cad: &str) -> Result<String, JsValue> {
        forma_core::workbench::Design::guided_document(cad).map_err(js_error)
    }
    /// Generate a fresh machine from this document's current solved solids.
    pub fn machine(&self, motion: &str) -> Result<String, JsValue> {
        self.0.machine(motion).map_err(js_error)
    }
}

/// Read the compiled host profile without initializing an external adapter.
#[wasm_bindgen(js_name = hostCapabilities)]
pub fn host_capabilities() -> String {
    forma_core::capabilities::Host::Wasm
        .report(None)
        .to_string()
}

/// Read-only preflight with structured diagnostics.
#[wasm_bindgen]
pub fn negotiate(input: &str) -> String {
    forma_core::capabilities::Host::Wasm
        .negotiate(input, None)
        .to_string()
}

#[wasm_bindgen]
impl Scene {
    /// Discover host and scene restrictions together.
    #[wasm_bindgen(js_name = hostCapabilities)]
    pub fn host_capabilities(&self) -> String {
        forma_core::capabilities::Host::Wasm
            .report(Some(&self.editor))
            .to_string()
    }
    /// Probe without editing.
    pub fn negotiate(&self, input: &str) -> String {
        forma_core::capabilities::Host::Wasm
            .negotiate(input, Some(&self.editor))
            .to_string()
    }
    /// Structured counterpart to apply.
    #[wasm_bindgen(js_name = applyChecked)]
    pub fn apply_checked(&mut self, input: &str) -> String {
        forma_core::capabilities::apply_checked(&mut self.editor, input).to_string()
    }
}

#[wasm_bindgen]
impl Runtime {
    /// Discover session grants and epoch.
    #[wasm_bindgen(js_name = hostCapabilities)]
    pub fn host_capabilities(&self) -> Result<String, JsValue> {
        forma_core::capabilities::runtime_report(&self.execution)
            .map(|r| r.to_string())
            .map_err(core_error)
    }
    /// Preflight against the current session, never a caller's report.
    pub fn negotiate(&self, input: &str) -> Result<String, JsValue> {
        let report =
            forma_core::capabilities::runtime_report(&self.execution).map_err(core_error)?;
        Ok(forma_core::capabilities::negotiate(input, &report).to_string())
    }
}

/// Compute a virtual inventory transaction using the original JSON text.
#[wasm_bindgen]
pub fn inventory(saved: &str, input: &str) -> String {
    forma_core::factory::inventory::run(saved, input).to_string()
}

/// Advance a finite virtual schedule without a host clock or solver.
#[wasm_bindgen]
pub fn schedule(saved: &str, input: &str) -> String {
    forma_core::factory::schedule::run(saved, input).to_string()
}

/// Compile the same pinned assembly graph as the native Rust host.
#[wasm_bindgen(js_name = compileAssembly)]
pub fn compile_assembly(scene: &str, study: &str) -> Result<String, JsValue> {
    let scene = forma_core::Scene::from_json(scene).map_err(core_error)?;
    forma_core::assembly_graph::compile(&scene, study)
        .map(|graph| graph.to_string())
        .map_err(core_error)
}
