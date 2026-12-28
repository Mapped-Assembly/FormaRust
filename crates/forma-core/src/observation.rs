//! Read-only, scope-filtered projection of canonical physics feedback for agents.
use crate::{execution::Feedback, Error, Scene};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn fail(message: &str) -> Error {
    Error::new("OBSERVATION", "embodied", message)
}

/// Explicit model-world to scene-world rigid transform. Both frames are right-handed.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameMapping {
    /// Host-assigned model-world frame identifier.
    pub model_frame: String,
    /// Scene-world frame identifier.
    pub scene_frame: String,
    /// Rotation matrix, row-major, mapping model vectors into scene vectors.
    pub rotation: [[f64; 3]; 3],
    /// Model origin in scene coordinates, meters.
    pub translation_m: [f64; 3],
}
impl FrameMapping {
    /// Reject nonfinite, nonorthogonal or reflected transforms.
    pub fn validate(&self) -> Result<(), Error> {
        if self.model_frame.trim().is_empty()
            || self.scene_frame.trim().is_empty()
            || self.model_frame == self.scene_frame
            || self
                .rotation
                .iter()
                .flatten()
                .chain(self.translation_m.iter())
                .any(|v| !v.is_finite())
        {
            return Err(fail("Invalid frame identity or components"));
        }
        let dot = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).map(|(x, y)| *x * y).sum::<f64>();
        for i in 0..3 {
            for j in 0..3 {
                let expected = if i == j { 1.0 } else { 0.0 };
                if (dot(self.rotation[i], self.rotation[j]) - expected).abs() > 1e-8 {
                    return Err(fail("Frame rotation must be orthonormal"));
                }
            }
        }
        let [a, b, c] = self.rotation;
        let cross = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        if (dot(cross, c) - 1.0).abs() > 1e-8 {
            return Err(fail("Frame rotation must preserve handedness"));
        }
        Ok(())
    }

    /// Convert a measured model-world position in millimeters into scene meters.
    pub fn point_mm(&self, point: [f64; 3]) -> Result<[f64; 3], Error> {
        self.validate()?;
        let result = std::array::from_fn(|i| {
            self.translation_m[i]
                + (0..3)
                    .map(|j| self.rotation[i][j] * point[j] / 1000.0)
                    .sum::<f64>()
        });
        if result.iter().any(|v| !v.is_finite()) {
            return Err(fail("Nonfinite transformed point"));
        }
        Ok(result)
    }
}

/// Trusted host scope. Never accept this from an agent request.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationScope {
    /// Optional immutable selection for a multi-instance control package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control: Option<crate::execution::instance::Selection>,
    /// Other controlled copies the host explicitly authorizes for Studio sessions.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub agent_instances: BTreeSet<String>,
    /// Explicit scene instance ID to native body name mapping, only observable instances.
    pub bodies: BTreeMap<String, String>,
    /// Observable robot axis IDs.
    pub axes: BTreeSet<String>,
    /// Observable contact geometry names.
    pub geoms: BTreeSet<String>,
    /// Explicit native TCP site name, if authorized.
    #[serde(default)]
    pub tcp_site: Option<String>,
    /// Scoped axis IDs representing the gripper.
    #[serde(default)]
    pub gripper_axes: BTreeSet<String>,
}

/// Host identity for a single observation; scene and runtime revisions are distinct.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationIdentity {
    /// Runtime session/epoch identifier assigned by host.
    pub epoch: String,
    /// Runtime observation revision assigned by host.
    pub runtime_revision: u64,
    /// Scene revision pinned by the runtime.
    pub scene_revision: u64,
    /// SHA256 of the verified configuration.
    pub configuration_sha256: String,
}

/// Observed axis state and declared servo constraints, in the same units.
#[derive(Clone, Debug, Serialize)]
pub struct AxisObservation {
    /// Actual measured position; absent evidence is null.
    pub position: Option<f64>,
    /// Declared unit: degree or mm.
    pub unit: String,
    /// Minimum allowed target.
    pub minimum: f64,
    /// Maximum allowed target.
    pub maximum: f64,
    /// Maximum target change per second.
    pub max_rate: f64,
}

/// Scoped object metadata and measured location, never an authored placement fallback.
#[derive(Clone, Debug, Serialize)]
pub struct ObjectObservation {
    /// Human-readable scene name.
    pub name: String,
    /// Pinned source asset identity.
    pub asset_id: String,
    /// Exact source digest.
    pub source_digest: String,
    /// Filesystem version if available.
    pub asset_version: Option<u64>,
    /// Cloud geometry version if available.
    pub cloud_version_id: Option<String>,
    /// Asset-local XYZ dimensions, meters, not a world-aligned bounding box.
    pub dimensions_xyz_m: [f64; 3],
    /// Actual model body origin mapped into scene world; null if missing.
    pub body_origin_scene_m: Option<[f64; 3]>,
    /// Measured body orientation in scene frame, XYZW quaternion.
    pub rotation_scene_xyzw: Option<[f64; 4]>,
    /// Measured world translational speed (frame-invariant magnitude).
    pub linear_speed_m_s: Option<f64>,
    /// Measured angular speed (frame-invariant magnitude).
    pub angular_speed_rad_s: Option<f64>,
}

/// Read-only capabilities; motion is deliberately not advertised by P2.
#[derive(Clone, Debug, Serialize)]
pub struct Capabilities {
    /// Available read operations.
    pub read_tools: Vec<&'static str>,
    /// Executable motion tools (empty until incremental execution is wired).
    pub motion_tools: Vec<&'static str>,
}

/// Scoped, immutable symbolic observation, derived from existing Feedback.
#[derive(Clone, Debug, Serialize)]
pub struct Observation {
    /// Contract version.
    pub version: u32,
    /// Host-assigned identity and pins.
    pub identity: ObservationIdentity,
    /// Scene identity.
    pub scene_id: String,
    /// Evidence source; never real hardware evidence.
    pub source: &'static str,
    /// Engine time, seconds.
    pub time_s: f64,
    /// Explicit spatial convention and mapping.
    pub frame: FrameMapping,
    /// Scoped measured axes.
    pub axes: BTreeMap<String, AxisObservation>,
    /// Scoped scene instances.
    pub objects: BTreeMap<String, ObjectObservation>,
    /// Per-geometry aggregate normal force, newtons; null if unavailable.
    pub normal_force_n: BTreeMap<String, Option<f64>>,
    /// Measured TCP site position in scene meters.
    pub tcp_scene_m: Option<[f64; 3]>,
    /// TCP orientation in scene frame, XYZW quaternion.
    pub tcp_rotation_scene_xyzw: Option<[f64; 4]>,
    /// Measured gripper axes, never commanded positions.
    pub gripper: BTreeMap<String, AxisObservation>,
    /// Stable grasp is not established by instantaneous contact alone.
    pub grasped_object: Option<String>,
    /// Persistent controller evidence; not a claim of successful lift or retention.
    pub grasp_hold: Option<Value>,
    /// Per authorized object, measured aggregate forces on the two jaw groups.
    /// This is contact evidence, not an assertion of stable grasp.
    pub gripper_contact_force_n: BTreeMap<String, Option<[f64; 2]>>,
    /// Scoped collision pairs; null differs from known empty.
    pub contact_pairs: Option<Vec<[String; 2]>>,
    /// Aggregate normal force for each observed pair, in the same order, N.
    pub contact_pair_force_n: Option<Vec<f64>>,
    /// Read interface availability.
    pub capabilities: Capabilities,
}

fn scalar(feedback: &Feedback, key: &str) -> Option<f64> {
    feedback
        .observations
        .get(key)
        .copied()
        .filter(|v| v.is_finite())
}

/// Encode a pair of native geometry names without delimiter ambiguity.
pub fn contact_key(a: &str, b: &str) -> String {
    let pair = if a <= b { [a, b] } else { [b, a] };
    format!(
        "contact:{}",
        serde_json::to_string(&pair).expect("string pair")
    )
}

fn position(
    feedback: &Feedback,
    frame: &FrameMapping,
    prefix: &str,
) -> Result<Option<[f64; 3]>, Error> {
    let values = ["x", "y", "z"].map(|axis| scalar(feedback, &format!("{prefix}:{axis}_mm")));
    match values {
        [Some(x), Some(y), Some(z)] => Ok(Some(frame.point_mm([x, y, z])?)),
        _ => Ok(None),
    }
}

fn orientation(feedback: &Feedback, frame: &FrameMapping, prefix: &str) -> Option<[f64; 4]> {
    let mut local = [[0.0; 3]; 3];
    for (i, row) in local.iter_mut().enumerate() {
        for (j, entry) in row.iter_mut().enumerate() {
            *entry = scalar(feedback, &format!("{prefix}:rotation_{}", i * 3 + j))?;
        }
    }
    let measured = FrameMapping {
        model_frame: "local".into(),
        scene_frame: "model".into(),
        rotation: local,
        translation_m: [0.0; 3],
    };
    measured.validate().ok()?;
    let m: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| (0..3).map(|k| frame.rotation[i][k] * local[k][j]).sum())
    });
    // Stable matrix-to-quaternion conversion, including 180-degree rotations.
    let trace = m[0][0] + m[1][1] + m[2][2];
    let (x, y, z, w) = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        (
            (m[2][1] - m[1][2]) / s,
            (m[0][2] - m[2][0]) / s,
            (m[1][0] - m[0][1]) / s,
            s / 4.0,
        )
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        (
            s / 4.0,
            (m[0][1] + m[1][0]) / s,
            (m[0][2] + m[2][0]) / s,
            (m[2][1] - m[1][2]) / s,
        )
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        (
            (m[0][1] + m[1][0]) / s,
            s / 4.0,
            (m[1][2] + m[2][1]) / s,
            (m[0][2] - m[2][0]) / s,
        )
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        (
            (m[0][2] + m[2][0]) / s,
            (m[1][2] + m[2][1]) / s,
            s / 4.0,
            (m[1][0] - m[0][1]) / s,
        )
    };
    let q = [x, y, z, w];
    let norm = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    (norm.is_finite() && norm > 0.0).then(|| q.map(|v| v / norm))
}

/// Trusted host-supplied projection inputs, never agent arguments.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationRequest {
    /// Pinned scene snapshot.
    pub scene: Scene,
    /// Host identity and configuration pin.
    pub identity: ObservationIdentity,
    /// Explicit frame conversion.
    pub frame: FrameMapping,
    /// Authorized observation scope.
    pub scope: ObservationScope,
}

impl ObservationRequest {
    /// Apply identical native/WASM authorization to declared contact-gripper actions.
    pub fn validate_manipulation_capabilities(&self, capabilities: &Value) -> Result<(), Error> {
        for action in capabilities["actions"]
            .as_array()
            .ok_or_else(|| fail("Missing actions"))?
        {
            if action["handler"] != "grip" {
                continue;
            }
            let fixed = action["fixed_targets"]
                .as_object()
                .ok_or_else(|| fail("Missing grip targets"))?;
            let parameters = action["parameters"]
                .as_object()
                .ok_or_else(|| fail("Missing grip parameters"))?;
            if fixed.keys().any(|id| !self.scope.gripper_axes.contains(id))
                || parameters.values().any(|v| {
                    v["axis_id"]
                        .as_str()
                        .is_none_or(|id| !self.scope.gripper_axes.contains(id))
                })
            {
                return Err(fail("Grip action targets non-gripper axis"));
            }
            if !action["completion"]["bilateral"].is_null() {
                let contact: crate::execution::BilateralContact =
                    serde_json::from_value(action["completion"]["bilateral"].clone())
                        .map_err(|e| fail(&e.to_string()))?;
                if contact
                    .jaw_groups
                    .iter()
                    .flatten()
                    .chain(contact.objects.iter())
                    .any(|body| !self.scope.bodies.values().any(|allowed| allowed == body))
                {
                    return Err(fail(
                        "Bilateral contact participants outside observation scope",
                    ));
                }
            }
            for condition in action["completion"]["conditions"]
                .as_array()
                .ok_or_else(|| fail("Missing contact conditions"))?
            {
                let key = condition["observation"]
                    .as_str()
                    .ok_or_else(|| fail("Missing contact key"))?;
                let (body, encoded) = if let Some(v) = key.strip_prefix("body_contact:") {
                    (true, v)
                } else {
                    (
                        false,
                        key.strip_prefix("contact:")
                            .ok_or_else(|| fail("Invalid contact key"))?,
                    )
                };
                let pair: [String; 2] =
                    serde_json::from_str(encoded).map_err(|e| fail(&e.to_string()))?;
                if !pair.iter().all(|g| {
                    if body {
                        self.scope.bodies.values().any(|b| b == g)
                    } else {
                        self.scope.geoms.contains(g)
                    }
                }) {
                    return Err(fail("Grip condition is outside observation scope"));
                }
            }
        }
        Ok(())
    }
    /// Project current validated feedback using the supplied configuration.
    pub fn project(&self, config: &Value, feedback: &Feedback) -> Result<Observation, Error> {
        project(
            &self.scene,
            config,
            feedback,
            self.identity.clone(),
            self.frame.clone(),
            &self.scope,
        )
    }
    /// Project accepted live state and persistent hold evidence from the same scheduler.
    pub fn project_execution(
        &self,
        config: &Value,
        execution: &crate::execution::Execution,
    ) -> Result<Observation, Error> {
        let mut result = self.project(config, execution.observation_feedback()?)?;
        result.grasp_hold = execution.grasp_hold_report().cloned();
        Ok(result)
    }
}

/// Project trusted, current feedback. A faulted or stale snapshot must not be
/// supplied as current by the host. This function does not step physics or mutate scene state.
pub fn project(
    scene: &Scene,
    config: &Value,
    feedback: &Feedback,
    identity: ObservationIdentity,
    frame: FrameMapping,
    scope: &ObservationScope,
) -> Result<Observation, Error> {
    use sha2::{Digest, Sha256};
    scene.validate()?;
    frame.validate()?;
    let digest = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(config).map_err(|e| fail(&e.to_string()))?)
    );
    if identity.epoch.trim().is_empty()
        || identity.scene_revision != scene.revision
        || identity.configuration_sha256 != digest
        || config["format"] != "forma.mujoco-joints"
        || config["version"] != 1
        || feedback.fault.is_some()
        || !feedback.time_s.is_finite()
        || feedback.time_s < 0.0
    {
        return Err(fail("Invalid identity, configuration pin or feedback"));
    }
    let definitions = config["definition"]["axes"]
        .as_array()
        .ok_or_else(|| fail("Missing axis definitions"))?;
    let mut axes = BTreeMap::new();
    for id in &scope.axes {
        let mut matches = definitions
            .iter()
            .filter(|a| a["axis_id"].as_str() == Some(id.as_str()));
        let a = matches.next().ok_or_else(|| fail("Unknown scoped axis"))?;
        if matches.next().is_some() {
            return Err(fail("Ambiguous scoped axis"));
        }
        let number = |key: &str| {
            a[key]
                .as_f64()
                .filter(|v| v.is_finite())
                .ok_or_else(|| fail("Invalid axis constraint"))
        };
        let (minimum, maximum, max_rate) =
            (number("minimum")?, number("maximum")?, number("max_rate")?);
        let unit = a["unit"]
            .as_str()
            .filter(|u| ["degree", "mm"].contains(u))
            .ok_or_else(|| fail("Invalid axis unit"))?;
        if minimum > maximum || max_rate <= 0.0 {
            return Err(fail("Invalid axis limits"));
        }
        axes.insert(
            id.clone(),
            AxisObservation {
                position: feedback
                    .positions
                    .get(id)
                    .copied()
                    .filter(|v| v.is_finite()),
                unit: unit.into(),
                minimum,
                maximum,
                max_rate,
            },
        );
    }
    let mut objects = BTreeMap::new();
    let mut seen_bodies = BTreeSet::new();
    for (id, body) in &scope.bodies {
        if body.trim().is_empty() || !seen_bodies.insert(body) {
            return Err(fail("Empty or ambiguous body mapping"));
        }
        let instance = scene
            .instances
            .iter()
            .find(|i| &i.id == id)
            .ok_or_else(|| fail("Unknown scoped instance"))?;
        let asset = scene
            .assets
            .iter()
            .find(|a| a.id == instance.asset_id && a.filesystem_version == instance.asset_version)
            .ok_or_else(|| fail("Unknown scoped asset"))?;
        let prefix = format!("body:{body}");
        let position = position(feedback, &frame, &prefix)?;
        let rotation = orientation(feedback, &frame, &prefix);
        objects.insert(
            id.clone(),
            ObjectObservation {
                name: instance.name.clone(),
                asset_id: asset.id.clone(),
                source_digest: asset.source_digest.clone(),
                asset_version: instance.asset_version,
                cloud_version_id: instance.cloud_version_id.clone(),
                dimensions_xyz_m: asset.dimensions_xyz_m,
                body_origin_scene_m: position,
                linear_speed_m_s: scalar(feedback, &format!("body:{body}:linear_speed_m_s")),
                angular_speed_rad_s: scalar(feedback, &format!("body:{body}:angular_speed_rad_s")),
                rotation_scene_xyzw: rotation,
            },
        );
    }
    let normal_force_n = scope
        .geoms
        .iter()
        .map(|g| {
            (
                g.clone(),
                scalar(feedback, &format!("geom:{g}:normal_force_n")).filter(|v| *v >= 0.0),
            )
        })
        .collect();
    if !scope.gripper_axes.is_subset(&scope.axes) {
        return Err(fail("Gripper axes must be scoped robot axes"));
    }
    let gripper = scope
        .gripper_axes
        .iter()
        .map(|id| (id.clone(), axes[id].clone()))
        .collect();
    let (tcp_scene_m, tcp_rotation_scene_xyzw) = match &scope.tcp_site {
        Some(site) if !site.trim().is_empty() => {
            let prefix = format!("site:{site}");
            (
                position(feedback, &frame, &prefix)?,
                orientation(feedback, &frame, &prefix),
            )
        }
        Some(_) => return Err(fail("Empty TCP site")),
        None => (None, None),
    };
    let (contact_pairs, contact_pair_force_n) = if scalar(feedback, "contact_pairs_complete")
        == Some(1.0)
    {
        let mut pairs = Vec::new();
        let mut forces = Vec::new();
        for (key, force) in &feedback.observations {
            if let Some(encoded) = key.strip_prefix("contact:") {
                let pair: [String; 2] =
                    serde_json::from_str(encoded).map_err(|_| fail("Invalid contact pair"))?;
                if !force.is_finite() || *force < 0.0 || key != &contact_key(&pair[0], &pair[1]) {
                    return Err(fail("Invalid contact evidence"));
                }
                if pair.iter().all(|g| scope.geoms.contains(g)) {
                    pairs.push(pair);
                    forces.push(*force);
                }
            }
        }
        (Some(pairs), Some(forces))
    } else {
        (None, None)
    };
    let mut gripper_contact_force_n = BTreeMap::new();
    if let Some(contract) = config.get("gripper_contact") {
        let contract: crate::execution::BilateralContact =
            serde_json::from_value(contract.clone()).map_err(|e| fail(&e.to_string()))?;
        contract.validate(feedback)?;
        if contract
            .jaw_groups
            .iter()
            .flatten()
            .any(|b| !scope.bodies.values().any(|v| v == b))
        {
            return Err(fail("Gripper jaw is outside observation scope"));
        }
        for (body, forces) in contract.forces(feedback) {
            for (id, scoped) in &scope.bodies {
                if scoped == &body {
                    gripper_contact_force_n.insert(id.clone(), forces);
                }
            }
        }
    }
    Ok(Observation {
        version: 1,
        identity,
        scene_id: scene.id.clone(),
        source: "simulated_feedback",
        time_s: feedback.time_s,
        frame,
        axes,
        objects,
        normal_force_n,
        tcp_scene_m,
        tcp_rotation_scene_xyzw,
        gripper,
        grasped_object: None,
        grasp_hold: None,
        gripper_contact_force_n,
        contact_pairs,
        contact_pair_force_n,
        capabilities: Capabilities {
            read_tools: vec![
                "observe",
                "inspect_object",
                "get_capabilities",
                "get_contacts",
            ],
            motion_tools: vec![],
        },
    })
}
