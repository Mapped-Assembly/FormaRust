//! Emit shared, oriented STEP edges directly from the analytic section graph.
use super::*;
use crate::workbench::kernel::{cap_groups, Edge, Solid as Shape};
use std::collections::BTreeSet;
type Key = [i64; 3];
fn key(p: Point) -> Key {
    p.map(|x| (x * 1e7).round() as i64)
}
struct Shell<'a> {
    file: &'a mut File,
    shape: &'a Shape,
    vertices: BTreeMap<Key, String>,
    edges: BTreeMap<(Key, Key, Key), (String, bool, usize)>,
    adj: Vec<Vec<usize>>,
    faces: Vec<String>,
}
impl Shell<'_> {
    fn vertex(&mut self, p: Point) -> String {
        let k = key(p);
        if let Some(id) = self.vertices.get(&k) {
            return id.clone();
        }
        let p = self.file.point(self.shape.world(p));
        let id = self.file.add(format!("VERTEX_POINT('',{p})"));
        self.vertices.insert(k, id.clone());
        id
    }
    fn curve(
        &mut self,
        a: Point,
        b: Point,
        arc: Option<(Point, bool, Point)>,
    ) -> Result<(String, bool), String> {
        let (u, v) = (key(a), key(b));
        if u == v {
            return Err("Collapsed STEP edge".into());
        }
        let k = (
            u.min(v),
            u.max(v),
            arc.map(|v| key(v.2)).unwrap_or([i64::MIN; 3]),
        );
        let index = self.faces.len();
        if let Some((id, dir, first)) = self.edges.get_mut(&k) {
            if *first == usize::MAX || *dir == (u < v) || *first == index {
                return Err("Invalid analytic edge incidence".into());
            }
            self.adj[*first].push(index);
            self.adj[index].push(*first);
            *first = usize::MAX;
            return Ok((id.clone(), false));
        }
        let (va, vb) = (self.vertex(a), self.vertex(b));
        let x = self.shape.world(a);
        let curve = if let Some((center, ccw, _)) = arc {
            let c = self.shape.world(center);
            let d = sub(x, c);
            let axis = self.shape.axes[2].map(|v| if ccw { v } else { -v });
            let frame = self.file.frame(c, axis, d);
            let r = d[0].hypot(d[1]).hypot(d[2]);
            self.file.add(format!("CIRCLE('',{frame},{r:.16E})"))
        } else {
            let origin = self.file.point(x);
            let dir = self.file.unit_direction(sub(self.shape.world(b), x));
            let vector = self.file.add(format!("VECTOR('',{dir},1.)"));
            self.file.add(format!("LINE('',{origin},{vector})"))
        };
        let edge = self
            .file
            .add(format!("EDGE_CURVE('',{va},{vb},{curve},.T.)"));
        self.edges.insert(k, (edge.clone(), u < v, index));
        Ok((edge, true))
    }
    fn rim(&mut self, e: Edge, z: f64) -> Result<(String, bool), String> {
        let at = |[x, y, _]: Point| [x, y, z];
        self.curve(
            at(e.a),
            at(e.b),
            e.center.map(|c| (at(c), e.ccw, at(e.at(0.5)))),
        )
    }
    fn bound(&mut self, edges: &[(String, bool)], outer: bool) -> String {
        self.file.bound(
            &edges
                .iter()
                .map(|(s, d)| (s.as_str(), *d))
                .collect::<Vec<_>>(),
            outer,
            false,
        )
    }
    fn face(&mut self, bounds: Vec<String>, surface: String, forward: bool) {
        let sense = if forward { "T" } else { "F" };
        self.faces.push(self.file.add(format!(
            "ADVANCED_FACE('',({}),{surface},.{sense}.)",
            bounds.join(",")
        )))
    }
}
pub(super) fn emit(file: &mut File, shape: &Shape, id: u32) -> Result<Vec<String>, String> {
    let (layers, caps) = shape.boundary()?;
    // frame() normally specializes axis-aligned stock. The identity placement
    // selects full unit-vector normalization for arbitrary world directions.
    file.placement = Some(Placement {
        axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        origin: [0.; 3],
    });
    let mut s = Shell {
        file,
        shape,
        vertices: BTreeMap::new(),
        edges: BTreeMap::new(),
        adj: vec![],
        faces: vec![],
    };
    let zaxis = shape.axes[2];
    let mut flux = vec![];
    for l in layers {
        for e in l.loops.into_iter().flatten() {
            s.adj.push(vec![]);
            let at = |p: Point, z| [p[0], p[1], z];
            let a = at(e.a, l.lo);
            let b = at(e.b, l.lo);
            let d = at(e.a, l.hi);
            let c = at(e.b, l.hi);
            let edges = [
                s.rim(e, l.lo)?,
                s.curve(b, c, None)?,
                s.rim(e.reverse(), l.hi)?,
                s.curve(d, a, None)?,
            ];
            let bound = s.bound(&edges, true);
            let (surface, forward) = if let Some(p) = e.center {
                let center = shape.world(at(p, l.lo));
                let axes = s.file.frame(center, zaxis, sub(shape.world(a), center));
                (
                    s.file.add(format!(
                        "CYLINDRICAL_SURFACE('',{axes},{:.16E})",
                        e.radius()
                    )),
                    e.ccw,
                )
            } else {
                let u = shape.world(a);
                let v = sub(shape.world(b), u);
                let axes = s.file.frame(u, cross(v, zaxis), v);
                (s.file.add(format!("PLANE('',{axes})")), true)
            };
            flux.push(0.);
            s.face(vec![bound], surface, forward);
        }
    }
    for cap in caps {
        for group in cap_groups(&cap.wires) {
            s.adj.push(vec![]);
            let area: f64 = group
                .iter()
                .map(|w| crate::workbench::kernel::signed_area(w))
                .sum();
            flux.push(area * cap.z * if cap.up { 1. } else { -1. });
            let mut bounds = vec![];
            for w in group {
                let mut edges = vec![];
                if cap.up {
                    for &e in w {
                        edges.push(s.rim(e, cap.z)?)
                    }
                } else {
                    for &e in w.iter().rev() {
                        edges.push(s.rim(e.reverse(), cap.z)?)
                    }
                }
                bounds.push(s.bound(&edges, bounds.is_empty()));
            }
            let axis = zaxis.map(|x| if cap.up { x } else { -x });
            let axes = s
                .file
                .frame(shape.world([0., 0., cap.z]), axis, shape.axes[0]);
            let surface = s.file.add(format!("PLANE('',{axes})"));
            s.face(bounds, surface, true);
        }
    }
    if s.edges.values().any(|x| x.2 != usize::MAX) {
        return Err("Open analytic shell".into());
    }
    let mut solids = vec![];
    let mut seen = BTreeSet::new();
    for i in 0..s.faces.len() {
        if seen.contains(&i) {
            continue;
        }
        let mut stack: Vec<usize> = vec![i];
        let mut faces = vec![];
        let mut volume = 0.;
        while let Some(j) = stack.pop() {
            if seen.insert(j) {
                volume += flux[j];
                stack.extend(&s.adj[j]);
                faces.push(s.faces[j].clone())
            }
        }
        if volume <= 0. {
            return Err("Enclosed void shell requires BREP_WITH_VOIDS".into());
        }
        let shell = s
            .file
            .add(format!("CLOSED_SHELL('',({}))", faces.join(",")));
        solids.push(
            s.file
                .add(format!("MANIFOLD_SOLID_BREP('Part {id}',{shell})")),
        );
    }
    file.placement = None;
    Ok(solids)
}
