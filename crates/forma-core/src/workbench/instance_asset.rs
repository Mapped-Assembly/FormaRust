//! Prepare a scoped CAD publication for a stopped position-controlled workcell.
//! The host owns storage and must explicitly bind a fresh simulation afterwards.
use super::{build, solid_asset::binary_stl, Design, Kind};
use crate::{
    edit::Editor,
    jobs::AssetVersion,
    publication::{self, Placement},
    AssetReference, Scene,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Compile {
        asset_id: String,
        design: String,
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

fn compile(id: String, version: u64, design: &Design) -> Result<(AssetReference, Value), String> {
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
    Ok((reference, result))
}

/// Compile an editable plate or prepare its next immutable version for one instance.
/// The returned scene is a candidate only. No runtime guard is ever detached here.
pub fn prepare(input: &str) -> Result<String, String> {
    if input.len() > 1_048_576 {
        return Err("Instance edit too large".into());
    }
    let request: Request = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let value = match request {
        Request::Compile { asset_id, design } => compile(asset_id, 1, &load(&design)?)?.1,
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
            let (prior, _) = compile(base.asset_id.clone(), base.version, &doc)?;
            if !editor.scene().assets.contains(&prior)
                || prior.source_digest != digest(design.as_bytes())
            {
                return Err("CAD source does not match the base pin".into());
            }
            doc.edit(1, &json!({"op":"replace","node":node}).to_string(), false)?;
            let version = base.version.checked_add(1).ok_or("Version overflow")?;
            let (asset, mut output) = compile(base.asset_id.clone(), version, &doc)?;
            if asset.source_digest == prior.source_digest {
                return Err("Unchanged CAD source".into());
            }
            let placement = Placement::Replace {
                instance_ids: vec![instance_id],
                base,
            };
            let next = publication::prepare(
                editor.scene(),
                expected_revision,
                asset,
                &placement,
                publication::check_dependencies,
            )
            .map_err(|e| e.to_string())?;
            let committed = editor
                .publication_checkpoint(next)
                .map_err(|e| e.to_string())?;
            output["scene"] = json!(committed.scene());
            output
        }
    };
    Ok(value.to_string())
}
