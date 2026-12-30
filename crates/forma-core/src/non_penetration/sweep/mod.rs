//! Continuous clearance for a single, explicitly interpolated scene segment.
//! Verification and preview are read-only. Execution publishes only proven motion.

mod bvh;
mod ccd;
mod commit;
mod motion;
mod shell;

use super::{
    binding, ordered, stale, unresolved, Feature, Geometry, MotionModel, PairOrder, Policy, Rule,
    Witness,
};
use crate::{Error, Scene, Transform};
pub use commit::MotionReport;
use serde::{Deserialize, Serialize};
pub use shell::{verify_complete_shell_sweep, verify_shell_sweep, ShellRule, ShellSegment};
use std::collections::BTreeMap;

/// Supported physical interpolation contracts.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation {
    /// Linear translation, unwrapped intrinsic XYZ degree channels and
    /// corresponding local skin vertices. Resolve the parent graph last.
    LinearXyz,
}

/// One parent-relative pose target. Unmentioned frames are fixed locally.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameTarget {
    /// Existing instance or region ID.
    pub id: String,
    /// Pose at normalized time one.
    pub end: Transform,
}

/// Local-space linear morph of a pinned shell, preserving feature and vertex order.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deformation {
    /// Protected shell ID.
    pub surface_id: String,
    /// Pin of the complete initial surface.
    pub start_revision: String,
    /// Pin after substituting the supplied features.
    pub end_revision: String,
    /// End triangles in the original surface units and basis.
    pub features: Vec<Feature>,
}

/// Source-supplied worst-case bounds valid for the whole segment. Omit
/// for exact authored triangles. These can only reduce certified clearance.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeometryError {
    /// Protected geometry affected by approximation.
    pub surface_id: String,
    /// Initial content pin.
    pub revision: String,
    /// Maximum tessellation deviation in millimetres.
    pub tessellation_mm: f64,
    /// Maximum distance-field error in millimetres.
    pub distance_field_mm: f64,
}

pub(crate) const MAX_QUERIES: usize = 250_000;
pub(crate) fn default_queries() -> usize {
    MAX_QUERIES
}

// Cap on the wire before narrowing to the host's pointer width (32 bits on WASM).
pub(crate) fn deserialize_queries<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<usize, D::Error> {
    Ok(u64::deserialize(d)?.min(MAX_QUERIES as u64) as usize)
}

/// Immutable motion request against the scene's active phase.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SweepRequest {
    /// Revision of the starting scene.
    pub scene_revision: u64,
    /// Applies to every moving participant, including parents.
    pub interpolation: Interpolation,
    /// Explicit frame endpoints, with origins supplied by the scene.
    pub frames: Vec<FrameTarget>,
    /// Morph targets for declared deforming pairs.
    #[serde(default)]
    pub deformations: Vec<Deformation>,
    /// Optional approximation bounds pinned to source surfaces.
    #[serde(default)]
    pub errors: Vec<GeometryError>,
    /// May lower the deterministic narrow-phase budget.
    #[serde(default = "default_queries", deserialize_with = "deserialize_queries")]
    pub max_queries: usize,
}

/// Diagnostic geometry at one fraction of a requested sweep. Includes
/// protected surfaces even when their instances are hidden in the scene.
#[derive(Debug, Clone, Serialize)]
pub struct InspectionMesh {
    /// Stable surface ID used by the rule's A/B selectors.
    pub id: String,
    /// Instance carrying the surface.
    pub instance_id: String,
    /// Source feature and triangle order, in world Y-up millimetres.
    /// Like witness points, these precede any shell thickness offset.
    pub features: Vec<Feature>,
}

/// Result for the entire requested interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// Every active pair was proven clear.
    Verified,
    /// An obstructed sample bounds the first limit from above.
    Blocked,
    /// Evidence or work was insufficient. Keep the starting state.
    Unresolved,
}

/// Deterministic work counters across the active rules.
#[derive(Debug, Default, Clone, Serialize)]
pub struct Stats {
    /// Upper bound on any protected vertex's travel over the whole segment.
    pub max_vertex_travel_mm: f64,
    /// Number of protected pairs evaluated.
    pub rules: usize,
    /// Triangle pairs before pruning.
    pub possible_pairs: u64,
    /// Node pairs visited by the swept BVHs.
    pub node_visits: usize,
    /// Face pairs surviving the broad phase.
    pub candidates: usize,
    /// Time-local triangle queries.
    pub queries: usize,
    /// Number of accepted-prefix samples independently replayed through M1.
    pub replay_checks: usize,
}

/// One scene-level decision. A blocked bracket has a verified lower bound
/// and a conflicting sample at its upper bound. No state is advanced.
#[derive(Debug, Clone, Serialize)]
pub struct SweepReport {
    /// Whole-segment status.
    pub decision: Decision,
    /// True only for a verified full interval.
    pub path_verified: bool,
    /// Last certified fraction. Zero for unresolved requests.
    pub safe_fraction: f64,
    /// Normalized time bounds of the first limit, when blocked.
    pub bracket: Option<[f64; 2]>,
    /// Limiting or unresolved rule ID when known.
    pub rule_id: Option<String>,
    /// Limiting or unresolved surface IDs in lexical order. Witness points
    /// and feature IDs retain the rule's authored A/B orientation.
    pub surface_ids: Option<[String; 2]>,
    /// Conflicting features and world points at the upper bound.
    pub witness: Option<Witness>,
    /// Diagnostic reason for a block or unresolved request.
    pub reason: Option<String>,
    /// Work performed to reach the decision.
    pub stats: Stats,
}

impl SweepReport {
    fn identify(&mut self, rule: &Rule) {
        self.rule_id = Some(rule.id.clone());
        let (first, second) = PairOrder::new(rule).orient(&rule.a, &rule.b);
        self.surface_ids = Some([first.surface_id.clone(), second.surface_id.clone()]);
    }

    fn uncertain(&mut self, reason: &str) {
        self.decision = Decision::Unresolved;
        self.path_verified = false;
        self.safe_fraction = 0.;
        self.bracket = None;
        self.witness = None;
        self.reason = Some(reason.into());
    }
}

struct Plan<'a> {
    scene: &'a Scene,
    policy: &'a Policy,
    targets: BTreeMap<&'a str, &'a Transform>,
    skins: BTreeMap<&'a str, &'a Deformation>,
    errors: BTreeMap<&'a str, f64>,
    rules: Vec<&'a Rule>,
}

impl<'a> Plan<'a> {
    fn for_sample(scene: &'a Scene, request: &'a SweepRequest, u: f64) -> Result<Self, Error> {
        if !(0.0..=1.).contains(&u) {
            return Err(binding("u", "Expected a fraction in [0,1]"));
        }
        Self::bind(scene, request)
    }

    fn bind(scene: &'a Scene, request: &'a SweepRequest) -> Result<Self, Error> {
        if scene.revision != request.scene_revision {
            return Err(stale(
                "scene_revision",
                "Sweep targets a different scene revision",
            ));
        }
        // Includes closed-solid topology, containment, feature permissions,
        // thickness, asset pins and every active pair at the initial pose.
        scene.validate()?;
        let policy = scene
            .non_penetration
            .as_ref()
            .ok_or_else(|| binding("non_penetration", "Sweep requires protected pairs"))?;
        let mut rules: Vec<_> = policy
            .rules
            .iter()
            .filter(|r| r.active_phases.contains(&policy.phase))
            .collect();
        rules.sort_by_key(|r| &r.id);
        if rules.is_empty() {
            return Err(binding(&policy.phase, "No active protection rules"));
        }
        let mut targets = BTreeMap::new();
        for target in ordered(&request.frames, |f| &f.id) {
            target.end.validate(&target.id)?;
            scene.frame_step(&target.id)?;
            if targets.insert(target.id.as_str(), &target.end).is_some() {
                return Err(binding(&target.id, "Duplicate sweep frame"));
            }
        }
        let source = |id: &str, pin: &str| {
            let surface = policy
                .surfaces
                .iter()
                .find(|s| s.id == id)
                .ok_or_else(|| binding(id, "Unknown sweep surface"))?;
            if surface.revision() != pin {
                return Err(stale(id, "Sweep targets a different surface revision"));
            }
            Ok(surface)
        };
        let mut skins = BTreeMap::new();
        for d in ordered(&request.deformations, |d| &d.surface_id) {
            let id = &d.surface_id;
            let s = source(id, &d.start_revision)?;
            if skins.insert(id.as_str(), d).is_some() {
                return Err(binding(id, "Duplicate deformation"));
            }
            if matches!(s.geometry, Geometry::Solid {}) {
                return Err(unresolved(id, "Deforming solid topology is unsupported"));
            }
            if s.features.len() != d.features.len()
                || s.features
                    .iter()
                    .zip(&d.features)
                    .any(|(a, b)| a.id != b.id || a.triangles.len() != b.triangles.len())
            {
                return Err(unresolved(
                    id,
                    "Deformation changed the feature or triangle correspondence",
                ));
            }
            let mut end = s.clone();
            end.features.clone_from(&d.features);
            if end.revision() != d.end_revision {
                return Err(stale(id, "Incorrect deformation end revision"));
            }
        }
        for r in &rules {
            let morph = skins.contains_key(r.a.surface_id.as_str())
                || skins.contains_key(r.b.surface_id.as_str());
            if (r.motion_model == MotionModel::Deforming) != morph {
                return Err(unresolved(
                    &r.id,
                    "Motion model requires explicit matching skin samples",
                ));
            }
        }
        let mut errors = BTreeMap::new();
        for e in ordered(&request.errors, |e| &e.surface_id) {
            source(&e.surface_id, &e.revision)?;
            let error = e.tessellation_mm + e.distance_field_mm;
            if !error.is_finite()
                || e.tessellation_mm < 0.
                || e.distance_field_mm < 0.
                || errors.insert(e.surface_id.as_str(), error).is_some()
            {
                return Err(binding(
                    &e.surface_id,
                    "Expected unique nonnegative error bounds",
                ));
            }
        }
        Ok(Self {
            scene,
            policy,
            targets,
            skins,
            errors,
            rules,
        })
    }
}

impl Scene {
    /// Evaluate one diagnostic pose using the same channels as the verifier.
    /// The result can be obstructed. Validate before using it as a new scene.
    pub fn sample_sweep(&self, request: &SweepRequest, u: f64) -> Result<Self, Error> {
        Plan::for_sample(self, request, u)?.sample(u)
    }

    /// Sample the verifier's world triangles without committing a pose or
    /// claiming clearance. Use the bracket's upper bound to inspect a hit.
    pub fn inspection_meshes(
        &self,
        request: &SweepRequest,
        u: f64,
    ) -> Result<Vec<InspectionMesh>, Error> {
        let plan = Plan::for_sample(self, request, u)?;
        let mut meshes = Vec::with_capacity(plan.policy.surfaces.len());
        for surface in &plan.policy.surfaces {
            let body = motion::Body::build(&plan, surface)?;
            let mut features = surface.features.clone();
            // The verifier traverses features by ID. Scatter the evaluated
            // triangles back into their authored slots for witness lookup.
            let mut index = 0;
            for f in surface.feature_order() {
                for triangle in &mut features[f].triangles {
                    *triangle = body
                        .at(index, u)
                        .map_err(|why| unresolved(&surface.id, why))?;
                    index += 1;
                }
            }
            meshes.push(InspectionMesh {
                id: surface.id.clone(),
                instance_id: surface.instance_id.clone(),
                features,
            });
        }
        Ok(meshes)
    }

    /// Check a continuous motion without editing the authoring or runtime state.
    /// Invalid starting scenes and malformed bindings return structured errors.
    pub fn verify_sweep(&self, request: &SweepRequest) -> Result<SweepReport, Error> {
        let plan = Plan::bind(self, request)?;
        let mut report = SweepReport {
            decision: Decision::Verified,
            path_verified: true,
            safe_fraction: 1.,
            bracket: None,
            rule_id: None,
            surface_ids: None,
            witness: None,
            reason: None,
            stats: Stats::default(),
        };
        let mut work = ccd::Work::new(request.max_queries.min(MAX_QUERIES));
        let mut bodies = BTreeMap::new();
        for s in ordered(&plan.policy.surfaces, |s| &s.id) {
            let body = motion::Body::build(&plan, s)?;
            for face in &body.faces {
                report.stats.max_vertex_travel_mm =
                    report.stats.max_vertex_travel_mm.max(face.speed);
            }
            bodies.insert(s.id.as_str(), body);
        }
        for r in &plan.rules {
            let a = &bodies[r.a.surface_id.as_str()];
            let b = &bodies[r.b.surface_id.as_str()];
            report.stats.rules += 1;
            let pair = ShellRule {
                id: &r.id,
                a: &r.a.surface_id,
                b: &r.b.surface_id,
                required_gap_mm: r.required_gap_mm,
            };
            let permissions = Some((plan.policy.phase.as_str(), r.contacts.as_slice()));
            match work.pair(pair, permissions, a, b, &mut report.stats) {
                Ok(None) => {}
                Ok(Some(hit)) => {
                    // Across rules the earliest proven prefix and earliest
                    // witnessed violation can come from different brackets.
                    report.safe_fraction = report.safe_fraction.min(hit.lo);
                    // Rules are visited by ID. Strict comparison leaves the
                    // lexically first rule in place for an exact time tie.
                    if report.bracket.is_none_or(|prev| hit.hi < prev[1]) {
                        report.path_verified = false;
                        report.decision = Decision::Blocked;
                        report.bracket = Some([hit.lo, hit.hi]);
                        report.identify(r);
                        report.witness = Some(hit.witness);
                        report.reason = Some(hit.reason.into());
                    }
                }
                Err(reason) => {
                    report.identify(r);
                    report.uncertain(reason);
                    return Ok(report);
                }
            }
        }
        if let Some(bracket) = &mut report.bracket {
            bracket[0] = report.safe_fraction;
        }
        // Audit the accepted prefix through the ordinary scene path. These
        // checks can veto a result but never establish continuous clearance.
        if report.safe_fraction > 0. {
            for fraction in [0.25, 0.5, 0.75, 1.] {
                report.stats.replay_checks += 1;
                if let Err(e) = plan.sample(report.safe_fraction * fraction)?.validate() {
                    report.uncertain(&format!("Independent pose replay failed: {e}"));
                    break;
                }
            }
        }
        Ok(report)
    }
}
