//! Shared MuJoCo readiness and asset contracts, used by native and WASM bindings.
use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

mod assembly;
mod gantry;
mod guided;
mod metering;
mod process;
mod production;
mod routing;
mod truck;

fn error(message: &str) -> Error {
    Error::new("PHYSICS_CONTRACT", "model", message)
}
/// Scalar mapping returned only after native model semantics have been validated.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Binding {
    /// Declared axis identity.
    pub id: String,
    /// Native joint index.
    pub j: usize,
    /// Native actuator index.
    pub a: usize,
    /// Position address.
    pub q: usize,
    /// Velocity address.
    pub d: usize,
    /// Declared-unit to engine-unit conversion.
    pub factor: f64,
    /// Initial command in declared units.
    pub neutral: f64,
    /// Wheel drives read angular velocity instead of the absolute hinge angle.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub velocity: bool,
}
fn number(v: &Value, key: &str, index: usize) -> Result<f64, Error> {
    v[key][index]
        .as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| error(&format!("Missing native {key}[{index}]")))
}
fn owned_joints(model: &Value, body: usize) -> impl Iterator<Item = usize> + '_ {
    model["jnt_bodyid"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(move |(j, owner)| (owner == body).then_some(j))
}

fn axis_aligned(model: &Value, key: &str, index: usize) -> Result<bool, Error> {
    Ok((number(model, key, 4 * index)?.abs() - 1.).abs() < 1e-10)
}

/// Validate exact engine joint/transmission/servo semantics once, on either platform.
pub fn bind(config: &Value, model: &Value) -> Result<Vec<Binding>, Error> {
    let axes = config["definition"]["axes"]
        .as_array()
        .ok_or_else(|| error("Missing axes"))?;
    let names = |key: &str, name: &str| {
        model[key]
            .as_array()
            .and_then(|a| a.iter().position(|n| n == name))
            .ok_or_else(|| error("Missing native joint or actuator"))
    };
    let mut result = vec![];
    let mut joints = BTreeSet::new();
    let mut actuators = BTreeSet::new();
    for (index, axis) in axes.iter().enumerate() {
        let id = axis["axis_id"]
            .as_str()
            .ok_or_else(|| error("Missing axis identity"))?;
        let b = &config["bindings"][id];
        let velocity = config["truck_dispatch"]["wheels"]
            .as_array()
            .is_some_and(|wheels| wheels.iter().any(|wheel| wheel == id));
        // Report the declared axis index without echoing untrusted names.
        let invalid = |field: &str, message: &str| {
            Error::new(
                "PHYSICS_CONTRACT",
                &format!("configuration.bindings[axis {index}].{field}"),
                message,
            )
        };
        let mode = if velocity { "velocity" } else { "position" };
        if b["control"] != mode {
            return Err(invalid(
                "control",
                &format!("Control mode does not match the declared axis. Use {mode} control."),
            ));
        }
        let j = names(
            "joint_names",
            b["joint"].as_str().ok_or_else(|| {
                invalid(
                    "joint",
                    "Missing joint binding. Name the corresponding model joint.",
                )
            })?,
        )?;
        let a = names(
            "actuator_names",
            b["actuator"].as_str().ok_or_else(|| {
                invalid(
                    "actuator",
                    "Missing actuator binding. Name the corresponding model actuator.",
                )
            })?,
        )?;
        let kind = number(model, "jnt_type", j)?;
        let (unit, factor) = match (kind, velocity) {
            (3.0, true) => ("rad/s", 1.0),
            (3.0, false) => ("degree", std::f64::consts::PI / 180.0),
            (2.0, false) => ("mm", 0.001),
            _ => return Err(error("Only scalar native joints are supported")),
        };
        if axis["unit"] != unit {
            return Err(error("Axis/native unit mismatch"));
        }
        let lo = axis["minimum"]
            .as_f64()
            .ok_or_else(|| error("Missing axis minimum"))?
            * factor;
        let hi = axis["maximum"]
            .as_f64()
            .ok_or_else(|| error("Missing axis maximum"))?
            * factor;
        if velocity
            && (number(model, "jnt_limited", j)? != 0.0
                || axis["neutral"].as_f64() != Some(0.0)
                || lo >= 0.0
                || hi <= 0.0
                || number(model, "actuator_ctrllimited", a)? != 1.0
                || number(model, "actuator_forcelimited", a)? != 1.0
                || number(model, "actuator_forcerange", 2 * a)? >= 0.0
                || number(model, "actuator_forcerange", 2 * a + 1)? <= 0.0)
        {
            return Err(error(
                "Wheel requires a free hinge, speed and torque limits",
            ));
        }
        if !velocity
            && number(model, "jnt_limited", j)? != 0.0
            && (lo < number(model, "jnt_range", 2 * j)? - 1e-8
                || hi > number(model, "jnt_range", 2 * j + 1)? + 1e-8)
        {
            return Err(error("Axis exceeds native joint range"));
        }
        if number(model, "actuator_ctrllimited", a)? != 0.0
            && (lo < number(model, "actuator_ctrlrange", 2 * a)? - 1e-8
                || hi > number(model, "actuator_ctrlrange", 2 * a + 1)? + 1e-8)
        {
            return Err(error("Axis exceeds native control range"));
        }
        let gain = number(model, "actuator_gainprm", 10 * a)?;
        let stiffness = number(model, "actuator_biasprm", 10 * a + 1)?;
        let damping = number(model, "actuator_biasprm", 10 * a + 2)?;
        // MuJoCo's velocity shortcut is torque = gain * (control - qvel).
        let valid_servo = if velocity {
            stiffness == 0.0 && damping == -gain
        } else {
            (stiffness + gain).abs() <= 1e-8 && damping <= 0.0
        };
        if number(model, "actuator_trntype", a)? != 0.0
            || number(model, "actuator_trnid", 2 * a)? != j as f64
            || number(model, "actuator_dyntype", a)? != 0.0
            || number(model, "actuator_gaintype", a)? != 0.0
            || number(model, "actuator_biastype", a)? != 1.0
            || gain <= 0.0
            || number(model, "actuator_biasprm", 10 * a)? != 0.0
            || !valid_servo
        {
            return Err(error("Unsupported native servo semantics"));
        }
        for k in 0..6 {
            if number(model, "actuator_gear", 6 * a + k)? != if k == 0 { 1.0 } else { 0.0 } {
                return Err(error("Requires native unit-gear actuation"));
            }
        }
        if !joints.insert(j) || !actuators.insert(a) {
            return Err(error("Duplicate native binding"));
        }
        result.push(Binding {
            id: id.into(),
            j,
            a,
            q: number(model, "jnt_qposadr", j)? as usize,
            d: number(model, "jnt_dofadr", j)? as usize,
            velocity,
            factor,
            neutral: axis["neutral"]
                .as_f64()
                .ok_or_else(|| error("Missing neutral"))?,
        });
    }
    if actuators.len() != model["actuator_names"].as_array().map_or(0, Vec::len) {
        return Err(error("Every native actuator requires a binding"));
    }
    if let Some(plan) = config.get("live_routing") {
        routing::validate(plan, model, &result)?;
    }
    if let Some(plan) = config.get("live_assay") {
        metering::validate(plan, model, &result)?;
    }
    if let Some(plan) = config.get("live_assembly") {
        assembly::validate(plan, model, &result)?;
    }
    if let Some(plan) = config.get("live_production") {
        production::validate(plan, model, &result)?;
    }
    if let Some(plan) = config.get("live_process") {
        process::validate(plan, model, &result)?;
    }
    if config.get("live_program").is_some() {
        gantry::validate(config, model, &result)?;
    }
    // A chassis-only model still needs wheel validation, but has no dock jobs.
    if config.get("transfer_contacts").is_some()
        || config["truck_dispatch"]["lanes"]
            .as_object()
            .is_some_and(|lanes| !lanes.is_empty())
    {
        truck::validate_docks(config, model, &result)?;
    }
    if config.get("truck_dispatch").is_some() {
        truck::validate(config, model, &result)?;
    }
    if let Some(raw) = config.get("instance_controls") {
        let controls = crate::execution::instance::Controls::read(raw)?;
        let roots: std::collections::BTreeSet<_> = controls
            .instances
            .values()
            .map(|t| t.body.as_str())
            .collect();
        let mut claimed = std::collections::BTreeSet::new();
        for target in controls.instances.values() {
            for (axis, body) in target.drives() {
                let binding = result
                    .iter()
                    .find(|b| &b.id == axis)
                    .ok_or_else(|| error("Missing instance axis"))?;
                if !claimed.insert(axis)
                    || body.trim().is_empty()
                    || model["joint_bodies"][binding.j] != *body
                {
                    return Err(error("Instance axis belongs to another MuJoCo body"));
                }
                // Additional joints must reach this root without crossing a peer.
                let mut current = body.as_str();
                let mut remaining = model["body_parents"].as_object().map_or(0, |m| m.len());
                while current != target.body {
                    if remaining == 0 || roots.contains(current) {
                        return Err(error("Axis outside instance subtree"));
                    }
                    remaining -= 1;
                    current = model["body_parents"][current]
                        .as_str()
                        .ok_or_else(|| error("Missing instance ancestor"))?;
                }
            }
        }
        if claimed.len() != result.len() {
            return Err(error("Unclaimed instance axis"));
        }
    }
    Ok(result)
}
/// Reject an unsupported gravity load using the engine's bias-force calculation.
pub fn neutral(
    config: &Value,
    model: &Value,
    bindings: &[Binding],
    bias: &[f64],
) -> Result<(), Error> {
    if config["physical_limits"]["check_gravity_at_neutral"] == true {
        for b in bindings {
            let value = *bias
                .get(b.d)
                .ok_or_else(|| error("Missing neutral bias force"))?;
            if !value.is_finite()
                || number(model, "actuator_forcelimited", b.a)? != 0.0
                    && (value < number(model, "actuator_forcerange", 2 * b.a)?
                        || value > number(model, "actuator_forcerange", 2 * b.a + 1)?)
            {
                return Err(error("Neutral gravity load exceeds actuator effort"));
            }
        }
    }
    Ok(())
}
/// Check immutable input bytes without platform-specific validation copies.
pub fn verify_asset(path: &str, bytes: &[u8], sha256: &str) -> Result<(), Error> {
    if path.starts_with('/')
        || path.contains('\\')
        || path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
        || format!("{:x}", Sha256::digest(bytes)) != sha256
    {
        return Err(error("Invalid artifact path or content hash"));
    }
    Ok(())
}

/// XML plus explicit VFS aliases. Geometry and physics parameters are unchanged.
#[derive(Serialize)]
pub struct PreparedModel {
    /// MJCF with only file references rewritten to verified VFS names.
    pub xml: String,
    /// Virtual filename to declared artifact filename.
    pub assets: std::collections::BTreeMap<String, String>,
}
/// Resolve the same pinned, single-MJCF input contract on native and WASM hosts.
pub fn prepare(config: &Value, xml: &str) -> Result<PreparedModel, Error> {
    let mut root = xmltree::Element::parse(xml.as_bytes()).map_err(|e| error(&e.to_string()))?;
    if root.name != "mujoco" {
        return Err(error("Expected MJCF root"));
    }
    let compiler = root
        .get_child("compiler")
        .map(|e| e.attributes.clone())
        .unwrap_or_default();
    let declared: BTreeSet<_> = config["artifacts"]
        .as_array()
        .ok_or_else(|| error("Missing artifacts"))?
        .iter()
        .filter_map(|a| a["path"].as_str())
        .collect();
    let model = config["model"]
        .as_str()
        .ok_or_else(|| error("Missing model path"))?;
    let parent = model.rsplit_once('/').map_or("", |p| p.0);
    let mut assets = std::collections::BTreeMap::new();
    fn walk(
        e: &mut xmltree::Element,
        parent: &str,
        compiler: &std::collections::HashMap<String, String>,
        declared: &BTreeSet<&str>,
        assets: &mut std::collections::BTreeMap<String, String>,
    ) -> Result<(), Error> {
        if ["include", "plugin", "extension", "attach", "model"].contains(&e.name.as_str())
            || e.attributes
                .keys()
                .any(|k| k.starts_with("file") && k != "file")
        {
            return Err(error("Unsupported external MJCF mechanism"));
        }
        if let Some(file) = e.attributes.get("file") {
            if !["mesh", "texture", "hfield"].contains(&e.name.as_str())
                || file.starts_with('/')
                || file.contains('\\')
            {
                return Err(error("Unsupported MJCF file reference"));
            }
            let folder = if e.name == "hfield" {
                ""
            } else {
                compiler
                    .get(if e.name == "mesh" {
                        "meshdir"
                    } else {
                        "texturedir"
                    })
                    .or_else(|| compiler.get("assetdir"))
                    .map_or("", String::as_str)
            };
            let combined = format!("{parent}/{folder}/{file}");
            let mut parts = Vec::new();
            for part in combined.split('/') {
                match part {
                    "" | "." => {}
                    ".." => {
                        if parts.pop().is_none() {
                            return Err(error("MJCF dependency escapes package"));
                        }
                    }
                    _ => parts.push(part),
                }
            }
            let key = parts.join("/");
            if !declared.contains(key.as_str()) {
                return Err(error("Unpinned MJCF dependency"));
            }
            let extension = key.rsplit_once('.').map_or("", |(_, e)| e);
            // MuJoCo infers an unnamed asset's name from its original filename.
            // Preserve that identity when rewriting the file to a verified VFS key.
            let stem = file.rsplit('/').next().unwrap_or(file);
            let stem = stem
                .rsplit_once('.')
                .map_or(stem, |(name, _)| name)
                .to_string();
            e.attributes.entry("name".into()).or_insert(stem);
            let name = format!("asset_{}.{}", assets.len(), extension);
            assets.insert(name.clone(), key);
            e.attributes.insert("file".into(), name);
        }
        for node in &mut e.children {
            if let xmltree::XMLNode::Element(child) = node {
                walk(child, parent, compiler, declared, assets)?;
            }
        }
        Ok(())
    }
    walk(&mut root, parent, &compiler, &declared, &mut assets)?;
    if let Some(c) = root.get_mut_child("compiler") {
        for key in ["assetdir", "meshdir", "texturedir"] {
            c.attributes.remove(key);
        }
    }
    let mut bytes = Vec::new();
    root.write(&mut bytes).map_err(|e| error(&e.to_string()))?;
    Ok(PreparedModel {
        xml: String::from_utf8(bytes).map_err(|e| error(&e.to_string()))?,
        assets,
    })
}
