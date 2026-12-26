//! Rigid previews and single-extrusion commits. Studio retains the scene.
//! Rust keeps only its collision bounds and clash verdicts between edits.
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

    fn isolated<'a>(&self, nodes: &'a [Node], id: Id) -> Option<&'a Node> {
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
        Some(node)
    }

    pub(super) fn preview(&self, nodes: &[Node], id: Id, x: f64, y: f64) -> Option<Value> {
        let node = self.isolated(nodes, id)?;
        let (_, original) = self.bounds.iter().find(|(key, _)| *key == id)?;
        let delta = [x - node.pose.x, y - node.pose.y, 0.];
        let bounds = original.map(|point| add(point, delta));
        // Leave a margin for floating point differences between translating
        // an existing mesh and placing from scratch. Near the limit or near
        // contact, defer to the normal kernel and its exact clash checks.
        if !self.clear(id, bounds) {
            return None;
        }
        let clashes: Vec<_> = self
            .clashes
            .iter()
            .filter(|(a, b, _)| *a != id && *b != id)
            .collect();
        Some(json!({"id": id, "delta": delta, "bounds": bounds, "clashes": clashes}))
    }

    fn clear(&self, id: Id, bounds: [P; 2]) -> bool {
        !bounds.iter().flatten().any(|v| v.abs() >= 1e6 - EPS)
            && !self.bounds.iter().any(|(other, b)| {
                *other != id
                    && (0..3)
                        .all(|i| bounds[1][i] >= b[0][i] - EPS && b[1][i] >= bounds[0][i] - EPS)
            })
    }

    // An XY move changes neither the sketch nor the extrusion's face count.
    // Rebuild from the original sketch so repeated moves preserve the exact
    // same vertices, volume and edge metadata as reopening the document.
    pub(super) fn rebuild(&mut self, next: &[Node], id: Id) -> R<Option<Value>> {
        let Some(node) = self.isolated(next, id) else {
            return Ok(None);
        };
        let Kind::Extrude { profile, .. } = node.feature else {
            return Ok(None);
        };
        let Some(index) = self.bounds.iter().position(|(key, _)| *key == id) else {
            return Ok(None);
        };
        let sketch = next
            .iter()
            .find(|n| n.id == profile)
            .ok_or("Missing sketch")?;
        let mut scene = build(&[sketch.clone(), node.clone()])?;
        let body = scene.bodies.pop().ok_or("Missing extrusion")?;
        if !self.clear(id, body.bounds) {
            return Ok(None);
        }
        self.bounds[index].1 = body.bounds;
        self.clashes.retain(|(a, b, _)| *a != id && *b != id);
        Ok(Some(json!({"body":body,"clashes":self.clashes})))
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
    fn incremental_moves_match_full_rebuilds_and_history() {
        let mut fast = Design::default();
        let mut full = Design::default();
        let load = json!({"op":"load","nodes":blocks()});
        edit(&mut fast, load.clone(), false);
        edit(&mut full, load, false);
        for (id, x, partial) in [
            (3, 30.125, true),
            (2, 36., false), // overlaps the new position, not the original
            (3, 50., true),  // clears a clash
            (3, 46., false), // touching
            (3, 55.75, true),
        ] {
            let mut cmd = movement(id, x);
            let expected = edit(&mut full, cmd.clone(), false);
            cmd["incremental"] = json!(true);
            let result = edit(&mut fast, cmd, false);
            if partial {
                assert!(result.get("scene").is_none());
                let body = expected["scene"]["bodies"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|b| b["id"] == id)
                    .unwrap();
                assert_eq!(result["patch"]["body"], *body);
                assert_eq!(result["patch"]["clashes"], expected["scene"]["clashes"]);
                for key in ["revision", "undo", "redo", "nodes"] {
                    assert_eq!(result[key], expected[key]);
                }
            } else {
                assert_eq!(result, expected);
            }
        }
        assert_eq!(fast.step().unwrap(), full.step().unwrap());
        for op in ["undo", "redo", "undo"] {
            let cmd = json!({"op":op});
            assert_eq!(
                edit(&mut fast, cmd.clone(), false),
                edit(&mut full, cmd, false)
            );
        }
        let rev = fast.revision;
        let mut cmd = movement(3, 999999.);
        cmd["incremental"] = json!(true);
        assert!(fast.edit(rev, &cmd.to_string(), false).is_err());
        assert_eq!(fast.revision, rev);
        assert_eq!(fast.redo.len(), 1);
        cmd["x"] = json!(70.);
        assert!(fast.edit(rev - 1, &cmd.to_string(), false).is_err());
        let moved = edit(&mut fast, cmd, false);
        assert_eq!(moved["redo"], false);
        let rebuilt = edit(&mut full, movement(3, 70.), false);
        assert_eq!(moved["patch"]["body"], rebuilt["scene"]["bodies"][1]);
        assert!(fast.redo.is_empty());
    }

    #[test]
    fn mates_and_dependent_features_require_the_solver() {
        let mut doc = Design::default();
        let mut nodes = blocks();
        nodes[2]["pose"] = json!({"mate":"stack","parent":2});
        edit(&mut doc, json!({"op":"load","nodes":nodes}), false);
        for id in [2, 3] {
            let mut cmd = movement(id, 7.);
            cmd["incremental"] = json!(true);
            let moved = edit(&mut doc, cmd.clone(), true);
            let mut other = Design::default();
            edit(&mut other, json!({"op":"load","nodes":nodes}), false);
            assert_eq!(edit(&mut other, cmd, false)["scene"], moved["scene"]);
            assert!(moved.get("scene").is_some());
            assert_eq!(moved["scene"]["bodies"][1]["bounds"][0][0], 2.);
        }
        nodes[2] = json!({"id":3,"feature":{"kind":"chamfer","body":2,"distance":1,"corner":1}});
        edit(&mut doc, json!({"op":"load","nodes":nodes}), false);
        let moved = edit(&mut doc, movement(2, 7.), true);
        assert_eq!(moved["scene"]["bodies"][0]["bounds"][0][0], 2.);
    }
}
