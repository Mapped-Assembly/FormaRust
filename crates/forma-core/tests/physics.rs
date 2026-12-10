use forma_core::physics::{prepare, verify_asset};

#[test]
fn rewriting_verified_files_preserves_implicit_asset_identity() {
    let config = serde_json::json!({"model":"model.xml","artifacts":[{"path":"meshes/jaw.stl"}]});
    let prepared = prepare(&config, r#"<mujoco><compiler meshdir="meshes"/><asset><mesh file="jaw.stl"/></asset><worldbody><geom type="mesh" mesh="jaw"/></worldbody></mujoco>"#).unwrap();
    let root = xmltree::Element::parse(prepared.xml.as_bytes()).unwrap();
    let mesh = root.get_child("asset").unwrap().get_child("mesh").unwrap();
    assert_eq!(mesh.attributes["name"], "jaw");
    assert_eq!(mesh.attributes["file"], "asset_0.stl");
}
use serde_json::json;
use sha2::{Digest, Sha256};

#[test]
fn dependencies_are_pinned_and_resolved_without_changing_dimensions() {
    let config = json!({"model":"models/cell.xml","artifacts":[{"path":"models/meshes/arm.stl"}]});
    let model = prepare(&config, r#"<mujoco><compiler meshdir="meshes"/><asset><mesh name="arm" file="arm.stl" scale="1 2 3"/></asset><worldbody><geom type="box" size=".1 .2 .3"/></worldbody></mujoco>"#).unwrap();
    assert_eq!(model.assets["asset_0.stl"], "models/meshes/arm.stl");
    assert!(model.xml.contains("scale=\"1 2 3\""));
    assert!(model.xml.contains("size=\".1 .2 .3\""));
    assert!(!model.xml.contains("meshdir"));
    for xml in [
        r#"<mujoco><include file="other.xml"/></mujoco>"#,
        r#"<mujoco><asset><mesh file="../../escape.stl"/></asset></mujoco>"#,
        r#"<mujoco><asset><mesh file="missing.stl"/></asset></mujoco>"#,
    ] {
        assert!(prepare(&config, xml).is_err());
    }
}

#[test]
fn changed_bytes_and_escaping_paths_fail_before_engine_load() {
    let hash = format!("{:x}", Sha256::digest(b"original"));
    assert!(verify_asset("model.xml", b"original", &hash).is_ok());
    assert!(verify_asset("model.xml", b"altered", &hash).is_err());
    for name in ["../model.xml", "/model.xml", "folder\\model.xml", "a//b"] {
        assert!(verify_asset(name, b"original", &hash).is_err());
    }
}
