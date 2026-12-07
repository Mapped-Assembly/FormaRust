//! Shared scene and task authority. Engine and display bindings supply platform I/O.
#![warn(missing_docs)]
mod animation;
pub mod dependencies;
pub mod eco;
pub mod edit;
pub mod execution;
mod frames;
pub mod jobs;
pub mod oi;
pub mod physics;
pub mod publication;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Version of the Rust editing snapshot, independent of source document versions.
pub const SCHEMA_VERSION: &str = "0.1.0";

/// Structured failure suitable for a future service response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Error {
    /// Stable machine-readable category.
    pub code: String,
    /// Field or entity associated with the failure.
    pub path: String,
    /// Optional structured diagnostics such as unresolved dependency reports.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Box<serde_json::Value>>,
    /// Explanation for the caller.
    pub message: String,
}
impl Error {
    /// Construct a validation failure.
    pub fn new(code: &str, path: &str, message: &str) -> Self {
        Self {
            details: None,
            code: code.into(),
            path: path.into(),
            message: message.into(),
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at {}: {}", self.code, self.path, self.message)
    }
}
impl std::error::Error for Error {}

/// Explicit right-handed, metric, Y-up conventions inherited from OI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coordinates {
    /// Must be "m".
    pub units: String,
    /// Must be "Y".
    pub up_axis: String,
    /// Must be "right".
    pub handedness: String,
}
impl Default for Coordinates {
    fn default() -> Self {
        Self {
            units: "m".into(),
            up_axis: "Y".into(),
            handedness: "right".into(),
        }
    }
}

/// Parent-relative pose; no implicit scale or axis conversion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transform {
    /// XYZ translation in meters.
    pub translation_m: [f64; 3],
    /// Intrinsic XYZ Euler angles in degrees, matching Three.js Euler order XYZ.
    pub rotation_xyz_deg: [f64; 3],
}
impl Default for Transform {
    fn default() -> Self {
        Self {
            translation_m: [0.0; 3],
            rotation_xyz_deg: [0.0; 3],
        }
    }
}
impl Transform {
    /// Validate finite components before serialization or use.
    pub fn validate(&self, path: &str) -> Result<(), Error> {
        finite(&self.translation_m, path)?;
        finite(&self.rotation_xyz_deg, path)
    }
}

/// An asset identity pinned by source digest, with source revision preserved when supplied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetReference {
    /// Optional scene appearance in linear RGB, channels 0..=1; absent means white for uncolored geometry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_rgb: Option<[f64; 3]>,
    /// Manifest-bound semantic reference inventory and mapping evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantics: Option<dependencies::Semantics>,
    /// Stable source asset identity.
    pub id: String,
    /// Explicit filesystem version; absent for legacy references.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filesystem_version: Option<u64>,
    /// Workspace-relative authored manifest; digest binds its geometry metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_path: Option<String>,
    /// Source content digest; never synthesize a version such as v0.
    pub source_digest: String,
    /// OpenForma project revision, if present in the source.
    pub project_revision: Option<String>,
    /// XYZ dimensions in meters (not OI room width/depth/height order).
    pub dimensions_xyz_m: [f64; 3],
}

/// Placed asset; the asset geometry is owned by its source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    /// Scene entity ID.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// ID in the scene's asset references.
    pub asset_id: String,
    /// Explicit filesystem version pin, independent of cloud identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_version: Option<u64>,
    /// Exact cloud geometry version when present; separate from project revision.
    pub cloud_version_id: Option<String>,
    /// Parent instance or region; None means scene coordinates.
    pub parent_id: Option<String>,
    /// Parent-relative pose.
    pub transform: Transform,
    /// Display visibility, not physical existence.
    pub visible: bool,
}

/// Rectangular planning envelope on its local XZ plane; does not create walls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    /// Unique scene entity ID.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Parent instance or region; None means scene coordinates.
    pub parent_id: Option<String>,
    /// Origin at the rectangle's center, relative to parent.
    pub transform: Transform,
    /// Positive X width and Z depth in meters.
    pub size_xz_m: [f64; 2],
}

/// Stable client selection target. Deliberately absent from Scene state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "id",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum SelectionTarget {
    /// Select an instance.
    Instance(String),
    /// Select a planning region.
    Region(String),
}

/// Explicit logical item membership, independent of transform parents and runtime bindings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneItem {
    /// Stable identity for this item instance (not the shared asset type).
    pub id: String,
    /// User-facing instance name.
    pub name: String,
    /// Exact component instances belonging to this item; membership cannot overlap.
    pub instance_ids: Vec<String>,
}

/// Versioned editable snapshot with an opaque source archive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// Legacy 0.1.0, pins in 0.2.0, dependencies in 0.3.0, logical items in 0.4.0.
    pub schema_version: String,
    /// Caller-supplied stable scene ID.
    pub id: String,
    /// Authoritative scene revision; imports start at zero.
    pub revision: u64,
    /// Explicit coordinate conventions.
    pub coordinates: Coordinates,
    /// Room dimensions in OI's width/depth/height order.
    pub room_width_depth_height_m: [f64; 3],
    /// Source assets.
    pub assets: Vec<AssetReference>,
    /// Placed instances.
    pub instances: Vec<Instance>,
    /// Logical item inventory; unlisted instances remain standalone items.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<SceneItem>,
    /// Planning regions, not physical geometry.
    pub regions: Vec<Region>,
    /// Declared selections, attachments and runtime bindings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<dependencies::Dependency>,
    /// Committed authored display timeline, independent of physical execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<serde_json::Value>,
    /// Original OI document, including geometry/metadata not interpreted by this core.
    /// This archive is provenance, never a second authority for current transforms.
    pub source_oi: Option<serde_json::Value>,
}
impl Scene {
    /// Decode and validate a native snapshot. Unknown fields are rejected.
    pub fn from_json(input: &str) -> Result<Self, Error> {
        let scene: Self =
            serde_json::from_str(input).map_err(|e| Error::new("DECODE", "$", &e.to_string()))?;
        scene.validate()?;
        Ok(scene)
    }
    /// Validate before writing so non-finite floats cannot silently become null.
    pub fn to_json(&self) -> Result<String, Error> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| Error::new("ENCODE", "$", &e.to_string()))
    }
    /// Validate identities, references, dimensions, frames and the parent graph.
    pub fn validate(&self) -> Result<(), Error> {
        if self.schema_version != SCHEMA_VERSION
            && self.schema_version != "0.2.0"
            && self.schema_version != "0.3.0"
            && self.schema_version != "0.4.0"
        {
            return Err(Error::new(
                "SCHEMA",
                "schema_version",
                "Unsupported snapshot version",
            ));
        }
        if self.schema_version != "0.3.0"
            && self.schema_version != "0.4.0"
            && (!self.dependencies.is_empty() || self.assets.iter().any(|a| a.semantics.is_some()))
        {
            return Err(Error::new(
                "SCHEMA",
                "schema_version",
                "Semantic dependencies require snapshot 0.3.0",
            ));
        }
        identifier(&self.id, "id")?;
        if self.coordinates != Coordinates::default() {
            return Err(Error::new(
                "FRAME",
                "coordinates",
                "Expected meters, Y up, right handed",
            ));
        }
        positive(&self.room_width_depth_height_m, "room_width_depth_height_m")?;
        let mut assets = HashSet::new();
        for asset in &self.assets {
            identifier(&asset.id, "assets.id")?;
            if let Some(semantics) = &asset.semantics {
                semantics.validate()?;
                if asset.filesystem_version.is_none() {
                    return Err(Error::new(
                        "REFERENCE",
                        &asset.id,
                        "Semantic inventory requires an explicit version",
                    ));
                }
            }
            if !assets.insert((asset.id.as_str(), asset.filesystem_version)) {
                return Err(Error::new("DUPLICATE_ID", &asset.id, "Duplicate asset"));
            }
            if asset.filesystem_version.is_some() != asset.manifest_path.is_some()
                || (self.schema_version == SCHEMA_VERSION && asset.filesystem_version.is_some())
            {
                return Err(Error::new(
                    "SCHEMA",
                    &asset.id,
                    "Versioned assets require schema 0.2.0 and a manifest",
                ));
            }
            identifier(&asset.source_digest, "assets.source_digest")?;
            if let Some(revision) = &asset.project_revision {
                identifier(revision, "project_revision")?;
            }
            if let Some(color) = &asset.color_rgb {
                finite(color, "assets.color_rgb")?;
                if color.iter().any(|v| !(0.0..=1.0).contains(v)) {
                    return Err(Error::new(
                        "COLOR",
                        "assets.color_rgb",
                        "Color channels must be between 0 and 1",
                    ));
                }
            }
            // OI permits zero-thickness imported surfaces.
            finite(&asset.dimensions_xyz_m, "assets.dimensions_xyz_m")?;
            if asset.dimensions_xyz_m.iter().any(|v| *v < 0.0) {
                return Err(Error::new(
                    "DIMENSIONS",
                    &asset.id,
                    "Asset dimensions must be nonnegative",
                ));
            }
        }
        let mut parents = HashMap::new();
        for item in &self.instances {
            entity(
                &mut parents,
                &item.id,
                &item.name,
                item.parent_id.as_deref(),
                &item.transform,
            )?;
            if !assets.contains(&(item.asset_id.as_str(), item.asset_version)) {
                return Err(Error::new("REFERENCE", &item.id, "Missing asset"));
            }
            if let Some(version) = &item.cloud_version_id {
                identifier(version, "cloud_version_id")?;
            }
        }
        for region in &self.regions {
            entity(
                &mut parents,
                &region.id,
                &region.name,
                region.parent_id.as_deref(),
                &region.transform,
            )?;
            positive(&region.size_xz_m, &region.id)?;
        }
        for (&id, parent) in &parents {
            if let Some(parent) = parent {
                if !parents.contains_key(parent) {
                    return Err(Error::new("REFERENCE", id, "Missing parent"));
                }
            }
            let mut seen = HashSet::new();
            let mut current = Some(id);
            while let Some(node) = current {
                if !seen.insert(node) {
                    return Err(Error::new("CYCLE", id, "Parent graph contains a cycle"));
                }
                current = parents.get(node).copied().flatten();
            }
        }
        if let Some(animation) = &self.animation {
            animation::validate(self, animation)?;
        }
        if !self.items.is_empty() && self.schema_version != "0.4.0" {
            return Err(Error::new(
                "SCHEMA",
                "items",
                "Logical items require snapshot 0.4.0",
            ));
        }
        let instance_ids: HashSet<_> = self.instances.iter().map(|i| i.id.as_str()).collect();
        let mut item_ids = HashSet::new();
        let mut members = HashSet::new();
        for item in &self.items {
            identifier(&item.id, "items.id")?;
            identifier(&item.name, "items.name")?;
            if !item_ids.insert(&item.id) || parents.contains_key(item.id.as_str()) {
                return Err(Error::new(
                    "DUPLICATE_ID",
                    &item.id,
                    "Item identity must be unique",
                ));
            }
            if item.instance_ids.is_empty() {
                return Err(Error::new(
                    "REFERENCE",
                    &item.id,
                    "Item requires component instances",
                ));
            }
            for id in &item.instance_ids {
                if !instance_ids.contains(id.as_str()) {
                    return Err(Error::new(
                        "REFERENCE",
                        id,
                        "Item references a missing instance",
                    ));
                }
                if !members.insert(id) {
                    return Err(Error::new(
                        "DUPLICATE_ID",
                        id,
                        "Instance belongs to multiple items or is repeated",
                    ));
                }
            }
        }
        dependencies::validate(self)?;
        Ok(())
    }
    /// Ensure a client selection resolves without changing scene state.
    pub fn validate_selection(&self, target: &SelectionTarget) -> Result<(), Error> {
        let found = match target {
            SelectionTarget::Instance(id) => self.instances.iter().any(|i| &i.id == id),
            SelectionTarget::Region(id) => self.regions.iter().any(|r| &r.id == id),
        };
        if found {
            Ok(())
        } else {
            Err(Error::new(
                "REFERENCE",
                "selection",
                "Unknown selection target",
            ))
        }
    }
}

fn entity<'a>(
    parents: &mut HashMap<&'a str, Option<&'a str>>,
    id: &'a str,
    name: &str,
    parent: Option<&'a str>,
    pose: &Transform,
) -> Result<(), Error> {
    identifier(id, "entity.id")?;
    identifier(name, "entity.name")?;
    if parents.insert(id, parent).is_some() {
        return Err(Error::new("DUPLICATE_ID", id, "Duplicate scene entity"));
    }
    pose.validate(id)
}
pub(crate) fn identifier(value: &str, path: &str) -> Result<(), Error> {
    if value.trim().is_empty() || value.len() > 512 {
        Err(Error::new(
            "IDENTITY",
            path,
            "Expected nonempty identifier of at most 512 bytes",
        ))
    } else {
        Ok(())
    }
}
pub(crate) fn finite(values: &[f64], path: &str) -> Result<(), Error> {
    if values.iter().any(|v| !v.is_finite()) {
        Err(Error::new("NON_FINITE", path, "Components must be finite"))
    } else {
        Ok(())
    }
}
pub(crate) fn positive(values: &[f64], path: &str) -> Result<(), Error> {
    finite(values, path)?;
    if values.iter().any(|v| *v <= 0.0) {
        Err(Error::new(
            "DIMENSIONS",
            path,
            "Dimensions must be positive",
        ))
    } else {
        Ok(())
    }
}

/// Convert an OpenForma mechanical point in Z-up millimeters to OI Y-up meters.
/// This is a rigid basis change, not an asset normalization or CAD import.
pub fn forma_point_to_oi(point_mm: [f64; 3]) -> Result<[f64; 3], Error> {
    finite(&point_mm, "point_mm")?;
    Ok([
        point_mm[0] / 1000.0,
        point_mm[2] / 1000.0,
        -point_mm[1] / 1000.0,
    ])
}

/// Inverse of forma_point_to_oi, rejecting overflow as well as invalid input.
pub fn oi_point_to_forma(point_m: [f64; 3]) -> Result<[f64; 3], Error> {
    finite(&point_m, "point_m")?;
    let point = [
        point_m[0] * 1000.0,
        -point_m[2] * 1000.0,
        point_m[1] * 1000.0,
    ];
    finite(&point, "point_mm")?;
    Ok(point)
}
