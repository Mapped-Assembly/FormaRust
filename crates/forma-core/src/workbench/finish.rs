//! Versioned appearance data. Geometry edits remain explicit CAD features.
mod anchor;
mod material;
use super::{Kind, Node, Scene, R};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Recipe {
    version: u8,
    seed: u32,
    layers: Vec<Layer>,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Target {
    Part,
    StartCap,
    EndCap,
    Sheet,
    Cylinder,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Effect {
    Polished,
    Polymer,
    Rubber,
    Brush,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    id: String,
    target: Target,
    effect: Effect,
    pitch_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin_uv: Option<[f64; 2]>,
    angle_deg: f64,
    roughness: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mask: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    coating: Option<material::Coating>,
}

pub(super) fn validate(nodes: &[Node]) -> R<()> {
    let mut count = 0;
    for node in nodes {
        let Some(recipe) = &node.finish else { continue };
        if recipe.version != 1 {
            return Err("Unsupported finish version".into());
        }
        count += recipe.layers.len();
        if !(1..=32).contains(&recipe.layers.len()) || count > 256 {
            return Err("Expected 1–32 finish layers per owner and at most 256 per design".into());
        }
        let mut seen = BTreeMap::new();
        for layer in &recipe.layers {
            if !(1..=64).contains(&layer.id.len())
                || !layer
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            {
                return Err("Invalid finish layer ID".into());
            }
            if let Some(c) = &layer.coating {
                c.validate()?;
            }
            let valid = match layer.target {
                Target::Cylinder | Target::StartCap | Target::EndCap => {
                    matches!(node.feature, Kind::Extrude { .. })
                }
                Target::Sheet => matches!(node.feature, Kind::Surface { .. }),
                Target::Part => !matches!(node.feature, Kind::Surface { .. }),
            };
            if !valid {
                return Err(format!("Unknown finish face on feature {}", node.id));
            }
            if !(0.001..=1e6).contains(&layer.pitch_mm)
                || !(-360.0..=360.0).contains(&layer.angle_deg)
                || !(0.0..=1.0).contains(&layer.roughness)
            {
                return Err("Invalid finish pitch, orientation or roughness".into());
            }
            // A mask reads a preceding layer on the same support. This also excludes cycles.
            if let Some(mask) = &layer.mask {
                if seen.get(mask) != Some(&layer.target) {
                    return Err("Mask needs an earlier layer on this target".into());
                }
            }
            if seen.insert(&layer.id, layer.target).is_some() {
                return Err("Duplicate finish layer ID".into());
            }
        }
    }
    Ok(())
}

// Only a unique, direct detail preserves the extrusion chart. Never guess a
// descendant from mesh order or transfer a recipe through an unrelated cut.
fn successor(nodes: &[Node], owner: u32) -> R<Option<&Node>> {
    let mut candidates = nodes
        .iter()
        .filter(|n| matches!(n.feature,Kind::Detail{body,..} if body==owner));
    let detail = candidates.next();
    if candidates.next().is_some() {
        return Err("Unresolved finish target: multiple detail outputs".into());
    }
    if let Some(n) = detail {
        let p = n.pose;
        if n.finish.is_some()
            || p.parent != 0
            || !matches!(p.mate, super::Mate::Free)
            || [p.x, p.y, p.z, p.yaw, p.pitch, p.roll]
                .iter()
                .any(|x| *x != 0.)
        {
            return Err("Unresolved finish target: conflicting recipe or moved detail".into());
        }
    }
    Ok(detail)
}

pub(super) fn check_owners(nodes: &[Node], scene: &Scene) -> R<()> {
    for n in nodes {
        let Some(recipe) = &n.finish else { continue };
        let live = successor(nodes, n.id)?.unwrap_or(n);
        if !matches!(n.feature, Kind::Surface { .. })
            && !scene.bodies.iter().any(|b| b.id == live.id)
        {
            return Err(format!(
                "Unresolved finish target {}: removed or split support. Clear the finish and select one output face.",
                n.id
            ));
        }
        for layer in &recipe.layers {
            if layer.origin_uv.is_some() || layer.target == Target::Cylinder {
                anchor::validate(nodes, n, layer)?;
            }
        }
    }
    Ok(())
}

impl super::Design {
    /// Stable phase in turns for a brush layer, independent of array position and tessellation.
    pub fn finish_phase(&self, owner: u32, layer_id: &str) -> R<f64> {
        let recipe = self
            .nodes
            .iter()
            .find(|n| n.id == owner)
            .and_then(|n| n.finish.as_ref())
            .ok_or("Missing finish")?;
        if !recipe.layers.iter().any(|l| l.id == layer_id) {
            return Err("Missing finish layer".into());
        }
        let stream = recipe
            .seed
            .to_le_bytes()
            .into_iter()
            .chain(layer_id.bytes());
        let bits = stream.fold(2166136261u32, |acc, b| {
            (acc ^ u32::from(b)).wrapping_mul(16777619)
        });
        Ok(f64::from(bits) / 4294967296.0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Design;
    use serde_json::{json, Value};
    const LOAD: &str = include_str!("../../../../fixtures/surface-recipes/brush.json");

    fn read(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }

    #[test]
    fn finish_history_and_geometry() {
        let mut doc = Design::default();
        let first = read(&doc.edit(0, LOAD, false).unwrap());
        let phase = doc.finish_phase(2, "grain").unwrap();
        assert_eq!(phase, 0.9431704373564571);
        let mut recipe = first["nodes"][1]["finish"].clone();
        recipe["layers"][1]["angle_deg"] = json!(15.0);
        let edit = json!({"op":"finish","id":2,"recipe":recipe}).to_string();
        let candidate = read(&doc.edit(1, &edit, true).unwrap());
        assert_eq!(candidate["revision"], 1);
        let edited = read(&doc.edit(1, &edit, false).unwrap());
        assert_eq!(edited["nodes"], candidate["nodes"]);
        assert_eq!(phase, doc.finish_phase(2, "grain").unwrap());
        assert_eq!(
            read(&doc.edit(2, r#"{"op":"undo"}"#, false).unwrap())["nodes"],
            first["nodes"]
        );
        assert_eq!(
            read(&doc.edit(3, r#"{"op":"redo"}"#, false).unwrap())["nodes"],
            edited["nodes"]
        );
        let saved = json!({"op":"load","nodes":edited["nodes"]});
        let mut reopened = Design::default();
        assert_eq!(
            read(&reopened.edit(0, &saved.to_string(), false).unwrap())["nodes"],
            edited["nodes"]
        );
        let bare = read(
            &reopened
                .edit(1, r#"{"op":"clear_finish","id":2}"#, false)
                .unwrap(),
        );
        assert!(bare["nodes"][1].get("finish").is_none());
        assert_eq!(bare["scene"], first["scene"]);
        assert_eq!(doc.step().unwrap(), reopened.step().unwrap());
    }

    #[test]
    fn invalid_finishes_are_atomic() {
        let mut doc = Design::default();
        doc.edit(0, LOAD, false).unwrap();
        let phase = doc.finish_phase(2, "grain").unwrap();
        let fixture = read(LOAD);
        let good = &fixture["nodes"][1]["finish"];
        let first = &good["layers"][0];
        for (path, bad) in [
            ("/version", json!(2)),
            ("/layers/0/mask", json!("glaze")),
            ("/layers/0/target", json!("sheet")),
            ("/layers/1/id", json!("grain")),
            ("/layers/0/effect", json!("cut")),
            ("/layers/0/pitch_mm", json!(0)),
            ("/layers/1/mask", json!("absent")),
            ("/layers/0/roughness", json!(2)),
            (
                "/layers",
                json!((0..33)
                    .map(|i| {
                        let mut l = first.clone();
                        l["id"] = json!(format!("id{i}"));
                        l
                    })
                    .collect::<Vec<_>>()),
            ),
        ] {
            let mut recipe = good.clone();
            if path == "/layers/0/mask" {
                recipe["layers"][0]["mask"] = bad
            } else {
                *recipe.pointer_mut(path).unwrap() = bad
            }
            assert!(
                doc.edit(
                    1,
                    &json!({"op":"finish","id":2,"recipe":recipe}).to_string(),
                    false
                )
                .is_err(),
                "{path}"
            );
        }
        let mut sketch = good.clone();
        for l in sketch["layers"].as_array_mut().unwrap() {
            l["target"] = json!("part")
        }
        for id in [1, 999] {
            assert!(doc
                .edit(
                    1,
                    &json!({"op":"finish","id":id,"recipe":sketch}).to_string(),
                    false
                )
                .is_err());
        }
        assert!(doc.edit(1, &LOAD.replace("0.42", "1e999"), false).is_err());
        assert_eq!(phase, doc.finish_phase(2, "grain").unwrap());
        assert_eq!(
            read(&doc.edit(1, r#"{"op":"undo"}"#, false).unwrap())["nodes"],
            json!([])
        );
    }
}
