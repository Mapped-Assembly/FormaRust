//! Rigid previews and incremental commits. Keep collision information and
//! at most one terminal blend's triangles, never a scene per history entry.
use super::*;

#[derive(Default)]
pub(super) struct Snapshot {
    fillet: Option<Fillet>,
    bounds: Vec<(Id, [P; 2])>,
    clashes: Vec<(Id, Id, f64)>,
}

struct Fillet {
    id: Id,
    triangles: Vec<[P; 3]>,
    send_base: bool,
}

impl Fillet {
    // Use the full build's face order and arithmetic, including validation
    // for triangles that could collapse far from the origin.
    fn measure(&self, delta: P) -> R<([P; 2], f64)> {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut volume = 0.;
        for triangle in &self.triangles {
            let face = triangle.map(|p| add(p, delta));
            if !norm(face_normal(&face)).is_finite() {
                return Err("Invalid or out-of-range face".into());
            }
            for p in face {
                for i in 0..3 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
            }
            volume += face_volume(&face);
        }
        Ok(([lo, hi], volume))
    }
}

impl Snapshot {
    // Capture before placement. Subtracting the initial pose from rounded
    // world coordinates would lose precision on subsequent moves.
    pub(super) fn capture_fillet(&mut self, nodes: &[Node], node: &Node, mesh: &Mesh) {
        if !matches!(node.feature, Kind::Fillet { .. })
            || self.isolated(nodes, node.id).is_none()
            || mesh.iter().any(|f| f.len() != 3)
        {
            return;
        }
        let pose = node.pose;
        let triangles = mesh
            .iter()
            .map(|f| [f[0], f[1], f[2]].map(|p| add(rotate(p, pose), [0., 0., pose.z])))
            .collect();
        self.fillet = Some(Fillet {
            id: node.id,
            triangles,
            send_base: pose.x != 0. || pose.y != 0.,
        });
    }

    pub(super) fn capture(&mut self, scene: &Scene) {
        // Remaining blend targets must be regenerated in their placed frame.
        self.fillet = self.fillet.take().filter(|cache| {
            scene.bodies.iter().any(|b| {
                b.id == cache.id
                    && b.blend_edges.is_empty()
                    && b.blend_refs.is_empty()
                    && b.analytic_volume.is_none()
                    && b.support.is_none()
            })
        });
        self.bounds = scene.bodies.iter().map(|b| (b.id, b.bounds)).collect();
        self.clashes = scene.clashes.clone();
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

    pub(super) fn rebuild(&mut self, next: &[Node], id: Id, rigid: bool) -> R<Option<Value>> {
        let Some(node) = self.isolated(next, id) else {
            return Ok(None);
        };
        let Some(index) = self.bounds.iter().position(|(key, _)| *key == id) else {
            return Ok(None);
        };
        if let Some(cache) = self.fillet.as_ref().filter(|f| rigid && f.id == id) {
            let delta = [node.pose.x, node.pose.y, 0.];
            let (bounds, volume) = cache.measure(delta)?;
            if !self.clear(id, bounds) {
                return Ok(None);
            }
            self.bounds[index].1 = bounds;
            self.clashes.retain(|(a, b, _)| *a != id && *b != id);
            let mut rigid = json!({"id":id,"delta":delta,"volume":volume,"bounds":bounds});
            // A reopened document may already have a nonzero XY pose.
            // Supply its unshifted vertices once, then reuse that GPU buffer.
            if let Some(base) = self.fillet.as_mut().filter(|f| f.send_base) {
                rigid["mesh"] = json!(base.triangles);
                base.send_base = false;
            }
            return Ok(Some(json!({"rigid": rigid, "clashes": self.clashes})));
        }
        let Kind::Extrude { profile, .. } = node.feature else {
            return Ok(None);
        };
        // An XY move changes neither the sketch nor the extrusion's face count.
        // Rebuild from the original sketch so repeated moves preserve the exact
        // same vertices, volume and edge metadata as reopening the document.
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
    fn reopened_dense_fillet_reuses_local_vertices_without_drift() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/blends178/dense-14deg.json");
        let mut design: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let leaf = design["nodes"].as_array_mut().unwrap().last_mut().unwrap();
        let id = leaf["id"].as_u64().unwrap() as Id;
        leaf["pose"] = json!({"x":51.25,"y":-3.5,"z":7.,"yaw":12.});
        let mut doc = Design::default();
        let loaded = edit(
            &mut doc,
            json!({"op":"load","nodes":design["nodes"]}),
            false,
        );
        let mut cmd = movement(id, 19.125);
        cmd["incremental"] = json!(true);
        cmd["rigid"] = json!(true);
        let first = edit(&mut doc, cmd.clone(), false);
        let mesh = &first["patch"]["rigid"]["mesh"];
        assert!(mesh.is_array());
        let mut invalid = cmd.clone();
        invalid["x"] = json!(1_000_000.);
        assert!(doc.edit(2, &invalid.to_string(), false).is_err());
        assert_eq!(doc.revision, 2);
        cmd["x"] = json!(-1.625);
        cmd["y"] = json!(0.375);
        let result = edit(&mut doc, cmd.clone(), false);
        let rigid = &result["patch"]["rigid"];
        assert!(rigid.get("mesh").is_none());
        assert_eq!(rigid["delta"], json!([-1.625, 0.375, 0.]));
        let mut body = loaded["scene"]["bodies"][0].clone();
        body["mesh"] = mesh.clone();
        for face in body["mesh"].as_array_mut().unwrap() {
            for point in face.as_array_mut().unwrap() {
                for i in 0..3 {
                    point[i] =
                        json!(point[i].as_f64().unwrap() + rigid["delta"][i].as_f64().unwrap());
                }
            }
        }
        body["bounds"] = rigid["bounds"].clone();
        body["volume"] = rigid["volume"].clone();
        let fresh = edit(
            &mut Design::default(),
            json!({"op":"load","nodes":result["nodes"]}),
            false,
        );
        assert!(
            body == fresh["scene"]["bodies"][0],
            "placed body differs from reload"
        );
        edit(&mut doc, json!({"op":"load","nodes":blocks()}), false);
        assert!(doc.drag.fillet.is_none());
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
