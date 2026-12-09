//! Native MuJoCo ABI binding. All task decisions use forma-core::execution.
use forma_core::{
    execution::{Execution, Feedback, Physics},
    physics::{self, Binding},
    Error,
};
use mujoco_rs::mujoco_c::*;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    ffi::{CStr, CString},
    path::Path,
    ptr, slice,
};

fn err(message: impl ToString) -> Error {
    Error::new("MUJOCO", "native", &message.to_string())
}
/// Only this object owns the mutable MuJoCo model/data pair.
struct Engine {
    model: *mut mjModel,
    data: *mut mjData,
    bindings: Vec<Binding>,
    initial: Vec<f64>,
}
impl Drop for Engine {
    fn drop(&mut self) {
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
    /// Load only hash-pinned input through the core's shared MJCF resolver.
    fn new(root: &Path, config: &Value) -> Result<Self, Error> {
        if unsafe { mj_version() } != 337 {
            return Err(err("Native binding requires MuJoCo 3.3.7 ABI"));
        }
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
        };
        engine.data = unsafe { mj_makeData(model) };
        if engine.data.is_null() {
            return Err(err("Could not allocate simulation data"));
        }
        let metadata = engine.metadata();
        engine.bindings = physics::bind(config, &metadata)?;
        unsafe {
            let d = &mut *engine.data;
            for b in &engine.bindings {
                *d.qpos.add(b.q) = b.neutral * b.factor;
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
    /// Copy immutable model descriptors across the common validation boundary.
    fn metadata(&self) -> Value {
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
            field!(jnt_type, nj);
            field!(jnt_qposadr, nj);
            field!(jnt_dofadr, nj);
            field!(jnt_limited, nj);
            field!(jnt_range, nj * 2);
            field!(actuator_trntype, nu);
            field!(actuator_trnid, nu * 2);
            field!(actuator_dyntype, nu);
            field!(actuator_gaintype, nu);
            field!(actuator_biastype, nu);
            field!(actuator_gainprm, nu * 10);
            field!(actuator_biasprm, nu * 10);
            field!(actuator_gear, nu * 6);
            field!(actuator_ctrllimited, nu);
            field!(actuator_ctrlrange, nu * 2);
            field!(actuator_forcelimited, nu);
            field!(actuator_forcerange, nu * 2);
            value
        }
    }
    /// Read actual joint positions, contact forces and body poses from MuJoCo.
    fn feedback(&self) -> Feedback {
        unsafe {
            let m = &*self.model;
            let d = &*self.data;
            let mut observations = BTreeMap::new();
            observations.insert("max_penetration_mm".into(), 0.0);
            observations.insert("contact_pairs_complete".into(), 1.0);
            for g in 0..m.ngeom as usize {
                observations.insert(format!("geom:{}:normal_force_n", self.name(5, g)), 0.0);
            }
            for i in 0..d.ncon as usize {
                let c = &*d.contact.add(i);
                let mut force = [0.0; 6];
                mj_contactForce(self.model, self.data, i as i32, force.as_mut_ptr());
                let max = observations.get_mut("max_penetration_mm").unwrap();
                *max = f64::max(*max, -c.dist * 1000.0);
                if c.geom.iter().all(|g| *g >= 0) {
                    let a = self.name(5, c.geom[0] as usize);
                    let b = self.name(5, c.geom[1] as usize);
                    *observations
                        .entry(forma_core::observation::contact_key(&a, &b))
                        .or_insert(0.0) += force[0].max(0.0);
                } else {
                    observations.insert("contact_pairs_complete".into(), 0.0);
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
                if *m.jnt_limited.add(j) != 0 && [2, 3].contains(&kind) {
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
                    .map(|b| (b.id.clone(), *d.qpos.add(b.q) / b.factor))
                    .collect(),
                observations,
                fault,
                joints,
            }
        }
    }
}
impl Physics for Engine {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        unsafe {
            for b in &self.bindings {
                *(*self.data).ctrl.add(b.a) = controls[&b.id] * b.factor;
            }
            mj_step(self.model, self.data);
            mj_forward(self.model, self.data);
        }
        Ok(self.feedback())
    }
}
/// Execute a saved package with the exact task engine exported through WASM.
pub fn execute(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    if !(2..=3).contains(&args.len()) {
        return Err(
            "Usage: forma-service execute PACKAGE.json TASK.json [OBSERVATION_REQUEST.json]".into(),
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
    execution.start()?;
    let start = std::time::Instant::now();
    let mut failure = None;
    while execution.snapshot()["status"] == "running" {
        if let Err(error) = execution.advance(0.02, &mut engine) {
            failure = Some(error);
            break;
        }
    }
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
    report["engine_version"] = json!("3.3.7");
    report["host"] = json!("native-rust");
    report["wall_seconds"] = json!(start.elapsed().as_secs_f64());
    println!("{}", serde_json::to_string_pretty(&report)?);
    if let Some(error) = failure {
        return Err(error.into());
    }
    Ok(())
}
