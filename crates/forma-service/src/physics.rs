//! Native MuJoCo ABI binding. All task decisions use forma-core::execution.
pub mod asset_slide;
mod benchmark;
pub mod cad_machine;
mod checkpoint;
pub mod guarded;
pub mod live;
mod live_html;
mod live_project;
mod live_slot;
mod portable;
pub use portable::job;
pub mod navigation;
mod rolling;
pub use rolling::rolling;
pub mod spacer;
mod supply;
pub use supply::stream;
mod camera;
mod tooling;
use forma_core::{
    execution::{Execution, Feedback, Physics},
    physics::{self, Binding},
    Error,
};
#[allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    dead_code,
    clippy::all
)]
mod ffi;
use ffi::*;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    ffi::{CStr, CString},
    path::Path,
    ptr, slice,
};

pub(crate) fn compatible_engine() -> Option<&'static str> {
    // The loader and discovery must enforce the same native ABI.
    (unsafe { mj_version() } == mjVERSION_HEADER as i32).then(engine_version)
}

fn engine_version() -> &'static str {
    // MuJoCo owns this immutable, null-terminated version string.
    unsafe { CStr::from_ptr(mj_versionString()) }
        .to_str()
        .expect("MuJoCo version is ASCII")
}

fn err(message: impl ToString) -> Error {
    Error::new("MUJOCO", "native", &message.to_string())
}

/// Only this object owns the mutable MuJoCo model/data pair.
struct Engine {
    model: *mut mjModel,
    data: *mut mjData,
    bindings: Vec<Binding>,
    initial: Vec<f64>,
    encoder: Option<(String, usize)>,
    // Only rolling path prediction retains a workspace across calls.
    rolling_scratch: std::cell::Cell<Option<Scratch>>,
}
impl Drop for Engine {
    fn drop(&mut self) {
        // Free the cached data while its model is still alive.
        drop(self.rolling_scratch.take());
        unsafe {
            if !self.data.is_null() {
                mj_deleteData(self.data);
            }
            if !self.model.is_null() {
                mj_deleteModel(self.model);
            }
        }
    }
}
struct Vfs(mjVFS);
impl Vfs {
    fn new() -> Self {
        unsafe {
            let mut v = std::mem::MaybeUninit::uninit();
            mj_defaultVFS(v.as_mut_ptr());
            Self(v.assume_init())
        }
    }
    fn add(&mut self, name: &str, bytes: &[u8]) -> Result<(), Error> {
        let name = CString::new(name).map_err(err)?;
        let length = i32::try_from(bytes.len()).map_err(err)?;
        if unsafe { mj_addBufferVFS(&mut self.0, name.as_ptr(), bytes.as_ptr().cast(), length) }
            != 0
        {
            return Err(err("Could not add verified VFS asset"));
        }
        Ok(())
    }
}
impl Drop for Vfs {
    fn drop(&mut self) {
        unsafe {
            mj_deleteVFS(&mut self.0);
        }
    }
}
impl Engine {
    /// Own the compiled model and its data independently of the input buffers.
    fn from_vfs(vfs: &Vfs) -> Result<Self, Error> {
        if compatible_engine().is_none() {
            return Err(err("Native binding requires MuJoCo 4.1.0 ABI"));
        }
        let mut message = [0i8; 2048];
        let filename = CString::new("model.xml").unwrap();
        let model = unsafe {
            mj_loadXML(
                filename.as_ptr(),
                &vfs.0,
                message.as_mut_ptr(),
                message.len() as i32,
            )
        };
        if model.is_null() {
            return Err(err(
                unsafe { CStr::from_ptr(message.as_ptr()) }.to_string_lossy()
            ));
        }
        let mut engine = Self {
            model,
            data: ptr::null_mut(),
            bindings: vec![],
            initial: vec![],
            encoder: None,
            rolling_scratch: Default::default(),
        };
        engine.data = unsafe { mj_makeData(model) };
        if engine.data.is_null() {
            return Err(err("Could not allocate simulation data"));
        }
        Ok(engine)
    }

    /// Load only hash-pinned input through the core's shared MJCF resolver.
    fn new(root: &Path, config: &Value) -> Result<Self, Error> {
        let root = root.canonicalize().map_err(err)?;
        let mut files = BTreeMap::new();
        let mut total = 0;
        for artifact in config["artifacts"]
            .as_array()
            .ok_or_else(|| err("Missing artifacts"))?
        {
            let path = artifact["path"]
                .as_str()
                .ok_or_else(|| err("Missing artifact path"))?;
            let source = root.join(path).canonicalize().map_err(err)?;
            if !source.starts_with(&root) {
                return Err(err("Artifact escapes package"));
            }
            let bytes = std::fs::read(source).map_err(err)?;
            total += bytes.len();
            if total > 128 * 1024 * 1024 {
                return Err(err("Artifacts exceed 128 MiB"));
            }
            physics::verify_asset(
                path,
                &bytes,
                artifact["sha256"]
                    .as_str()
                    .ok_or_else(|| err("Missing hash"))?,
            )?;
            if files.insert(path.to_string(), bytes).is_some() {
                return Err(err("Duplicate artifact"));
            }
        }
        Self::from_inputs(&files, config)
    }

    fn from_inputs(files: &BTreeMap<String, Vec<u8>>, config: &Value) -> Result<Self, Error> {
        let model_path = config["model"]
            .as_str()
            .ok_or_else(|| err("Missing model path"))?;
        let xml = std::str::from_utf8(files.get(model_path).ok_or_else(|| err("Unpinned model"))?)
            .map_err(err)?;
        let prepared = physics::prepare(config, xml)?;
        let mut vfs = Vfs::new();
        vfs.add("model.xml", prepared.xml.as_bytes())?;
        for (name, source) in &prepared.assets {
            vfs.add(name, &files[source])?;
        }
        let mut engine = Self::from_vfs(&vfs)?;
        let metadata = engine.binding_metadata(
            config.get("truck_dispatch").is_some()
                || config.get("transfer_contacts").is_some()
                || config.get("live_process").is_some(),
            config.get("live_program").is_some(),
            [
                "live_assembly",
                "live_assay",
                "live_routing",
                "live_production",
            ]
            .iter()
            .any(|k| config.get(k).is_some()),
        );
        engine.bindings = physics::bind(config, &metadata)?;
        if let Some(process) = config.get("live_process") {
            // The shared model contract requires one passive hinge on this body.
            let roll = process["equipment"]["roll"]
                .as_str()
                .ok_or_else(|| err("Missing spindle"))?;
            let joint = metadata["joint_bodies"]
                .as_array()
                .and_then(|b| b.iter().position(|body| body == roll))
                .ok_or_else(|| err("Missing spindle joint"))?;
            let address = metadata["jnt_qposadr"][joint]
                .as_u64()
                .ok_or_else(|| err("Missing spindle position"))?;
            engine.encoder = Some((format!("body:{roll}:angle_rad"), address as usize));
        }
        unsafe {
            let d = &mut *engine.data;
            for b in &engine.bindings {
                if !b.velocity {
                    *d.qpos.add(b.q) = b.neutral * b.factor;
                }
                *d.ctrl.add(b.a) = b.neutral * b.factor;
            }
            mj_forward(engine.model, engine.data);
            let m = &*engine.model;
            physics::neutral(
                config,
                &metadata,
                &engine.bindings,
                slice::from_raw_parts(d.qfrc_bias, m.nv as usize),
            )?;
            engine.initial = slice::from_raw_parts(d.xpos, m.nbody as usize * 3).to_vec();
        }
        Ok(engine)
    }
    fn name(&self, kind: i32, index: usize) -> String {
        unsafe {
            let p = mj_id2name(self.model, kind, index as i32);
            if p.is_null() {
                format!("{kind}_{index}")
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }
    fn metadata(&self) -> Value {
        self.binding_metadata(false, false, false)
    }
    /// Normalize 4.1 boolean flags to the numeric arrays used by the WASM adapter.
    /// Copy immutable model descriptors across the common validation boundary.
    fn binding_metadata(&self, dock_geometry: bool, gantry: bool, guided: bool) -> Value {
        unsafe {
            let m = &*self.model;
            let nj = m.njnt as usize;
            let nu = m.nu as usize;
            let mut value = json!({"joint_names":(0..nj).map(|i|self.name(3,i)).collect::<Vec<_>>(),"actuator_names":(0..nu).map(|i|self.name(19,i)).collect::<Vec<_>>()});
            macro_rules! field {
                ($name:ident,$len:expr) => {
                    value[stringify!($name)] = json!(if $len == 0 {
                        vec![]
                    } else {
                        slice::from_raw_parts(m.$name, $len).to_vec()
                    });
                };
            }
            value["joint_bodies"] = json!((0..nj)
                .map(|j| self.name(1, *m.jnt_bodyid.add(j) as usize))
                .collect::<Vec<_>>());
            value["body_parents"] = json!((1..m.nbody as usize)
                .map(|i| (
                    self.name(1, i),
                    self.name(1, *m.body_parentid.add(i) as usize)
                ))
                .collect::<std::collections::BTreeMap<_, _>>());
            // Ownership, axes and dimensions come from the compiled model.
            if dock_geometry || gantry || guided {
                let ng = m.ngeom as usize;
                let nb = m.nbody as usize;
                value["neq"] = json!(m.neq);
                value["ntendon"] = json!(m.ntendon);
                value["body_names"] = json!((0..nb).map(|i| self.name(1, i)).collect::<Vec<_>>());
                value["geom_names"] = json!((0..ng).map(|i| self.name(5, i)).collect::<Vec<_>>());
                field!(body_parentid, nb);
                field!(body_pos, nb * 3);
                field!(body_quat, nb * 4);
                field!(qpos0, m.nq as usize);
                field!(jnt_bodyid, nj);
                field!(jnt_axis, nj * 3);
                field!(jnt_pos, nj * 3);
                field!(geom_bodyid, ng);
                field!(geom_contype, ng);
                field!(geom_conaffinity, ng);
                value["gravity"] = json!(m.opt.gravity);
                field!(geom_type, ng);
                field!(geom_size, ng * 3);
                field!(geom_pos, ng * 3);
                field!(geom_quat, ng * 4);
            }
            if guided {
                value["npair"] = json!(m.npair);
                value["nexclude"] = json!(m.nexclude);
                value["nmocap"] = json!(m.nmocap);
                field!(qpos_spring, m.nq as usize);
                field!(jnt_stiffness, nj);
                field!(jnt_stiffnesspoly, nj * 2);
                field!(body_gravcomp, m.nbody as usize);
                field!(body_mass, m.nbody as usize);
                field!(dof_frictionloss, m.nv as usize);
            }
            if gantry {
                let ns = m.nsite as usize;
                let nt = m.ntendon as usize;
                value["site_names"] = json!((0..ns).map(|i| self.name(6, i)).collect::<Vec<_>>());
                field!(site_bodyid, ns);
                field!(site_pos, ns * 3);
                field!(wrap_type, m.nwrap as usize);
                field!(wrap_objid, m.nwrap as usize);
                field!(tendon_stiffness, nt);
                field!(tendon_stiffnesspoly, nt * 2);
                field!(tendon_damping, nt);
                field!(tendon_dampingpoly, nt * 2);
                field!(tendon_frictionloss, nt);
                field!(tendon_armature, nt);
                field!(tendon_lengthspring, nt * 2);
                value["tendon_limited"] = json!((0..nt)
                    .map(|i| u8::from(*m.tendon_limited.add(i)))
                    .collect::<Vec<_>>());
            }
            field!(jnt_type, nj);
            field!(jnt_qposadr, nj);
            field!(jnt_dofadr, nj);
            value["jnt_limited"] = json!((0..nj)
                .map(|i| u8::from(*m.jnt_limited.add(i)))
                .collect::<Vec<_>>());
            field!(jnt_range, nj * 2);
            field!(actuator_trntype, nu);
            field!(actuator_trnid, nu * 2);
            field!(actuator_dyntype, nu);
            field!(actuator_gaintype, nu);
            field!(actuator_biastype, nu);
            field!(actuator_gainprm, nu * 10);
            field!(actuator_biasprm, nu * 10);
            field!(actuator_gear, nu * 6);
            value["actuator_ctrllimited"] = json!((0..nu)
                .map(|i| u8::from(*m.actuator_ctrllimited.add(i)))
                .collect::<Vec<_>>());
            field!(actuator_ctrlrange, nu * 2);
            value["actuator_forcelimited"] = json!((0..nu)
                .map(|i| u8::from(*m.actuator_forcelimited.add(i)))
                .collect::<Vec<_>>());
            field!(actuator_forcerange, nu * 2);
            value
        }
    }
    /// Read actual joint feedback, contact forces and body poses from MuJoCo.
    fn feedback(&self) -> Feedback {
        self.feedback_for(self.data)
    }

    fn feedback_for(&self, data: *mut mjData) -> Feedback {
        unsafe {
            let m = &*self.model;
            let d = &*data;
            let mut observations = BTreeMap::new();
            if let Some((key, q)) = &self.encoder {
                observations.insert(key.clone(), *d.qpos.add(*q));
            }
            observations.insert("max_penetration_mm".into(), 0.0);
            observations.insert("contact_pairs_complete".into(), 1.0);
            observations.insert("body_contact_pairs_complete".into(), 1.0);
            observations.insert("penetration_pairs_complete".into(), 1.0);
            for g in 0..m.ngeom as usize {
                observations.insert(format!("geom:{}:normal_force_n", self.name(5, g)), 0.0);
            }
            for i in 0..d.ncon as usize {
                let c = &*d.contact.add(i);
                let mut force = [0.0; 6];
                mj_contactForce(self.model, data, i as i32, force.as_mut_ptr());
                let max = observations.get_mut("max_penetration_mm").unwrap();
                *max = f64::max(*max, -c.dist * 1000.0);
                if c.geom.iter().all(|g| *g >= 0) {
                    let ba = self.name(1, *m.geom_bodyid.add(c.geom[0] as usize) as usize);
                    let bb = self.name(1, *m.geom_bodyid.add(c.geom[1] as usize) as usize);
                    let key = forma_core::observation::contact_key(&ba, &bb).replacen(
                        "contact:",
                        "body_contact:",
                        1,
                    );
                    *observations.entry(key).or_insert(0.0) += force[0].max(0.0);
                    let a = self.name(5, c.geom[0] as usize);
                    let b = self.name(5, c.geom[1] as usize);
                    let contact_key = forma_core::observation::contact_key(&a, &b);
                    *observations.entry(contact_key.clone()).or_insert(0.0) += force[0].max(0.0);
                    let depth = (-c.dist * 1000.0).max(0.0);
                    if depth > 0.0 {
                        let depth_key = contact_key.replacen("contact:", "penetration_pair_mm:", 1);
                        let maximum = observations.entry(depth_key).or_insert(0.0);
                        *maximum = f64::max(*maximum, depth);
                    }
                } else {
                    observations.insert("contact_pairs_complete".into(), 0.0);
                    observations.insert("body_contact_pairs_complete".into(), 0.0);
                    observations.insert("penetration_pairs_complete".into(), 0.0);
                }
                for g in c.geom {
                    if g >= 0 {
                        *observations
                            .entry(format!("geom:{}:normal_force_n", self.name(5, g as usize)))
                            .or_insert(0.0) += force[0].max(0.0);
                    }
                }
            }
            for i in 1..m.nbody as usize {
                let name = self.name(1, i);
                let mut squared = 0.0;
                for (k, axis) in ["x", "y", "z"].iter().enumerate() {
                    let position = *d.xpos.add(i * 3 + k);
                    observations.insert(format!("body:{name}:{axis}_mm"), position * 1000.0);
                    squared += (position - self.initial[i * 3 + k]).powi(2);
                }
                observations.insert(format!("body:{name}:travel_mm"), squared.sqrt() * 1000.0);
                let mut velocity = [0.0; 6];
                mj_objectVelocity(self.model, data, 1, i as i32, velocity.as_mut_ptr(), 0);
                observations.insert(
                    format!("body:{name}:linear_speed_m_s"),
                    velocity[3..].iter().map(|v| v * v).sum::<f64>().sqrt(),
                );
                observations.insert(
                    format!("body:{name}:angular_speed_rad_s"),
                    velocity[..3].iter().map(|v| v * v).sum::<f64>().sqrt(),
                );
                for k in 0..9 {
                    observations
                        .insert(format!("body:{name}:rotation_{k}"), *d.xmat.add(i * 9 + k));
                }
            }
            for i in 0..m.nsite as usize {
                let name = self.name(6, i);
                for (k, axis) in ["x", "y", "z"].iter().enumerate() {
                    observations.insert(
                        format!("site:{name}:{axis}_mm"),
                        *d.site_xpos.add(i * 3 + k) * 1000.0,
                    );
                }
                for k in 0..9 {
                    observations.insert(
                        format!("site:{name}:rotation_{k}"),
                        *d.site_xmat.add(i * 9 + k),
                    );
                }
            }
            let mut joints = vec![];
            for j in 0..m.njnt as usize {
                let kind = *m.jnt_type.add(j);
                if *m.jnt_limited.add(j) && [2, 3].contains(&kind) {
                    joints.push([
                        *d.qpos.add(*m.jnt_qposadr.add(j) as usize),
                        *m.jnt_range.add(j * 2),
                        *m.jnt_range.add(j * 2 + 1),
                        if kind == 3 {
                            std::f64::consts::PI / 180.0
                        } else {
                            0.001
                        },
                    ]);
                }
            }
            let fault = if d.warning.iter().any(|w| w.number > 0)
                || slice::from_raw_parts(d.qpos, m.nq as usize)
                    .iter()
                    .chain(slice::from_raw_parts(d.qvel, m.nv as usize))
                    .any(|x| !x.is_finite())
            {
                Some("MuJoCo solver warning or nonfinite state".into())
            } else {
                None
            };
            Feedback {
                time_s: d.time,
                positions: self
                    .bindings
                    .iter()
                    .map(|b| {
                        let reading = if b.velocity {
                            *d.qvel.add(b.d)
                        } else {
                            *d.qpos.add(b.q)
                        };
                        (b.id.clone(), reading / b.factor)
                    })
                    .collect(),
                observations,
                fault,
                joints,
            }
        }
    }
}

/// Owns independent engine data. Guarded execution can promote the entire
/// allocation after validation. Other trials simply drop it.
struct Scratch(*mut mjData);
impl Drop for Scratch {
    fn drop(&mut self) {
        unsafe {
            mj_deleteData(self.0);
        }
    }
}

fn solve_cartesian(
    engine: &Engine,
    config: &Value,
    request: &forma_core::observation::ObservationRequest,
    position_scene_m: [f64; 3],
    tool_z_scene: Option<[f64; 3]>,
) -> Result<Value, Error> {
    use forma_core::ik::Pose;
    let site = request
        .scope
        .tcp_site
        .as_ref()
        .ok_or_else(|| err("No authorized TCP"))?;
    let site_id = (0..unsafe { (*engine.model).nsite } as usize)
        .find(|&i| engine.name(6, i) == *site)
        .ok_or_else(|| err("Missing TCP site in compiled model"))?;
    let scratch = Scratch(unsafe { mj_makeData(engine.model) });
    if scratch.0.is_null() {
        std::mem::forget(scratch);
        return Err(err("Cannot allocate IK scratch state"));
    }
    unsafe {
        mj_copyData(scratch.0, engine.model, engine.data);
    }
    forma_core::ik::solve_scoped(
        config,
        request,
        &engine.feedback(),
        position_scene_m,
        tool_z_scene,
        |q| unsafe {
            for (id, value) in q {
                let binding = engine
                    .bindings
                    .iter()
                    .find(|b| &b.id == id)
                    .ok_or_else(|| err("Unknown Cartesian axis"))?;
                *(*scratch.0).qpos.add(binding.q) = *value;
            }
            mj_kinematics(engine.model, scratch.0);
            let d = &*scratch.0;
            Ok(Pose {
                position: std::array::from_fn(|i| *d.site_xpos.add(site_id * 3 + i)),
                tool_z: std::array::from_fn(|i| *d.site_xmat.add(site_id * 9 + i * 3 + 2)),
            })
        },
    )
}

/// Evaluate a proposed grasp in disposable MuJoCo data. Only generalized
/// coordinates of the hypothetical arm/jaw pose are changed, never live state.
fn grasp_feasibility(
    engine: &Engine,
    config: &Value,
    request: &forma_core::observation::ObservationRequest,
    execution: &Execution,
    goal: &forma_core::grasp::GraspGoal,
) -> Result<Value, Error> {
    use forma_core::grasp::{CollisionSample, ContactSample};
    let preview = forma_core::grasp::prepare(execution, config, request, goal)?;
    let solved = match solve_cartesian(
        engine,
        config,
        request,
        goal.position_scene_m,
        goal.tool_z_scene,
    ) {
        Ok(solved) => solved,
        Err(error) if error.code == "IK" => {
            return Ok(json!({"status":"ik_not_established","executed":false,
                "dynamic_grasp_verified":false,"path_verified":false,
                "runtime_revision":goal.expected_revision,"reason":error.message}));
        }
        Err(error) => return Err(error),
    };
    let arm_targets: BTreeMap<String, f64> =
        serde_json::from_value(solved["targets"].clone()).map_err(err)?;
    let scratch = Scratch(unsafe { mj_makeData(engine.model) });
    if scratch.0.is_null() {
        return Err(err("Cannot allocate grasp scratch state"));
    }
    let robot_bodies: std::collections::BTreeSet<String> = unsafe {
        let m = &*engine.model;
        let roots: std::collections::BTreeSet<usize> = (0..m.njnt as usize)
            .filter(|&j| {
                engine
                    .bindings
                    .iter()
                    .any(|b| b.q == *m.jnt_qposadr.add(j) as usize)
            })
            .map(|j| *m.jnt_bodyid.add(j) as usize)
            .collect();
        (1..m.nbody as usize)
            .filter(|&body| {
                let mut ancestor = body;
                while ancestor != 0 {
                    if roots.contains(&ancestor) {
                        return true;
                    }
                    ancestor = *m.body_parentid.add(ancestor) as usize;
                }
                false
            })
            .map(|body| engine.name(1, body))
            .collect()
    };
    let mut result = forma_core::grasp::screen(&preview, &arm_targets, |targets| unsafe {
        let m = &*engine.model;
        mj_copyData(scratch.0, engine.model, engine.data);
        for (id, value) in targets {
            let binding = engine
                .bindings
                .iter()
                .find(|b| &b.id == id)
                .ok_or_else(|| err("Unknown preview axis"))?;
            *(*scratch.0).qpos.add(binding.q) = value * binding.factor;
        }
        mj_forward(engine.model, scratch.0);
        let d = &*scratch.0;
        // Bound memory and do not certify a partially collected contact set.
        let count = d.ncon as usize;
        let mut complete = count <= 4096 && d.warning.iter().all(|w| w.number == 0);
        let mut contacts = Vec::with_capacity(count.min(4096));
        for i in 0..count.min(4096) {
            let c = &*d.contact.add(i);
            if c.geom.iter().any(|g| *g < 0 || i64::from(*g) >= m.ngeom) || !c.dist.is_finite() {
                complete = false;
                continue;
            }
            let ids = c.geom.map(|g| g as usize);
            contacts.push(ContactSample {
                geoms: ids.map(|g| engine.name(5, g)),
                bodies: ids.map(|g| engine.name(1, *m.geom_bodyid.add(g) as usize)),
                distance_m: c.dist,
            });
        }
        Ok(CollisionSample {
            complete,
            contacts,
            robot_bodies: robot_bodies.clone(),
        })
    })?;
    result["runtime_revision"] = json!(goal.expected_revision);
    result["epoch"] = json!(goal.epoch);
    result["ik"] = solved;
    if goal.dynamic {
        let mut fork = engine.preview_copy()?;
        let geometry_bodies = geometry_names(engine);
        result["dynamic"] = forma_core::grasp::dynamic_preview(
            execution,
            config,
            request,
            goal,
            &arm_targets,
            &mut fork,
            &geometry_bodies,
        )?;
        result["dynamic"]["integration_state_copy"] = json!("mj_copyData");
    }
    Ok(result)
}

impl Engine {
    fn preview_copy(&self) -> Result<PreviewEngine<'_>, Error> {
        self.refresh_preview(None)
    }

    fn refresh_preview(&self, spare: Option<Scratch>) -> Result<PreviewEngine<'_>, Error> {
        let scratch = match spare {
            Some(data) => data,
            None => {
                let data = unsafe { mj_makeData(self.model) };
                if data.is_null() {
                    return Err(err("Cannot allocate preview scratch state"));
                }
                Scratch(data)
            }
        };
        // Copy on every checkout, including controls, velocities and solver warm start.
        // The spare comes only from this engine and is exclusively owned here.
        if unsafe { mj_copyData(scratch.0, self.model, self.data) }.is_null() {
            return Err(err("Cannot refresh preview scratch state"));
        }
        Ok(PreviewEngine {
            engine: self,
            scratch,
        })
    }

    fn with_rolling_preview(
        &self,
        run: impl FnOnce(&mut PreviewEngine<'_>) -> Result<Feedback, Error>,
    ) -> Result<Feedback, Error> {
        // Take ownership before calling out. A nested preview must obtain its
        // own data. Errors and unwinding drop the checked-out scratch normally.
        let mut preview = self.refresh_preview(self.rolling_scratch.take())?;
        let feedback = run(&mut preview)?;
        if feedback.fault.is_none() {
            self.rolling_scratch.set(Some(preview.scratch));
        }
        Ok(feedback)
    }

    fn step_data(
        &self,
        data: *mut mjData,
        controls: &BTreeMap<String, f64>,
        cost: Option<&mut benchmark::Cost>,
    ) -> Feedback {
        unsafe {
            for b in &self.bindings {
                *(*data).ctrl.add(b.a) = controls[&b.id] * b.factor;
            }
            let step = || mj_step(self.model, data);
            let forward = || mj_forward(self.model, data);
            if let Some(cost) = cost {
                cost.measure(data, step, forward);
            } else {
                step();
                forward();
            }
        }
        self.feedback_for(data)
    }
}

impl Physics for Engine {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        Ok(self.step_data(self.data, controls, None))
    }
}

/// Trial MuJoCo data. The immutable model is borrowed from live.
struct PreviewEngine<'a> {
    engine: &'a Engine,
    scratch: Scratch,
}
impl Physics for PreviewEngine<'_> {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        Ok(self.engine.step_data(self.scratch.0, controls, None))
    }
}
/// Execute a saved package with the exact task engine exported through WASM.
pub fn execute(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let (mut args, pause) = match args {
        [package, task, flag, number] if flag == "--pause-in-action" => {
            let root = Path::new(package).parent().ok_or("Missing project")?;
            if root.join("machine-package.json") != Path::new(package)
                || root.join("task.json") != Path::new(task)
            {
                return Err("Use machine-package.json and task.json in the same project".into());
            }
            (&args[..2], Some(number.parse::<usize>()?))
        }
        _ => (args, None),
    };
    let mut cancel_ms = None;
    let mut benchmark_out = None;
    while let [rest @ .., flag, value] = args {
        if value.is_empty() || value.starts_with("--") {
            break;
        }
        match flag.as_str() {
            "--benchmark-out" if benchmark_out.is_none() => benchmark_out = Some(Path::new(value)),
            "--cancel-after-ms" if cancel_ms.is_none() => {
                let ms = value.parse::<u32>()?;
                if ms == 0 || ms % 20 != 0 {
                    return Err("Cancellation requires a positive multiple of 20 ms".into());
                }
                cancel_ms = Some(ms);
            }
            _ => break,
        }
        args = rest;
    }
    if !(2..=3).contains(&args.len()) || args.iter().any(|arg| arg.starts_with("--")) {
        return Err(
            "Usage: forma-service execute PACKAGE.json TASK.json [OBSERVATION_REQUEST.json] [--cancel-after-ms MS] [--benchmark-out FILE]".into(),
        );
    }
    let package_path = Path::new(&args[0]);
    let root = package_path.parent().unwrap_or(Path::new("."));
    let read = |p: &Path| -> Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::from_slice(&std::fs::read(p)?)?)
    };
    let package = read(package_path)?;
    let config = read(&root.join("configuration.json"))?;
    let task = read(Path::new(&args[1]))?;
    let mut engine = Engine::new(root, &config)?;
    let dt = unsafe { (*engine.model).opt.timestep };
    let mut execution = Execution::new(&package, &task, &config, dt, engine.feedback())?;
    if let Some(number) = pause {
        return checkpoint::capture(root, &config, execution, &mut engine, number);
    }
    execution.start()?;
    let mut cost = benchmark::Cost::default();
    let initial_time = unsafe { (*engine.data).time };
    let start = std::time::Instant::now();
    let mut failure = None;
    let mut elapsed_ms = 0_u64;
    while execution.is_running() {
        if cancel_ms.map(u64::from) == Some(elapsed_ms) {
            execution.cancel();
            break;
        }
        elapsed_ms += 20;
        let result = if benchmark_out.is_some() {
            execution.advance(
                0.02,
                &mut benchmark::Measured {
                    engine: &mut engine,
                    cost: &mut cost,
                },
            )
        } else {
            execution.advance(0.02, &mut engine)
        };
        if let Err(error) = result {
            failure = Some(error);
            break;
        }
    }
    // Stop before snapshot generation, observation requests, and output I/O.
    let wall = start.elapsed();
    let mut report = execution.snapshot();
    if let Some(path) = args.get(2) {
        let request: forma_core::observation::ObservationRequest =
            serde_json::from_slice(&std::fs::read(path)?)?;
        if let Ok(feedback) = execution.observation_feedback() {
            report["observation"] = serde_json::to_value(request.project(&config, feedback)?)?;
        } else {
            report["observation"] = Value::Null;
        }
    }
    report["engine_version"] = json!(engine_version());
    report["host"] = json!("native-rust");
    report["wall_seconds"] = json!(start.elapsed().as_secs_f64());
    let mut output = serde_json::to_string_pretty(&report)?;
    output.push('\n');
    if let Some(path) = benchmark_out {
        let simulated_s = unsafe { (*engine.data).time } - initial_time;
        let metrics = cost.report(&report["status"], dt, simulated_s, wall, output.as_bytes());
        // Publish only a complete sidecar, never overwrite an input or an earlier run.
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        serde_json::to_writer_pretty(&mut file, &metrics)?;
        file.persist_noclobber(path)?;
    }
    print!("{output}");
    if report["status"] == "cancelled" {
        return Err("Execution cancelled".into());
    }
    if let Some(error) = failure {
        return Err(error.into());
    }
    Ok(())
}

fn geometry_names(engine: &Engine) -> std::collections::BTreeMap<String, String> {
    let m = unsafe { &*engine.model };
    (0..m.ngeom as usize)
        .map(|id| {
            (
                engine.name(5, id),
                engine.name(1, unsafe { *m.geom_bodyid.add(id) } as usize),
            )
        })
        .collect()
}

/// Project diagnostic-only rejected-step measurements to the trusted geometry scope.
fn scoped_fault(
    engine: &Engine,
    request: &forma_core::observation::ObservationRequest,
    execution: &Execution,
) -> Option<Value> {
    let geometry_bodies = geometry_names(engine);
    execution.scoped_fault_diagnostic_with_bodies(
        &request.scope.geoms,
        &request.scope.bodies,
        &geometry_bodies,
    )
}

/// Run a single trusted local interactive session over newline-delimited JSON.
/// The agent host owns authorization and scope; this process owns physics.
pub fn interactive(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    use forma_core::{execution::ActionRequest, observation::ObservationRequest};
    use std::io::{BufRead, Write};

    let (args, output) = match args {
        [_, _, flag, path] if flag == "--save-live" => (&args[..2], Some(Path::new(path))),
        _ => (args, None),
    };
    let vision = args.len() == 3 && args[2] == "--scoped-vision";
    let verify_locator = args.len() == 3 && args[2] == "--verify-locator";
    let mut registry = if args.len() == 4 && args[2] == "--tool-certificate" {
        Some(tooling::Registry::new(serde_json::from_slice(
            &std::fs::read(&args[3])?,
        )?)?)
    } else {
        None
    };
    if args.len() != 2 && !vision && !verify_locator && registry.is_none() {
        return Err(
            "Usage: forma-service interactive PACKAGE.json OBSERVATION_REQUEST.json [--scoped-vision | --verify-locator | --tool-certificate FILE | --save-live FILE]".into(),
        );
    }
    let package_path = Path::new(&args[0]);
    let root = package_path.parent().unwrap_or(Path::new("."));
    let (package, config, mut request, mut engine, export): (
        Value,
        Value,
        ObservationRequest,
        _,
        _,
    ) = if let Some(dest) = output {
        if engine_version() != "4.1.0"
            || package_path != root.join("machine-package.json")
            || Path::new(&args[1]) != root.join("observation.json")
        {
            return Err("Expected MuJoCo 4.1.0 and the standard workcell filenames".into());
        }
        let files = forma_core::execution::live::read_inputs(|name| {
            crate::scene_package::read_file(root, name)
        })?;
        let config = serde_json::from_slice(&files["configuration.json"])?;
        let engine = Engine::from_inputs(&files, &config)?;
        (
            serde_json::from_slice(&files["machine-package.json"])?,
            config,
            serde_json::from_slice(&files["observation.json"])?,
            engine,
            Some((dest, files)),
        )
    } else {
        let config = serde_json::from_slice(&std::fs::read(root.join("configuration.json"))?)?;
        let engine = Engine::new(root, &config)?;
        (
            serde_json::from_slice(&std::fs::read(package_path)?)?,
            config,
            serde_json::from_slice(&std::fs::read(&args[1])?)?,
            engine,
            None,
        )
    };
    let dt = unsafe { (*engine.model).opt.timestep };
    let mut execution =
        Execution::for_observation(&package, &config, dt, engine.feedback(), &request)?;
    // Recompute the proof in the process that actually grants the lease.
    let mut locator =
        if verify_locator || (registry.is_some() && request.scene.id == "twin-stop-locator") {
            Some(forma_core::locator::Trial::new(
                request.project_execution(&config, &execution)?,
            )?)
        } else {
            None
        };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    writeln!(
        stdout,
        "{}",
        json!({"ready":true,"host":"native-rust","engine_version":engine_version()})
    )?;
    stdout.flush()?;
    let mut cartesian_requests: BTreeMap<String, (Value, ActionRequest)> = BTreeMap::new();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.len() > 65536 {
            return Err("Interactive request exceeds 64 KiB".into());
        }
        let response = (|| -> Result<Value, Box<dyn std::error::Error>> {
            let command: Value = serde_json::from_str(&line)?;
            if let Some(tools) = &registry {
                tools.authorize(&command)?;
            }
            match command["op"].as_str() {
                Some("host_capabilities") => {
                    Ok(forma_core::capabilities::runtime_report(&execution)?)
                }
                Some("negotiate") => Ok(forma_core::capabilities::negotiate(
                    &command["probe"].to_string(),
                    &forma_core::capabilities::runtime_report(&execution)?,
                )),
                Some("save_live") => {
                    let (path, files) = export.as_ref().ok_or("Start with --save-live FILE")?;
                    let bytes = execution.save_live(
                        files.clone(),
                        checkpoint::live_integration(&engine)?,
                        vec![],
                    )?;
                    live::publish(path, &bytes)?;
                    Ok(json!({"saved":true,"revision":execution.runtime_revision()}))
                }
                Some("locator_evidence") => {
                    let trial = locator.as_ref().ok_or("Locator verification disabled")?;
                    if command != json!({"op":"locator_evidence"}) {
                        return Err("Read-only locator query".into());
                    }
                    let mut proof =
                        trial.verdict(execution.runtime_revision().ok_or("Missing revision")?);
                    proof["solver"] =
                        json!({"engine":"MuJoCo","version":engine_version(),"timestep_s":dt});
                    Ok(proof)
                }
                Some("tooling") => {
                    let tools = registry.as_mut().ok_or("No host verification")?;
                    request.identity.runtime_revision =
                        execution.runtime_revision().ok_or("Missing revision")?;
                    if command["action"] == "register" {
                        if let Some(trial) = &locator {
                            let proof = trial.verdict(request.identity.runtime_revision);
                            if proof["status"] != "passed"
                                || proof["assembly_evidence"]["all_seated"] != true
                            {
                                return Err("A current native locator proof is required".into());
                            }
                        }
                    }
                    tools.handle(&command, &request.project_execution(&config, &execution)?)
                }
                Some("observe") => {
                    request.identity.runtime_revision = execution
                        .runtime_revision()
                        .ok_or("Missing runtime revision")?;
                    let observation = request.project_execution(&config, &execution)?;
                    let mut capabilities = execution.interactive_capabilities()?;
                    capabilities["cartesian"] = if request.scope.tcp_site.is_some() {
                        config["cartesian"].clone()
                    } else {
                        Value::Null
                    };
                    capabilities["wait_max_seconds"] = json!(2.0);
                    capabilities["grasp_feasibility"] = json!({"available":request.scope.tcp_site.is_some() && !request.scope.gripper_axes.is_empty() && capabilities["actions"].as_array().is_some_and(|actions|actions.iter().any(|a|!a["completion"]["bilateral"].is_null())),"mode":"frozen_world_kinematic_closure","dynamic_grasp_verified":false});
                    Ok(json!({"observation":observation,"capabilities":capabilities}))
                }
                Some("capture_image") => {
                    if !vision {
                        return Err("Vision disabled by host".into());
                    }
                    if command["epoch"] != request.identity.epoch
                        || command["expected_revision"].as_u64().is_none()
                        || command["expected_revision"].as_u64() != execution.runtime_revision()
                    {
                        return Err("Stale camera request".into());
                    }
                    let mut result = camera::capture(
                        &engine,
                        &request.scope.geoms,
                        command["view"].as_str().ok_or("Camera view required")?,
                    )?;
                    result["epoch"] = json!(request.identity.epoch);
                    result["runtime_revision"] = json!(execution.runtime_revision());
                    Ok(result)
                }
                Some("capabilities") => Ok(execution.interactive_capabilities()?),
                Some("fault_diagnostic") => {
                    Ok(json!({"fault_diagnostic":scoped_fault(&engine, &request, &execution)}))
                }
                Some("settle") => {
                    let mut sample = request.clone();
                    let mut recorded = Vec::new();
                    let mut result = forma_core::planning::settle(
                        &mut execution,
                        command["epoch"].as_str().ok_or("Missing epoch")?,
                        command["expected_revision"]
                            .as_u64()
                            .ok_or("Missing revision")?,
                        &request.scope.geoms,
                        &mut engine,
                        |state| {
                            if command["record_observations"] == true {
                                sample.identity.runtime_revision = state
                                    .runtime_revision()
                                    .ok_or_else(|| err("Missing revision"))?;
                                recorded.push(sample.project_execution(&config, state)?);
                            }
                            Ok(())
                        },
                    )?;
                    if command["record_observations"] == true {
                        result["recorded_observations"] = json!(recorded);
                    }
                    Ok(result)
                }
                Some("wait") => {
                    if command["epoch"].as_str() != execution.runtime_epoch()
                        || command["expected_revision"].as_u64() != execution.runtime_revision()
                    {
                        return Err("Stale wait request".into());
                    }
                    let seconds = command["seconds"].as_f64().ok_or("Missing wait seconds")?;
                    // Preserve the original wait contract. Optional evidence uses the
                    // same core hold operation, not a second physical stepping path.
                    if !seconds.is_finite() || seconds <= 0.0 || seconds > 2.0 {
                        return Err("Invalid wait duration".into());
                    }
                    let mut recorded_observations = Vec::new();
                    if command["record_observations"] == true {
                        let dt = unsafe { (*engine.model).opt.timestep };
                        let steps = (seconds / dt + 1e-9).floor() as usize;
                        if steps == 0 {
                            return Err("Wait shorter than one physics step".into());
                        }
                        let batch = (0.02 / dt).floor().max(1.0) as usize;
                        let mut remaining = steps;
                        while remaining > 0 {
                            let count = remaining.min(batch);
                            execution.wait(count as f64 * dt, &mut engine)?;
                            request.identity.runtime_revision =
                                execution.runtime_revision().ok_or("Missing revision")?;
                            recorded_observations
                                .push(request.project_execution(&config, &execution)?);
                            remaining -= count;
                        }
                    } else {
                        execution.wait(seconds, &mut engine)?;
                    }
                    request.identity.runtime_revision =
                        execution.runtime_revision().ok_or("Missing revision")?;
                    let mut result = json!({
                        "observation": request.project_execution(&config, &execution)?,
                        "controls_maintained": true
                    });
                    if let Some(trial) = &mut locator {
                        trial.record(&command, &recorded_observations);
                    }
                    if command["record_observations"] == true {
                        result["recorded_observations"] = json!(recorded_observations);
                    }
                    Ok(result)
                }
                Some("check_trajectory_feasibility" | "plan_trajectory") => {
                    let goal: forma_core::trajectory::TrajectoryGoal =
                        serde_json::from_value(command["goal"].clone())?;
                    forma_core::trajectory::validate_goal(&execution, &config, &request, &goal)?;
                    let solved = if let Some(position) = goal.position_scene_m {
                        match solve_cartesian(
                            &engine,
                            &config,
                            &request,
                            position,
                            goal.tool_z_scene,
                        ) {
                            Ok(solved) => Some(solved),
                            Err(error) if error.code == "IK" => {
                                return Ok(json!({"status":"ik_not_established","executed":false,
                                    "preview_only":true,"path_verified":false,
                                    "runtime_revision":goal.expected_revision,"epoch":goal.epoch}));
                            }
                            Err(error) => return Err(error.into()),
                        }
                    } else {
                        None
                    };
                    let fresh = || engine.preview_copy();
                    let geometry_bodies = geometry_names(&engine);
                    let mut result = if command["op"] == "plan_trajectory" {
                        forma_core::planning::plan(
                            &execution,
                            &config,
                            &request,
                            &goal,
                            solved.as_ref(),
                            &geometry_bodies,
                            fresh,
                        )?
                    } else {
                        forma_core::trajectory::preview(
                            &execution,
                            &config,
                            &request,
                            &goal,
                            solved.as_ref(),
                            &mut fresh()?,
                            &geometry_bodies,
                        )?
                    };
                    result["integration_state_copy"] = json!("mj_copyData");
                    Ok(result)
                }
                Some("check_grasp_feasibility") => {
                    let goal = serde_json::from_value(command["goal"].clone())?;
                    Ok(grasp_feasibility(
                        &engine, &config, &request, &execution, &goal,
                    )?)
                }
                Some("check_reachability") => {
                    execution.observation_feedback()?;
                    if execution.status() != "waiting_for_action" {
                        return Err("Runtime not idle".into());
                    }
                    let position: [f64; 3] =
                        serde_json::from_value(command["position_scene_m"].clone())?;
                    let tool_z: Option<[f64; 3]> =
                        serde_json::from_value(command["tool_z_scene"].clone())?;
                    let mut result = solve_cartesian(&engine, &config, &request, position, tool_z)?;
                    result["runtime_revision"] = json!(execution.runtime_revision());
                    Ok(result)
                }
                Some("dispatch")
                | Some("move_end_effector")
                | Some("set_gripper")
                | Some("checked_gripper") => {
                    let mut action: ActionRequest =
                        serde_json::from_value(command["action"].clone())?;
                    let cartesian = command["op"] == "move_end_effector";
                    if cartesian {
                        if let Some((previous, resolved)) =
                            cartesian_requests.get(&action.request_id)
                        {
                            if previous != &command {
                                return Err(
                                    "Cartesian request ID reused with different payload".into()
                                );
                            }
                            action = resolved.clone();
                        } else {
                            if execution.status() != "waiting_for_action"
                                || execution.runtime_revision() != Some(action.expected_revision)
                                || execution.runtime_epoch() != Some(action.epoch.as_str())
                                || execution.request_receipt(&action.request_id).is_some()
                            {
                                return Err("Stale, busy, or reused Cartesian request".into());
                            }
                            let contract = &config["cartesian"];
                            if contract["action_id"].as_str() != Some(action.action_id.as_str())
                                || !action.parameters.is_empty()
                            {
                                return Err(
                                    "Unauthorized Cartesian action or supplied joint parameters"
                                        .into(),
                                );
                            }
                            let position: [f64; 3] =
                                serde_json::from_value(command["position_scene_m"].clone())?;
                            let tool_z: Option<[f64; 3]> =
                                serde_json::from_value(command["tool_z_scene"].clone())?;
                            let solved =
                                solve_cartesian(&engine, &config, &request, position, tool_z)?;
                            let caps = execution.interactive_capabilities()?;
                            let def = caps["actions"]
                                .as_array()
                                .and_then(|a| a.iter().find(|v| v["action_id"] == action.action_id))
                                .ok_or("Cartesian action not authorized")?;
                            let parameters = def["parameters"]
                                .as_object()
                                .ok_or("Missing Cartesian parameters")?;
                            let targets =
                                solved["targets"].as_object().ok_or("Missing IK targets")?;
                            if parameters.len() != targets.len()
                                || def["fixed_targets"]
                                    .as_object()
                                    .is_none_or(|o| !o.is_empty())
                            {
                                return Err(
                                    "Cartesian action must map exactly to solved axes".into()
                                );
                            }
                            for (name, definition) in parameters {
                                let axis = definition["axis_id"]
                                    .as_str()
                                    .ok_or("Invalid axis mapping")?;
                                action.parameters.insert(
                                    name.clone(),
                                    targets
                                        .get(axis)
                                        .and_then(Value::as_f64)
                                        .ok_or("Missing solved axis")?,
                                );
                            }
                        }
                    } else if cartesian_requests.contains_key(&action.request_id) {
                        return Err("Request ID belongs to Cartesian operation".into());
                    }
                    // A checked close is one synchronous transaction. There is no
                    // externally supplied preview, cached permit or intervening writer.
                    let checked = command["op"] == "checked_gripper";
                    let mut forecast = None;
                    if checked {
                        let caps = execution.interactive_capabilities()?;
                        let is_grip = caps["actions"].as_array().is_some_and(|actions| {
                            actions.iter().any(|a| {
                                a["action_id"] == action.action_id && a["handler"] == "grip"
                            })
                        });
                        let duplicate = execution.request_receipt(&action.request_id).is_some();
                        // dispatch_gripper validates exact idempotent retries and rejects ID collisions.
                        if is_grip && !duplicate {
                            let mut scratch = engine.preview_copy()?;
                            let preview = forma_core::grasp::immediate_closure(
                                &execution,
                                &request,
                                &action,
                                &mut scratch,
                                &geometry_names(&engine),
                            )?;
                            if preview["status"] != "completed_candidate_closure" {
                                return Ok(json!({"status":"closure_declined","executed":false,
                                    "closure_preview":preview, "observe_required":true,
                                    "guidance":"No motion occurred. Inspect the prediction and measured state, reposition or change the command before retrying, or stop if uncertain."}));
                            }
                            forecast = Some(preview);
                        }
                    }
                    let receipt = if checked || command["op"] == "set_gripper" {
                        execution.dispatch_gripper(action.clone(), &request.scope.gripper_axes)?
                    } else {
                        execution.dispatch(action.clone())?
                    };
                    if cartesian {
                        cartesian_requests
                            .entry(action.request_id.clone())
                            .or_insert((command.clone(), action));
                    }
                    // A duplicate receipt must never trigger another action.
                    let mut recorded_observations = Vec::new();
                    if receipt["status"] == "accepted" {
                        while execution.is_running() {
                            if execution.advance(0.02, &mut engine).is_err() {
                                break;
                            }
                            if command["record_observations"] == true {
                                let mut sample_request = request.clone();
                                sample_request.identity.runtime_revision = execution
                                    .runtime_revision()
                                    .ok_or("Missing sample revision")?;
                                recorded_observations.push(
                                    sample_request
                                        .project(&config, execution.observation_feedback()?)?,
                                );
                            }
                        }
                    }
                    let snapshot = execution.snapshot();
                    let current = snapshot["requests"]
                        .as_array()
                        .and_then(|items| {
                            items
                                .iter()
                                .find(|r| r["request_id"] == receipt["request_id"])
                        })
                        .ok_or("Missing request receipt")?;
                    let completion = snapshot["receipts"]
                        .as_array()
                        .and_then(|receipts| {
                            receipts.iter().find(|item| {
                                item["action_id"] == current["action_id"]
                                    && item["time_s"] == current["time_s"]
                            })
                        })
                        .map(|item| {
                            json!({
                                "action_id":item["action_id"],"status":item["status"],
                                "time_s":item["time_s"],"dwell_s":item["dwell_s"],
                                "contact_object":item["contact_object"]
                            })
                        });
                    let feedback: forma_core::execution::Feedback =
                        serde_json::from_value(current["feedback"].clone())?;
                    let mut receipt_request = request.clone();
                    receipt_request.identity.runtime_revision = current["runtime_revision"]
                        .as_u64()
                        .ok_or("Missing receipt revision")?;
                    let observation = if current["feedback_valid"] == true {
                        Some(receipt_request.project(&config, &feedback)?)
                    } else {
                        None
                    };
                    let cartesian_error_m = if cartesian {
                        let target: [f64; 3] =
                            serde_json::from_value(command["position_scene_m"].clone())?;
                        observation
                            .as_ref()
                            .and_then(|o| o.tcp_scene_m)
                            .map(|actual| {
                                actual
                                    .iter()
                                    .zip(target)
                                    .map(|(a, b)| (a - b).powi(2))
                                    .sum::<f64>()
                                    .sqrt()
                            })
                    } else {
                        None
                    };
                    let cartesian_direction_error = if cartesian {
                        let target: Option<[f64; 3]> =
                            serde_json::from_value(command["tool_z_scene"].clone())?;
                        observation
                            .as_ref()
                            .and_then(|o| o.tcp_rotation_scene_xyzw)
                            .zip(target)
                            .map(|([x, y, z, w], target)| {
                                let actual = [
                                    2.0 * (x * z + w * y),
                                    2.0 * (y * z - w * x),
                                    1.0 - 2.0 * (x * x + y * y),
                                ];
                                actual
                                    .iter()
                                    .zip(target)
                                    .map(|(a, b)| (a - b).powi(2))
                                    .sum::<f64>()
                                    .sqrt()
                            })
                    } else {
                        None
                    };
                    let mut scoped_receipt = current.clone();
                    scoped_receipt
                        .as_object_mut()
                        .ok_or("Invalid receipt")?
                        .remove("feedback");
                    if current["status"] == "faulted" {
                        scoped_receipt["fault_diagnostic"] =
                            json!(scoped_fault(&engine, &request, &execution));
                    }
                    if let Some(trial) = &mut locator {
                        if current["status"] == "completed" && current["feedback_valid"] == true {
                            trial.record(&command, &recorded_observations);
                        } else {
                            trial.record(&command, &[]);
                        }
                    }
                    let mut response = json!({"receipt":scoped_receipt,"status":snapshot["status"],
                        "observation":observation,"feedback_valid":current["feedback_valid"],
                        "completion":completion,
                        "recorded_observations":recorded_observations,
                        "cartesian_error_m":cartesian_error_m,
                        "cartesian_direction_error":cartesian_direction_error,
                        "cartesian_verified":if cartesian {Some(current["status"]=="completed" && cartesian_error_m.is_some_and(|v|v<=0.002) && (command["tool_z_scene"].is_null() || cartesian_direction_error.is_some_and(|v|v<=0.03)))} else {None}});
                    if let Some(preview) = forecast {
                        response["closure_preview"] = preview;
                    }
                    Ok(response)
                }
                Some("cancel") => {
                    execution.cancel();
                    Ok(json!({"status":execution.status()}))
                }
                _ => Err("Unknown interactive operation".into()),
            }
        })();
        if let Some(tools) = registry.as_mut().filter(|t| t.active()) {
            let mut sample = request.clone();
            let current = execution.runtime_revision().and_then(|revision| {
                sample.identity.runtime_revision = revision;
                sample.project_execution(&config, &execution).ok()
            });
            tools.inspect(current.as_ref());
        }
        let envelope = match response {
            Ok(result) => json!({"ok":true,"result":result}),
            Err(error) => {
                let mut result = json!({"ok":false,"error":error.to_string()});
                if let Some(diagnostic) = scoped_fault(&engine, &request, &execution) {
                    result["fault_diagnostic"] = diagnostic;
                }
                result
            }
        };
        writeln!(stdout, "{envelope}")?;
        stdout.flush()?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "grasp_state_tests.rs"]
mod grasp_state_tests;

#[cfg(test)]
mod truck_tests;
