//! Import OI astra.scene v1 without flattening source provenance or geometry.
use crate::{AssetReference, Coordinates, Error, Instance, Scene, Transform, SCHEMA_VERSION};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format: String,
    version: u32,
    units: String,
    up_axis: String,
    room: [f64; 3],
    assets: Vec<Asset>,
    instances: Vec<Placement>,
    animation: Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asset {
    id: String,
    name: String,
    source: Source,
    dimensions: [f64; 3],
    project_revision: Option<String>,
}
#[derive(Deserialize)]
struct Source {
    kind: String,
    filename: String,
    digest: String,
    generator: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Placement {
    id: String,
    name: String,
    asset_id: String,
    position: [f64; 3],
    rotation: [f64; 3],
    visible: bool,
    cloud_version_id: Option<String>,
}
/// Import an OI scene, retaining its source archive and authored display timeline.
pub fn import(input: &str, scene_id: &str) -> Result<Scene, Error> {
    let original: Value =
        serde_json::from_str(input).map_err(|e| Error::new("DECODE", "$", &e.to_string()))?;
    if original.get("non_penetration").is_some() || original.get("nonPenetration").is_some() {
        return Err(Error::new(
            "NON_PORTABLE",
            "non_penetration",
            "Use a native scene to preserve physical rules",
        ));
    }
    let manifest: Manifest = serde_json::from_value(original.clone())
        .map_err(|e| Error::new("DECODE", "$", &e.to_string()))?;
    if manifest.format != "astra.scene" || manifest.version != 1 {
        return Err(Error::new("SCHEMA", "$", "Expected astra.scene version 1"));
    }
    if manifest.units != "m" || manifest.up_axis != "Y" {
        return Err(Error::new(
            "FRAME",
            "$",
            "OI import requires meters and Y up",
        ));
    }
    if manifest.room.iter().any(|v| !(1.0..=100.0).contains(v)) {
        return Err(Error::new(
            "DIMENSIONS",
            "room",
            "OI room dimensions must be between 1 and 100 meters",
        ));
    }
    let mut assets = Vec::new();
    for asset in manifest.assets {
        crate::identifier(&asset.name, "assets.name")?;
        crate::identifier(&asset.source.filename, "assets.source.filename")?;
        if !["form", "step", "generated"].contains(&asset.source.kind.as_str())
            || (asset.source.kind == "generated"
                && !matches!(
                    asset.source.generator.as_deref(),
                    Some("form-industries" | "opencad-robot" | "oi-fixture")
                ))
        {
            return Err(Error::new(
                "SOURCE",
                &asset.id,
                "Unsupported OI asset source",
            ));
        }
        assets.push(AssetReference {
            color_rgb: None,
            semantics: None,
            filesystem_version: None,
            manifest_path: None,
            id: asset.id,
            source_digest: asset.source.digest,
            project_revision: asset.project_revision,
            dimensions_xyz_m: asset.dimensions,
        });
    }
    let scene = Scene {
        dependencies: Vec::new(),
        schema_version: SCHEMA_VERSION.into(),
        id: scene_id.into(),
        revision: 0,
        coordinates: Coordinates::default(),
        room_width_depth_height_m: manifest.room,
        assets,
        instances: manifest
            .instances
            .into_iter()
            .map(|i| Instance {
                asset_version: None,
                id: i.id,
                name: i.name,
                asset_id: i.asset_id,
                cloud_version_id: i.cloud_version_id,
                parent_id: None,
                transform: Transform {
                    translation_m: i.position,
                    rotation_xyz_deg: i.rotation,
                },
                visible: i.visible,
            })
            .collect(),
        regions: Vec::new(),
        animation: Some(manifest.animation),
        non_penetration: None,
        source_oi: Some(original),
    };
    scene.validate()?;
    Ok(scene)
}
