//! Display-only rigid translations for isolated leaves. The committed scene
//! stays in Studio. Rust keeps only its collision bounds and clash verdicts.
use super::*;

#[derive(Default)]
pub(super) struct Snapshot {
    bounds: Vec<(Id, [P; 2])>,
    clashes: Vec<(Id, Id, f64)>,
}

impl Snapshot {
    pub(super) fn capture(scene: &Scene) -> Self {
        Self {
            bounds: scene.bodies.iter().map(|b| (b.id, b.bounds)).collect(),
            clashes: scene.clashes.clone(),
        }
    }

    pub(super) fn preview(&self, nodes: &[Node], id: Id, x: f64, y: f64) -> Option<Value> {
        let node = nodes.iter().find(|n| n.id == id)?;
        // Only these features use the same mesh for display and placement.
        // A mate, a dependent feature, a finish or an assembly can require
        // additional validation even when the translated bounds are clear.
        if !matches!(node.feature, Kind::Extrude { .. } | Kind::Fillet { .. })
            || !matches!(node.pose.mate, Mate::Free)
            || nodes.iter().any(|n| {
                n.finish.is_some()
                    || matches!(n.feature, Kind::Assembly { .. })
                    || references_body(n, id)
            })
        {
            return None;
        }
        let (_, original) = self.bounds.iter().find(|(key, _)| *key == id)?;
        let delta = [x - node.pose.x, y - node.pose.y, 0.];
        let bounds = original.map(|point| add(point, delta));
        // Leave a margin for floating point differences between translating
        // an existing mesh and placing from scratch. Near the limit or near
        // contact, defer to the normal kernel and its exact clash checks.
        if bounds.iter().flatten().any(|v| v.abs() >= 1e6 - EPS)
            || self.bounds.iter().any(|(other, b)| {
                *other != id
                    && (0..3)
                        .all(|i| bounds[1][i] >= b[0][i] - EPS && b[1][i] >= bounds[0][i] - EPS)
            })
        {
            return None;
        }
        let clashes: Vec<_> = self
            .clashes
            .iter()
            .filter(|(a, b, _)| *a != id && *b != id)
            .collect();
        Some(json!({"id": id, "delta": delta, "bounds": bounds, "clashes": clashes}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(doc: &mut Design, cmd: Value, preview: bool) -> Value {
        let reply = doc.edit(doc.revision, &cmd.to_string(), preview).unwrap();
        serde_json::from_str(&reply).unwrap()
    }

    fn blocks() -> Value {
        json!([
            {"id":1,"feature":{"kind":"rectangle","x":0,"y":0,"width":10,"height":10}},
            {"id":2,"feature":{"kind":"extrude","profile":1,"height":5}},
            {"id":3,"feature":{"kind":"extrude","profile":1,"height":5},"pose":{"x":20}}
        ])
    }

    fn movement(id: Id, x: f64) -> Value {
        json!({"op":"move","id":id,"x":x,"y":0})
    }

    #[test]
    fn compare_translation_and_clashes_across_history() {
        let mut doc = Design::default();
        let load = json!({"op":"load","nodes":blocks()});
        edit(&mut doc, load.clone(), false);
        let isolated = movement(3, 30.);
        let preview = edit(&mut doc, isolated.clone(), true);
        assert_eq!(preview["translation"]["delta"], json!([10., 0., 0.]));
        assert!(preview.get("scene").is_none());
        assert_eq!(doc.revision, 1);
        let rebuilt = edit(&mut doc, isolated.clone(), false);
        assert_eq!(
            rebuilt["scene"]["bodies"][1]["bounds"],
            preview["translation"]["bounds"]
        );
        assert!(doc.edit(1, &isolated.to_string(), true).is_err());
        let crossing = movement(3, 5.);
        let contact = edit(&mut doc, crossing.clone(), true);
        assert_eq!(contact["scene"]["clashes"].as_array().unwrap().len(), 1);
        assert_eq!(edit(&mut doc, crossing, false)["scene"], contact["scene"]);
        let clear = edit(&mut doc, isolated.clone(), true);
        assert_eq!(clear["translation"]["clashes"], json!([]));
        assert_eq!(clear["translation"]["delta"][0], 25.);
        edit(&mut doc, json!({"op":"undo"}), false);
        assert_eq!(
            edit(&mut doc, isolated.clone(), true)["translation"]["delta"][0],
            0.
        );
        edit(&mut doc, json!({"op":"redo"}), false);
        assert_eq!(
            edit(&mut doc, isolated.clone(), true),
            json!({"revision":doc.revision,"translation":clear["translation"]})
        );
        edit(&mut doc, load, false);
        assert!(doc
            .edit(doc.revision, &movement(3, 999999.).to_string(), true)
            .is_err());
        assert_eq!(
            edit(&mut doc, isolated, true)["translation"],
            preview["translation"]
        );
    }

    #[test]
    fn mates_and_dependent_features_require_the_solver() {
        let mut doc = Design::default();
        let mut nodes = blocks();
        nodes[2]["pose"] = json!({"mate":"stack","parent":2});
        edit(&mut doc, json!({"op":"load","nodes":nodes}), false);
        for id in [2, 3] {
            let moved = edit(&mut doc, movement(id, 7.), true);
            assert!(moved.get("scene").is_some());
            assert_eq!(moved["scene"]["bodies"][1]["bounds"][0][0], 2.);
        }
        nodes[2] = json!({"id":3,"feature":{"kind":"chamfer","body":2,"distance":1,"corner":1}});
        edit(&mut doc, json!({"op":"load","nodes":nodes}), false);
        let moved = edit(&mut doc, movement(2, 7.), true);
        assert_eq!(moved["scene"]["bodies"][0]["bounds"][0][0], 2.);
    }
}
