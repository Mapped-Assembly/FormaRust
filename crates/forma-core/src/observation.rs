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
#[derive(Clone, Debug, Default)]
pub struct ObservationScope {
    /// Explicit scene instance ID to native body name mapping, only observable instances.
    pub bodies: BTreeMap<String, String>,
    /// Observable robot axis IDs.
    pub axes: BTreeSet<String>,
    /// Observable contact geometry names.
    pub geoms: BTreeSet<String>,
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
    /// Orientation unavailable from current scalar feedback.
    pub rotation_scene_xyzw: Option<[f64; 4]>,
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
    /// TCP position unavailable in the current Feedback contract.
    pub tcp_scene_m: Option<[f64; 3]>,
    /// Grasp evidence unavailable; never inferred from gripper command.
    pub grasped_object: Option<String>,
    /// Collision pairs unavailable; null differs from known empty.
    pub contact_pairs: Option<Vec<[String; 2]>>,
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
        let coordinates =
            ["x", "y", "z"].map(|axis| scalar(feedback, &format!("body:{body}:{axis}_mm")));
        let position = match coordinates {
            [Some(x), Some(y), Some(z)] => Some(frame.point_mm([x, y, z])?),
            _ => None,
        };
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
                rotation_scene_xyzw: None,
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
        tcp_scene_m: None,
        grasped_object: None,
        contact_pairs: None,
        capabilities: Capabilities {
            read_tools: vec!["observe", "inspect_object", "get_capabilities"],
            motion_tools: vec![],
        },
    })
}
