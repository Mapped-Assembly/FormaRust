//! Bench-test one published aluminum solid in a contact-free linear spring fixture.
use super::{engine_version, ffi, Engine, Vfs};
use crate::http::{artifacts, native};
use forma_core::{
    jobs::{AssetResult, AssetVersion},
    workbench::{solid_asset, Design},
    Scene,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

/// Resolve the instance's immutable pin. Never substitute the newest version on disk.
pub fn simulate(root: &Path, scene: &Scene, id: &str) -> Result<Value, Box<dyn std::error::Error>> {
    let instance = scene
        .instances
        .iter()
        .find(|i| i.id == id)
        .ok_or("Unknown instance")?;
    let version = instance
        .asset_version
        .ok_or("Expected a pinned asset version")?;
    let asset = scene
        .assets
        .iter()
        .find(|a| a.id == instance.asset_id && a.filesystem_version == Some(version))
        .ok_or("Asset version is not registered")?;
    let pin = AssetResult {
        asset: AssetVersion {
            asset_id: asset.id.clone(),
            version,
        },
        manifest_path: asset.manifest_path.clone().ok_or("Missing manifest path")?,
        source_digest: asset.source_digest.clone(),
    };
    let mut files = BTreeMap::new();
    let (_, manifest) = artifacts::verify_read(root, &pin, |name, data| {
        files.insert(name.to_owned(), data);
    })?;
    if manifest["schema_id"] != native::SCHEMA || manifest["material"] != "aluminum" {
        return Err("Expected a native aluminum solid".into());
    }
    let spec = &files["specification.json"];
    let tree = &files["model.tree.json"];
    let step = &files["model.step"];
    let preview = &files["model.stl"];
    let solid = solid_asset::author(spec)?;
    let geometry = &solid.receipt["geometry"];
    if serde_json::from_slice::<Value>(spec)?["material"] != manifest["material"]
        || geometry["solid_count"] != 1
        || solid.tree.as_bytes() != tree
        || solid.stl != *preview
        || solid.step.as_bytes() != step
    {
        return Err("Published files disagree with the single-solid declaration".into());
    }
    let mut design = Design::default();
    design.edit(0, std::str::from_utf8(tree)?, false)?;
    if design.step()?.as_bytes() != step {
        return Err("Reopened tree does not reproduce the pinned STEP".into());
    }
    let volume = geometry["volume_mm3"]
        .as_f64()
        .ok_or("Missing analytic volume")?;
    let declared = manifest["geometry"]["volume_mm3"]
        .as_f64()
        .ok_or("Missing published volume")?;
    if (volume - declared).abs() > 1e-6 {
        return Err("Published volume differs from the solid".into());
    }
    // The mesh supplies shape only. This fixture has no contacts or free rotations.
    let mass = volume * 2700e-9;
    let xml = format!(
        r#"<mujoco><option timestep="0.001" integrator="RK4" gravity="0 0 0"/>
        <asset><mesh name="part" file="part.stl" scale=".001 .001 .001"/></asset>
        <worldbody><body><joint type="slide" axis="1 0 0" stiffness="10" springref=".01"/>
        <geom type="mesh" mesh="part" mass="{mass}" contype="0" conaffinity="0"/>
        </body></worldbody></mujoco>"#
    );
    let mut vfs = Vfs::new();
    vfs.add("model.xml", xml.as_bytes())?;
    vfs.add("part.stl", preview)?;
    let engine = Engine::from_vfs(&vfs)?;
    let mut samples = Vec::new();
    // SAFETY: Engine owns both allocations. Check the generated model's dimensions
    // before indexing the moving body, position and velocity arrays.
    unsafe {
        let m = &*engine.model;
        if m.nbody != 2 || m.nq != 1 || m.nv != 1 || (*m.body_mass.add(1) - mass).abs() > 1e-12 {
            return Err("Unexpected compiled slide or body mass".into());
        }
        for tick in [50, 100, 150, 200] {
            for _ in 0..50 {
                ffi::mj_step(engine.model, engine.data);
            }
            let data = &*engine.data;
            samples.push(json!({"tick":tick, "position_mm": *data.qpos * 1000.,
                               "velocity_mm_s": *data.qvel * 1000.}));
        }
    }
    Ok(
        json!({"fixture":"forma.asset-slide/1","engine":engine_version(),
        "instance_id":id,"pin":pin,"step_sha256":format!("{:x}",Sha256::digest(step)),
        "material":manifest["material"],"volume_mm3":volume,"density_kg_m3":2700,
        "mass_kg":mass,"spring_n_m":10,"rest_mm":10,"timestep_s":0.001,"samples":samples}),
    )
}
