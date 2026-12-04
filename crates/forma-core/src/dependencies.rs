//! Semantic dependency contracts. Correspondence is explicit, never inferred from mesh order.
use crate::{jobs::AssetVersion, Error, Scene, Transform};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Semantic geometry category supplied by the authoring integration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceKind {
    /// Named CAD part.
    Part,
    /// Named CAD surface.
    Surface,
}
/// Author-provided reference frame in asset-local Y-up meters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticReference {
    /// Stable semantic ID, not a mesh/triangle index.
    pub id: String,
    /// Part or surface.
    pub kind: ReferenceKind,
    /// Explicit frame, distinct from instance placement.
    pub frame: Transform,
}
/// Evidence for one old reference. Zero targets means removed; multiple means ambiguous.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    /// Old semantic reference.
    pub source_id: String,
    /// Explicit candidates in the new version.
    pub targets: Vec<String>,
    /// Author/provider explanation of the correspondence.
    pub evidence: String,
}
/// Exact old version and digest against which mapping evidence was produced.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappingEvidence {
    /// Base asset identity/version.
    pub base: AssetVersion,
    /// Base manifest digest; prevents evidence reuse for different bytes.
    pub source_digest: String,
    /// Explicit reference correspondences.
    pub mappings: Vec<Mapping>,
}
/// Digest-bound semantic metadata carried inside the authored manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Semantics {
    /// Must be forma.semantics/1.
    pub schema_id: String,
    /// Persistent local frame identity.
    pub frame_id: String,
    /// Asset origin/basis relative to the author's stable design frame, Y-up meters.
    pub local_frame: Transform,
    /// Available named geometry references.
    pub references: Vec<SemanticReference>,
    /// Mapping from the exact base version, when this is an edit.
    pub mapping: Option<MappingEvidence>,
}
impl Semantics {
    /// Reject malformed identities, duplicate references and invalid frames.
    pub fn validate(&self) -> Result<(), Error> {
        if self.schema_id != "forma.semantics/1" {
            return Err(Error::new(
                "SCHEMA",
                "semantics.schema_id",
                "Unsupported semantic contract",
            ));
        }
        crate::identifier(&self.frame_id, "semantics.frame_id")?;
        self.local_frame.validate("semantics.local_frame")?;
        if self.references.len() > 256 {
            return Err(Error::new(
                "DEPENDENCY_LIMIT",
                "references",
                "At most 256 references",
            ));
        }
        let mut ids = HashSet::new();
        for r in &self.references {
            crate::identifier(&r.id, "reference.id")?;
            r.frame.validate(&r.id)?;
            if !ids.insert(&r.id) {
                return Err(Error::new(
                    "IDENTITY",
                    &r.id,
                    "Duplicate semantic reference",
                ));
            }
        }
        if let Some(e) = &self.mapping {
            crate::identifier(&e.base.asset_id, "mapping.base")?;
            crate::identifier(&e.source_digest, "mapping.source_digest")?;
            if e.mappings.len() > 256 {
                return Err(Error::new(
                    "DEPENDENCY_LIMIT",
                    "mappings",
                    "At most 256 mappings",
                ));
            }
            let mut sources = HashSet::new();
            for m in &e.mappings {
                crate::identifier(&m.source_id, "mapping.source_id")?;
                crate::identifier(&m.evidence, "mapping.evidence")?;
                if !sources.insert(&m.source_id) || m.targets.len() > 256 {
                    return Err(Error::new(
                        "IDENTITY",
                        &m.source_id,
                        "Duplicate or oversized mapping",
                    ));
                }
                let mut targets = HashSet::new();
                for t in &m.targets {
                    if !ids.contains(t) || !targets.insert(t) {
                        return Err(Error::new(
                            "REFERENCE",
                            t,
                            "Mapping target missing or duplicated",
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}
/// Consumer whose binding must survive geometry replacement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyKind {
    /// Persisted selected part/surface.
    Selection,
    /// Child planning region.
    WorkZone,
    /// Mounted camera represented by a scene instance.
    Camera,
    /// Other mounted instance.
    Mount,
    /// Physics collision binding.
    Collision,
    /// Physics joint binding.
    Joint,
    /// Physical support/contact binding.
    Support,
    /// Other externally owned runtime binding.
    Runtime,
}
impl DependencyKind {
    /// Whether replacement requires an external runtime refresh adapter.
    pub fn runtime_bound(&self) -> bool {
        matches!(
            self,
            Self::Collision | Self::Joint | Self::Support | Self::Runtime
        )
    }
}
/// Exact external runtime allowed to retire a whole-instance binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeOwner {
    /// Registered machine identifier.
    pub machine_id: String,
    /// Boot identity of the control host.
    pub epoch: String,
}
/// Explicit dependency owned by a scene entity and targeting an instance's semantic reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    /// Unique binding identity.
    pub id: String,
    /// Affected scene entity ID.
    pub entity_id: String,
    /// Asset instance supplying geometry.
    pub instance_id: String,
    /// Binding category.
    pub kind: DependencyKind,
    /// Required for attachments and selections; optional for whole-body runtime bindings.
    pub reference_id: Option<String>,
    /// Optional authenticated adapter ownership; old guards require manual migration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_owner: Option<RuntimeOwner>,
}
/// One unresolved dependency and actionable remediation.
#[derive(Debug, Clone, Serialize)]
pub struct Unresolved {
    /// Affected binding, if declared.
    pub dependency_id: Option<String>,
    /// Affected scene entity.
    pub entity_id: String,
    /// Replaced instance.
    pub instance_id: String,
    /// Stable error reason.
    pub reason: String,
    /// Explicit next step, never an inferred reattachment.
    pub remediation: String,
}
/// Validate declared references against current pins and actual parent relationships.
pub fn validate(scene: &Scene) -> Result<(), Error> {
    if scene.dependencies.len() > 512 {
        return Err(Error::new(
            "DEPENDENCY_LIMIT",
            "dependencies",
            "At most 512 bindings",
        ));
    }
    let mut ids = HashSet::new();
    for d in &scene.dependencies {
        crate::identifier(&d.id, "dependency.id")?;
        if let Some(runtime) = &d.runtime_owner {
            crate::identifier(&runtime.machine_id, "runtime_owner.machine_id")?;
            crate::identifier(&runtime.epoch, "runtime_owner.epoch")?;
            if d.kind != DependencyKind::Runtime
                || d.entity_id != d.instance_id
                || d.reference_id.is_some()
            {
                return Err(Error::new(
                    "RUNTIME_BINDING",
                    &d.id,
                    "Runtime owner requires a whole-instance runtime dependency",
                ));
            }
        }
        if !ids.insert(&d.id) {
            return Err(Error::new("IDENTITY", &d.id, "Duplicate dependency"));
        }
        let target = scene
            .instances
            .iter()
            .find(|i| i.id == d.instance_id)
            .ok_or_else(|| Error::new("REFERENCE", &d.id, "Missing target instance"))?;
        let owner = scene.instances.iter().find(|i| i.id == d.entity_id);
        let zone = scene.regions.iter().find(|r| r.id == d.entity_id);
        if owner.is_none() && zone.is_none() {
            return Err(Error::new("REFERENCE", &d.id, "Missing affected entity"));
        }
        let valid_parent = match d.kind {
            DependencyKind::WorkZone => {
                zone.is_some_and(|r| r.parent_id.as_deref() == Some(&d.instance_id))
            }
            DependencyKind::Camera | DependencyKind::Mount => {
                owner.is_some_and(|i| i.parent_id.as_deref() == Some(&d.instance_id))
            }
            _ => true,
        };
        if !valid_parent {
            return Err(Error::new(
                "REFERENCE",
                &d.id,
                "Attachment owner must be a direct child of its target",
            ));
        }
        if let Some(reference) = &d.reference_id {
            let exists = scene
                .assets
                .iter()
                .find(|a| a.id == target.asset_id && a.filesystem_version == target.asset_version)
                .and_then(|a| a.semantics.as_ref())
                .is_some_and(|s| s.references.iter().any(|r| &r.id == reference));
            if !exists {
                return Err(Error::new(
                    "REFERENCE",
                    &d.id,
                    "Semantic reference absent from the pinned asset",
                ));
            }
        } else if !d.kind.runtime_bound() {
            return Err(Error::new(
                "REFERENCE",
                &d.id,
                "Attachment/selection requires a semantic reference",
            ));
        }
    }
    Ok(())
}

/// Reconcile only explicitly evidenced, frame-compatible references. All runtime bindings
/// block until a supported adapter exists; no binding is silently resumed or discarded.
pub fn reconcile(before: &Scene, after: &mut Scene) -> Result<(), Error> {
    before.validate()?;
    if before.dependencies != after.dependencies {
        return Err(Error::new(
            "DEPENDENCY_BLOCKED",
            "dependencies",
            "Publication cannot discard or pre-rewrite bindings before reconciliation",
        ));
    }
    let mut unresolved = Vec::new();
    let mut updates = Vec::new();
    for old in &before.instances {
        let new = after
            .instances
            .iter()
            .find(|i| i.id == old.id)
            .ok_or_else(|| {
                Error::new(
                    "DEPENDENCY_BLOCKED",
                    &old.id,
                    "Instance removal requires explicit dependency reconciliation",
                )
            })?;
        if old.asset_id == new.asset_id && old.asset_version == new.asset_version {
            continue;
        }
        let mut reject =
            |dependency: Option<&Dependency>, entity: &str, reason: &str, remediation: &str| {
                unresolved.push(Unresolved {
                    dependency_id: dependency.map(|d| d.id.clone()),
                    entity_id: entity.into(),
                    instance_id: old.id.clone(),
                    reason: reason.into(),
                    remediation: remediation.into(),
                });
            };
        let source = before
            .assets
            .iter()
            .find(|a| a.id == old.asset_id && a.filesystem_version == old.asset_version)
            .ok_or_else(|| Error::new("REFERENCE", &old.id, "Missing source asset"))?;
        let target = after
            .assets
            .iter()
            .find(|a| a.id == new.asset_id && a.filesystem_version == new.asset_version)
            .ok_or_else(|| Error::new("REFERENCE", &new.id, "Missing target asset"))?;
        if let Some(semantics) = &target.semantics {
            semantics.validate()?;
        }
        if old.transform != new.transform {
            reject(
                None,
                &old.id,
                "INSTANCE_PLACEMENT_CHANGED",
                "Preserve the instance placement; reconcile geometry separately",
            );
        }
        let frames_match = match (&source.semantics, &target.semantics) {
            (Some(a), Some(b)) => a.frame_id == b.frame_id && a.local_frame == b.local_frame,
            (None, None) => true, // Legacy unannotated results retain the #11 conservative policy.
            _ => false,
        };
        if !frames_match {
            reject(None, &old.id, "ASSET_FRAME_CHANGED", "Author a version in the same explicit local frame; automatic origin compensation is unsupported");
        }
        if old.cloud_version_id.is_some() {
            reject(None, &old.id, "RUNTIME_ADAPTER_REQUIRED", "Detach the cloud binding through its owner before replacement; no refresh adapter is installed");
        }
        for child in before
            .instances
            .iter()
            .filter(|i| i.parent_id.as_deref() == Some(&old.id))
            .map(|i| (&i.id, false))
            .chain(
                before
                    .regions
                    .iter()
                    .filter(|r| r.parent_id.as_deref() == Some(&old.id))
                    .map(|r| (&r.id, true)),
            )
        {
            if !before.dependencies.iter().any(|d| {
                d.instance_id == old.id
                    && &d.entity_id == child.0
                    && if child.1 {
                        d.kind == DependencyKind::WorkZone
                    } else {
                        matches!(d.kind, DependencyKind::Camera | DependencyKind::Mount)
                    }
            }) {
                reject(
                    None,
                    child.0,
                    "UNDECLARED_ATTACHMENT",
                    "Bind this child to an explicit semantic reference before replacement",
                );
            }
        }
        for d in before
            .dependencies
            .iter()
            .filter(|d| d.instance_id == old.id)
        {
            if d.kind.runtime_bound() {
                reject(Some(d), &d.entity_id, "RUNTIME_ADAPTER_REQUIRED", "Stop and detach this binding through its runtime owner; no collision/joint/support refresh adapter is installed");
                continue;
            }
            let mapping = target
                .semantics
                .as_ref()
                .and_then(|s| s.mapping.as_ref())
                .filter(|m| {
                    m.base.asset_id == source.id
                        && Some(m.base.version) == source.filesystem_version
                        && m.source_digest == source.source_digest
                })
                .and_then(|m| {
                    m.mappings
                        .iter()
                        .find(|m| Some(&m.source_id) == d.reference_id.as_ref())
                });
            let Some(mapping) = mapping else {
                reject(
                    Some(d),
                    &d.entity_id,
                    "MAPPING_REQUIRED",
                    "Supply semantic mapping evidence bound to the exact base version and digest",
                );
                continue;
            };
            if mapping.targets.len() != 1 {
                reject(Some(d), &d.entity_id, if mapping.targets.is_empty() { "REFERENCE_REMOVED" } else { "REFERENCE_AMBIGUOUS" }, "Explicitly rebind or remove the affected dependency; no face is selected automatically");
                continue;
            }
            let old_ref = source.semantics.as_ref().and_then(|s| {
                s.references
                    .iter()
                    .find(|r| Some(&r.id) == d.reference_id.as_ref())
            });
            let new_ref = target
                .semantics
                .as_ref()
                .and_then(|s| s.references.iter().find(|r| r.id == mapping.targets[0]));
            if !matches!((old_ref, new_ref), (Some(a),Some(b)) if a.kind == b.kind && a.frame == b.frame)
            {
                reject(Some(d), &d.entity_id, "REFERENCE_FRAME_CHANGED", "Reconcile the attachment frame explicitly; automatic repositioning is unsupported");
                continue;
            }
            updates.push((d.id.clone(), mapping.targets[0].clone()));
        }
    }
    if !unresolved.is_empty() {
        let mut error = Error::new(
            "DEPENDENCY_BLOCKED",
            "dependencies",
            "Resolve the reported dependencies before publishing; scene and bindings are unchanged",
        );
        error.details = Some(Box::new(serde_json::json!({"unresolved":unresolved})));
        return Err(error);
    }
    for (id, reference) in updates {
        after
            .dependencies
            .iter_mut()
            .find(|d| d.id == id)
            .unwrap()
            .reference_id = Some(reference);
    }
    Ok(())
}
