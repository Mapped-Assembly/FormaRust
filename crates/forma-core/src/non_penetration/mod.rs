//! Declarative, revision-bound initial fit for the authored scene.
//! Each check resolves the current parent graph and supplied physical triangles.
//! A successful fit makes no statement about motion between two samples.

mod fit;
mod proximity;
mod solid;
pub mod sweep;

use crate::{identifier, Error, Scene, Transform};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub use fit::{FitReport, PairFit, Witness};

/// A physical triangle in authored units and frame.
pub type Triangle = [[f64; 3]; 3];

/// Authoritative declarations for the protected subset of a scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// Current assembly or operating phase.
    pub phase: String,
    /// Complete phase vocabulary for this policy.
    pub phases: Vec<String>,
    /// Physical geometry, independent of display visibility and LOD.
    pub surfaces: Vec<Surface>,
    /// Pairs and their phase-specific requirements.
    pub rules: Vec<Rule>,
}

// Absence is backwards compatible. An explicit null must not disable checking.
pub(crate) fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Policy>, D::Error> {
    Policy::deserialize(d).map(Some)
}

/// Length scale of feature coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Units {
    /// Millimetres.
    #[serde(rename = "mm")]
    Millimetres,
    /// Metres.
    #[serde(rename = "m")]
    Metres,
}

/// Right-handed basis before the instance-local attachment transform.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frame {
    /// Native scene basis.
    InstanceYUp,
    /// Mechanical basis, converted using the shared CAD convention.
    CadZUp,
}

/// Interior semantics. Unsupported solids are never treated as sheets.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Geometry {
    /// Connected, closed convex boundary.
    Solid {},
    /// Union of triangles thickened symmetrically, including their edges.
    Shell {
        /// Full thickness in millimetres, strictly positive.
        thickness_mm: f64,
    },
}

/// A named region of a physical mesh.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    /// Stable feature ID scoped to its surface.
    pub id: String,
    /// All physical triangles in source order.
    pub triangles: Vec<Triangle>,
}

/// One revision of an instance's protected geometry or posed skin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    /// Stable surface ID across refits.
    pub id: String,
    /// Exact placed instance, independent of its display name.
    pub instance_id: String,
    /// Required asset identity.
    pub asset_id: String,
    /// Required filesystem pin, including absence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_version: Option<u64>,
    /// Required cloud pin, including absence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_version_id: Option<String>,
    /// Content digest on the scene's matching asset reference.
    pub source_digest: String,
    /// Scale of source vertices.
    pub units: Units,
    /// Basis of source vertices.
    pub frame: Frame,
    /// Y-up, metric attachment relative to the instance. Defaults to identity.
    #[serde(default)]
    pub local_frame: Transform,
    /// Material occupancy.
    pub geometry: Geometry,
    /// Complete feature partition.
    pub features: Vec<Feature>,
}

// JavaScript serializes negative zero as zero. A round trip through an
// editor must not require a new pin for the same physical coordinate.
struct Canonical;
impl serde_json::ser::Formatter for Canonical {
    fn write_f64<W: std::io::Write + ?Sized>(
        &mut self,
        writer: &mut W,
        value: f64,
    ) -> std::io::Result<()> {
        serde_json::ser::CompactFormatter.write_f64(writer, if value == 0. { 0. } else { value })
    }
}

impl Surface {
    // Face order is shared by static queries and the swept BVH. Keep the
    // authored indices for skin correspondence and the original content pin.
    fn feature_order(&self) -> Vec<usize> {
        let mut order: Vec<_> = (0..self.features.len()).collect();
        order.sort_unstable_by_key(|&i| &self.features[i].id);
        order
    }

    /// Compute an explicit content pin when authoring or rebinding. Includes
    /// feature identity, skin vertices, attachment, thickness and asset pins.
    /// World placements are live inputs, checked at every validation.
    pub fn revision(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(b"forma.non_penetration.surface/1\0");
        self.serialize(&mut serde_json::Serializer::with_formatter(
            &mut hash, Canonical,
        ))
        .expect("serializable surface");
        format!("sha256:{:x}", hash.finalize())
    }
}

/// A rule never implicitly adopts a changed mesh.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selector {
    /// Stable ID in the policy's surface table.
    pub surface_id: String,
    /// Exact content pin from [Surface::revision].
    pub revision: String,
}

/// Explicit local permission for zero occupied gap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    /// Feature on the first surface.
    pub a_feature: String,
    /// Feature on the second surface.
    pub b_feature: String,
    /// A single phase in which the permission applies.
    pub phase: String,
}

/// Declared motion to be verified separately from this snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionModel {
    /// Fixed local geometry.
    Rigid,
    /// Supplied vertices represent one posed sample.
    Deforming,
}

/// Supported response to a rejected candidate.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    /// Reject the edit, leaving the committed scene unchanged.
    Block,
}

/// A protected pair with an explicit clearance policy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Stable rule identity.
    pub id: String,
    /// First endpoint.
    pub a: Selector,
    /// Second endpoint.
    pub b: Selector,
    /// Minimum free gap between occupied regions in mm.
    pub required_gap_mm: f64,
    /// Nonempty subset of the policy's phases.
    pub active_phases: Vec<String>,
    /// Motion intent, never an approval to interpolate.
    pub motion_model: MotionModel,
    /// How to handle an invalid candidate.
    pub response: Response,
    /// Scoped exceptions. An empty list forbids all touching.
    pub contacts: Vec<Contact>,
}

// Evaluate each unordered physical pair in the same direction, even when
// the author exchanges A and B. This fixes distance ties and budget use.
// Applying the swap again restores the authored contact and witness sides.
#[derive(Clone, Copy)]
struct PairOrder(bool);

impl PairOrder {
    fn new(rule: &Rule) -> Self {
        Self(rule.a.surface_id > rule.b.surface_id)
    }

    fn orient<T>(self, a: T, b: T) -> (T, T) {
        if self.0 {
            (b, a)
        } else {
            (a, b)
        }
    }
}

fn ordered<'a, T>(items: &'a [T], id: impl Fn(&'a T) -> &'a str) -> Vec<&'a T> {
    let mut result: Vec<_> = items.iter().collect();
    result.sort_unstable_by_key(|&item| id(item));
    result
}

// Error-free transforms. Each pair sums to the exact result, residual last.
fn two_sum(a: f64, b: f64) -> [f64; 2] {
    let s = a + b;
    let t = s - a;
    [s, (a - (s - t)) + (b - t)]
}

fn binding(id: &str, reason: &str) -> Error {
    Error::new("NON_PENETRATION_BINDING", id, reason)
}

fn stale(id: &str, reason: &str) -> Error {
    Error::new("NON_PENETRATION_STALE", id, reason)
}

fn unresolved(id: &str, reason: &str) -> Error {
    Error::new("NON_PENETRATION_UNRESOLVED", id, reason)
}

fn unique<'a>(
    ids: impl Iterator<Item = &'a String>,
    path: &str,
) -> Result<BTreeSet<&'a str>, Error> {
    let mut seen = BTreeSet::new();
    for id in ids {
        identifier(id, path)?;
        if !seen.insert(id.as_str()) {
            return Err(binding(id, "Duplicate identity"));
        }
    }
    if seen.is_empty() {
        return Err(binding(path, "Expected a nonempty collection"));
    }
    Ok(seen)
}

struct Bound<'a> {
    source: &'a Surface,
    revision: String,
    features: BTreeSet<&'a str>,
    mesh: fit::Mesh<'a>,
}

impl Policy {
    pub(super) fn compile(&self, scene: &Scene) -> Result<FitReport, Error> {
        let phases = unique(self.phases.iter(), "non_penetration.phases")?;
        if !phases.contains(self.phase.as_str()) {
            return Err(binding(&self.phase, "Unknown current phase"));
        }
        unique(
            self.surfaces.iter().map(|s| &s.id),
            "non_penetration.surfaces",
        )?;
        unique(self.rules.iter().map(|r| &r.id), "non_penetration.rules")?;
        let mut surfaces = BTreeMap::new();
        let mut transforms = 2_000_000;
        for s in ordered(&self.surfaces, |s| &s.id) {
            let instance = scene
                .instances
                .iter()
                .find(|i| i.id == s.instance_id)
                .ok_or_else(|| binding(&s.id, "Unknown instance"))?;
            if s.asset_id != instance.asset_id
                || s.asset_version != instance.asset_version
                || s.cloud_version_id != instance.cloud_version_id
                || !scene.assets.iter().any(|a| {
                    a.id == s.asset_id
                        && a.filesystem_version == s.asset_version
                        && a.source_digest == s.source_digest
                })
            {
                return Err(stale(
                    &s.id,
                    "Instance asset, version or source digest changed",
                ));
            }
            let features = unique(s.features.iter().map(|f| &f.id), &s.id)?;
            let mesh = fit::Mesh::resolve(s, scene, &mut transforms)?;
            surfaces.insert(
                s.id.as_str(),
                Bound {
                    source: s,
                    revision: s.revision(),
                    features,
                    mesh,
                },
            );
        }

        // Validate the complete contract before testing any active pair.
        let mut used = BTreeSet::new();
        let mut claims = BTreeSet::new();
        let mut pairs = BTreeMap::new();
        for rule in ordered(&self.rules, |r| &r.id) {
            let resolve = |selector: &Selector| {
                let surface = surfaces
                    .get(selector.surface_id.as_str())
                    .ok_or_else(|| binding(&selector.surface_id, "Unknown surface"))?;
                if selector.revision != surface.revision {
                    return Err(stale(&selector.surface_id, "Geometry revision changed"));
                }
                Ok(surface)
            };
            let (a, b) = (resolve(&rule.a)?, resolve(&rule.b)?);
            let mut ids = [a.source.id.as_str(), b.source.id.as_str()];
            ids.sort();
            if ids[0] == ids[1] {
                return Err(binding(&rule.id, "A surface cannot be paired with itself"));
            }
            used.extend(ids);
            if !rule.required_gap_mm.is_finite() || rule.required_gap_mm < 0. {
                return Err(binding(&rule.id, "Expected a finite nonnegative gap in mm"));
            }
            let active = unique(rule.active_phases.iter(), &rule.id)?;
            if !active.is_subset(&phases) {
                return Err(binding(&rule.id, "Unknown active phase"));
            }
            for phase in &active {
                if !claims.insert((ids, *phase)) {
                    return Err(binding(
                        &rule.id,
                        "Conflicting rules for the same pair and phase",
                    ));
                }
            }
            let mut contacts = BTreeSet::new();
            for c in &rule.contacts {
                if !active.contains(c.phase.as_str())
                    || !a.features.contains(c.a_feature.as_str())
                    || !b.features.contains(c.b_feature.as_str())
                    || !contacts.insert((&c.a_feature, &c.b_feature, &c.phase))
                {
                    return Err(binding(
                        &rule.id,
                        "Missing, duplicate or inactive contact binding",
                    ));
                }
            }
            pairs.insert(&rule.id, (rule, a, b));
        }
        if let Some(id) = surfaces.keys().find(|id| !used.contains(**id)) {
            return Err(binding(id, "Surface has no protection rule"));
        }
        fit::check(&self.phase, pairs.into_values())
    }
}

/// CAD publication can advance an affected surface and its revision pins.
/// Changing the actual protection contract requires a separate authored edit.
pub(crate) fn check_publication(before: &Scene, after: &Scene) -> Result<(), Error> {
    let Some(old) = &before.non_penetration else {
        return Ok(());
    };
    let changed = || {
        binding(
            "non_penetration",
            "Publication cannot remove or change the protection contract",
        )
    };
    let next = after.non_penetration.as_ref().ok_or_else(changed)?;
    if old.phase != next.phase
        || old.phases != next.phases
        || old.rules.len() != next.rules.len()
        || old.surfaces.len() != next.surfaces.len()
    {
        return Err(changed());
    }
    for (prior, current) in old.rules.iter().zip(&next.rules) {
        let mut expected = prior.clone();
        expected.a.revision.clone_from(&current.a.revision);
        expected.b.revision.clone_from(&current.b.revision);
        if &expected != current {
            return Err(changed());
        }
    }
    for (prior, current) in old.surfaces.iter().zip(&next.surfaces) {
        if prior.id != current.id
            || prior.instance_id != current.instance_id
            || prior.asset_id != current.asset_id
            || (prior.asset_version == current.asset_version && prior != current)
        {
            return Err(changed());
        }
    }
    Ok(())
}
