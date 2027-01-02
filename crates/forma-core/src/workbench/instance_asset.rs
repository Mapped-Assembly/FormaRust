//! Prepare a scoped CAD publication for a stopped position-controlled workcell.
//! The host owns storage and must explicitly bind a fresh simulation afterwards.
use super::{build, solid_asset::binary_stl, Design, Kind};
use crate::{
    edit::Editor,
    jobs::AssetVersion,
    non_penetration::{Feature, Frame, Geometry, Selector, Surface, Units},
    publication::{self, Placement},
    AssetReference, Error, Scene, Transform,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    instance_id: String,
    surface_id: String,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Compile {
        asset_id: String,
        design: String,
        binding: Option<Binding>,
    },
    Replace {
        scene: Box<Scene>,
        expected_revision: u64,
        instance_id: String,
        base: AssetVersion,
        design: String,
        node: Value,
    },
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn load(text: &str) -> Result<Design, String> {
    let source: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if source["version"] != 1 || source["motion"] != "inspection" {
        return Err("Expected an inspection design v1".into());
    }
    let mut design = Design::default();
    design.edit(
        0,
        &json!({"op":"load","nodes":source["nodes"]}).to_string(),
        false,
    )?;
    Ok(design)
}

struct Plate {
    asset: AssetReference,
    feature: Feature,
    output: Value,
}

impl Plate {
    fn surface(&self, instance: &str, id: &str) -> Surface {
        Surface {
            id: id.into(),
            instance_id: instance.into(),
            asset_id: self.asset.id.clone(),
            asset_version: self.asset.filesystem_version,
            cloud_version_id: None,
            source_digest: self.asset.source_digest.clone(),
            units: Units::Millimetres,
            frame: Frame::CadZUp,
            local_frame: Transform::default(),
            geometry: Geometry::Solid {},
            features: vec![self.feature.clone()],
        }
    }

    fn rebind(&self, scene: &mut Scene, instance: &str, prior: &Self) -> Result<(), Error> {
        let Some(policy) = &mut scene.non_penetration else {
            return Ok(());
        };
        for s in policy
            .surfaces
            .iter_mut()
            .filter(|s| s.instance_id == instance)
        {
            // Never promote a proxy, transformed attachment or custom feature map.
            if *s != prior.surface(instance, &s.id) || self.feature.id != prior.feature.id {
                return Err(Error::new(
                    "NON_PENETRATION_STALE",
                    &s.id,
                    "Expected the complete original Workbench solid in its CAD frame",
                ));
            }
            *s = self.surface(instance, &s.id);
            let revision = s.revision();
            for rule in &mut policy.rules {
                for selector in [&mut rule.a, &mut rule.b] {
                    if selector.surface_id == s.id {
                        selector.revision.clone_from(&revision);
                    }
                }
            }
        }
        Ok(())
    }
}

fn compile(id: String, version: u64, design: &Design) -> Result<Plate, String> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err("Expected a portable asset ID".into());
    }
    let [profile, solid] = design.nodes.as_slice() else {
        return Err("Expected one extruded plate".into());
    };
    if !matches!(profile.feature, Kind::Rectangle { .. })
        || !matches!(solid.feature,Kind::Extrude{profile:id,..} if id==profile.id)
    {
        return Err("Only rectangular extrusions are supported".into());
    }
    let rebuilt = build(&design.nodes)?;
    let [body] = rebuilt.bodies.as_slice() else {
        return Err("Expected one solid".into());
    };
    let [lo, hi] = body.bounds;
    if (0..3).any(|i| (lo[i] + hi[i]).abs() > 1e-8) {
        return Err("Expected a plate centred on its joint".into());
    }
    let size = super::sub(hi, lo);
    if (size.iter().product::<f64>() - body.volume).abs() > 1e-8 * body.volume {
        return Err("Expected axis-aligned stock".into());
    }
    let doc = json!({"version":1,"motion":"inspection","nodes":design.nodes}).to_string();
    let mesh = binary_stl(&body.mesh)?;
    let reference = AssetReference {
        manifest_path: Some(format!("assets/{id}/v{version}/manifest.json")),
        id,
        filesystem_version: Some(version),
        source_digest: digest(doc.as_bytes()),
        dimensions_xyz_m: [size[0] * 0.001, size[2] * 0.001, size[1] * 0.001],
        color_rgb: None,
        semantics: None,
        project_revision: None,
    };
    let result = json!({"asset":reference,"design":doc,"stl":mesh,"stl_sha256":digest(&mesh),
        "volume_mm3":body.volume,"step":design.step()?});
    // Use the kernel's full precision vertices and the same convex face fans
    // as binary_stl, before the preview rounds them to f32.
    let feature = Feature {
        id: solid.id.to_string(),
        triangles: body
            .mesh
            .iter()
            .flat_map(|face| {
                face[1..]
                    .windows(2)
                    .map(move |edge| [face[0], edge[0], edge[1]])
            })
            .collect(),
    };
    Ok(Plate {
        asset: reference,
        feature,
        output: result,
    })
}

/// Compile an editable plate or prepare its next immutable version for one instance.
/// Replacing an older pin branches from its exact source. Allocate above all
/// registered filesystem versions of this asset, including unplaced versions.
/// With an optional `binding` containing `instance_id` and `surface_id`, compile
/// returns a full-precision `surface` and its pinned `selector`. Replacement
/// rebinds this exact solid only and rechecks the candidate before returning.
/// The returned scene is a candidate only. No runtime guard is ever detached here.
pub fn prepare(input: &str) -> Result<String, String> {
    if input.len() > 1_048_576 {
        return Err("Instance edit too large".into());
    }
    let request: Request = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let value = match request {
        Request::Compile {
            asset_id,
            design,
            binding,
        } => {
            let mut plate = compile(asset_id, 1, &load(&design)?)?;
            if let Some(binding) = binding {
                crate::identifier(&binding.instance_id, "binding.instance_id")
                    .map_err(|e| e.to_string())?;
                crate::identifier(&binding.surface_id, "binding.surface_id")
                    .map_err(|e| e.to_string())?;
                let surface = plate.surface(&binding.instance_id, &binding.surface_id);
                let selector = Selector {
                    surface_id: binding.surface_id,
                    revision: surface.revision(),
                };
                plate.output["surface"] = json!(surface);
                plate.output["selector"] = json!(selector);
            }
            plate.output
        }
        Request::Replace {
            scene,
            expected_revision,
            instance_id,
            base,
            design,
            node,
        } => {
            let editor = Editor::new(*scene).map_err(|e| e.to_string())?;
            let mut doc = load(&design)?;
            let prior = compile(base.asset_id.clone(), base.version, &doc)?;
            if !editor.scene().assets.contains(&prior.asset)
                || prior.asset.source_digest != digest(design.as_bytes())
            {
                return Err("CAD source does not match the base pin".into());
            }
            doc.edit(1, &json!({"op":"replace","node":node}).to_string(), false)?;
            let version = editor
                .scene()
                .assets
                .iter()
                .filter(|asset| asset.id == base.asset_id)
                .filter_map(|asset| asset.filesystem_version)
                .fold(base.version, u64::max)
                .checked_add(1)
                .ok_or("Version overflow")?;
            let mut plate = compile(base.asset_id.clone(), version, &doc)?;
            if plate.asset.source_digest == prior.asset.source_digest {
                return Err("Unchanged CAD source".into());
            }
            let placement = Placement::Replace {
                instance_ids: vec![instance_id.clone()],
                base,
            };
            let next = publication::prepare(
                editor.scene(),
                expected_revision,
                plate.asset.clone(),
                &placement,
                |before, candidate| {
                    publication::check_dependencies(before, candidate)?;
                    plate.rebind(candidate, &instance_id, &prior)
                },
            )
            .map_err(|e| e.to_string())?;
            let committed = editor
                .publication_checkpoint(next)
                .map_err(|e| e.to_string())?;
            plate.output["scene"] = json!(committed.scene());
            plate.output
        }
    };
    Ok(value.to_string())
}
