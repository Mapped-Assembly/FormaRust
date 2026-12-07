//! Versioned asset publication, independent of authoring and filesystem verification.
use crate::{jobs::AssetVersion, AssetReference, Error, Instance, Scene};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Explicit insertion or selected-instance replacement; never replace by asset identity alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Placement {
    /// Insert a fully specified instance whose pin matches the result.
    Insert {
        /// Caller-owned identity and placement.
        instance: Instance,
    },
    /// Replace a specific set of instances from an explicit base version.
    Replace {
        /// Nonempty, unique selected instance IDs.
        instance_ids: Vec<String>,
        /// Expected old pin, also used for deliberate reverts.
        base: AssetVersion,
    },
}

/// Reconcile explicit semantic evidence and block unsupported runtime/attachment changes.
pub fn check_dependencies(before: &Scene, after: &mut Scene) -> Result<(), Error> {
    crate::dependencies::reconcile(before, after)
}

/// Prepare a new revision without mutating the input. The host MUST validate artifact bytes
/// and supply its dependency gate before committing this candidate.
pub fn prepare(
    scene: &Scene,
    expected_revision: u64,
    asset: AssetReference,
    placement: &Placement,
    precommit: impl FnOnce(&Scene, &mut Scene) -> Result<(), Error>,
) -> Result<Scene, Error> {
    scene.validate()?;
    if expected_revision != scene.revision {
        return Err(Error::new(
            "REVISION_CONFLICT",
            "expected_scene_revision",
            "Refresh and deliberately reapply the authored result",
        ));
    }
    let version = asset.filesystem_version.ok_or_else(|| {
        Error::new(
            "IDENTITY",
            "asset",
            "Publication requires an explicit version",
        )
    })?;
    let mut candidate = scene.clone();
    candidate.schema_version = if scene.schema_version == "0.4.0" {
        "0.4.0"
    } else if scene.schema_version == "0.3.0" || asset.semantics.is_some() {
        "0.3.0"
    } else {
        "0.2.0"
    }
    .into();
    if let Some(existing) = candidate
        .assets
        .iter()
        .find(|a| a.id == asset.id && a.filesystem_version == Some(version))
    {
        if existing != &asset {
            return Err(Error::new(
                "ASSET_IMMUTABLE",
                "asset",
                "Registered version differs from this result",
            ));
        }
    } else {
        candidate.assets.push(asset.clone());
    }
    match placement {
        Placement::Insert { instance } => {
            if instance.asset_id != asset.id
                || instance.asset_version != Some(version)
                || instance.cloud_version_id.is_some()
            {
                return Err(Error::new(
                    "IDENTITY",
                    "instance",
                    "Inserted pin must exactly match the authored asset",
                ));
            }
            candidate.instances.push(instance.clone());
        }
        Placement::Replace { instance_ids, base } => {
            let unique: HashSet<_> = instance_ids.iter().collect();
            if unique.is_empty() || unique.len() != instance_ids.len() || base.asset_id != asset.id
            {
                return Err(Error::new(
                    "SCOPE",
                    "instance_ids",
                    "Select unique instances of the same asset",
                ));
            }
            for id in instance_ids {
                let instance = candidate
                    .instances
                    .iter_mut()
                    .find(|i| &i.id == id)
                    .ok_or_else(|| Error::new("REFERENCE", id, "Unknown selected instance"))?;
                if instance.asset_id != base.asset_id
                    || instance.asset_version != Some(base.version)
                {
                    return Err(Error::new(
                        "BASE_CONFLICT",
                        id,
                        "Instance is no longer pinned to the expected base",
                    ));
                }
                instance.asset_version = Some(version);
            }
        }
    }
    candidate.revision = scene
        .revision
        .checked_add(1)
        .ok_or_else(|| Error::new("REVISION_OVERFLOW", "revision", "Revision exhausted"))?;
    precommit(scene, &mut candidate)?;
    candidate.validate()?;
    for i in &candidate.instances {
        candidate.world_point(&i.id, [0.0; 3])?;
    }
    for r in &candidate.regions {
        candidate.region_world_corners(&r.id)?;
    }
    Ok(candidate)
}
