//! Emit shared, oriented STEP edges directly from the analytic section graph.
use super::*;
use crate::workbench::kernel::{cap_groups, Edge, Solid as Shape};
use std::collections::BTreeSet;
type Key = [i64; 3];
fn key(p: Point) -> Key {
    p.map(|x| (x * 1e7).round() as i64)
}
struct FaceSpec {
    rings: Vec<Vec<(String, bool)>>,
    surface: String,
    forward: bool,
}
impl FaceSpec {
    // STEP defines a void as a reversed use of an outward-oriented closed
    // shell. Reverse both the trim and surface senses on its underlying faces.
    fn emit(&self, file: &mut File, inner: bool) -> String {
        let bounds = self
            .rings
            .iter()
            .enumerate()
            .map(|(i, ring)| {
                let refs: Vec<_> = ring.iter().map(|(s, d)| (s.as_str(), *d)).collect();
                file.bound(&refs, i == 0, inner)
            })
            .collect::<Vec<_>>();
        let sense = if self.forward != inner { "T" } else { "F" };
        file.add(format!(
            "ADVANCED_FACE('',({}),{},.{sense}.)",
            bounds.join(","),
            self.surface
        ))
    }
}
struct Shell<'a> {
    file: &'a mut File,
    shape: &'a Shape,
    vertices: BTreeMap<Key, String>,
    edges: BTreeMap<(Key, Key, Key), (String, bool, usize)>,
    adj: Vec<Vec<usize>>,
    faces: Vec<FaceSpec>,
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
    // Adjacent moving walls share the same rail. Degree elevate the
    // quadratic trajectory once for the existing cubic STEP writer.
    fn rail(&mut self, a: Point, b: Point, bow: Point) -> Result<(String, bool), String> {
        if bow == [0.; 3] {
            return self.curve(a, b, None);
        }
        let (u, v) = (key(a), key(b));
        let k = (u.min(v), u.max(v), key(bow));
        let index = self.faces.len();
        if let Some((id, dir, first)) = self.edges.get_mut(&k) {
            if *first == usize::MAX || *dir == (u < v) || *first == index {
                return Err("Invalid rail incidence".into());
            }
            self.adj[*first].push(index);
            self.adj[index].push(*first);
            *first = usize::MAX;
            return Ok((id.clone(), false));
        }
        let control =
            |p: Point, q: Point| std::array::from_fn(|i| (2. * p[i] + q[i] + 4. * bow[i]) / 3.);
        let net = [a, control(a, b), control(b, a), b].map(|p| self.shape.world(p));
        let curve = super::spatial::cubic(self.file, &net);
        let (x, y) = (self.vertex(a), self.vertex(b));
        let edge = self.file.add(format!("EDGE_CURVE('',{x},{y},{curve},.T.)"));
        self.edges.insert(k, (edge.clone(), u < v, index));
        Ok((edge, true))
    }
    // The wall and its rational cap must share the same trim entity.
    fn lifted(&mut self, e: Edge, p: &Patch) -> Result<(String, bool), String> {
        let a = p.lift(e.a)?;
        let b = p.lift(e.b)?;
        let (u, v) = (key(a), key(b));
        if u == v {
            return Err("Collapsed roof edge".into());
        }
        let k = (u.min(v), u.max(v), key(e.at(0.5)));
        let index = self.faces.len();
        if let Some((id, dir, first)) = self.edges.get_mut(&k) {
            if *first == usize::MAX || *dir == (u < v) || *first == index {
                return Err("Invalid roof edge incidence".into());
            }
            self.adj[*first].push(index);
            self.adj[index].push(*first);
            *first = usize::MAX;
            return Ok((id.clone(), false));
        }
        let net = crate::workbench::spline::intersection::window::rim(p, e)?;
        let pts = net
            .into_iter()
            .map(|q| self.shape.world(q))
            .collect::<Vec<_>>();
        let curve = super::spatial::cubic(self.file, &pts);
        let (x, y) = (self.vertex(a), self.vertex(b));
        let edge = self.file.add(format!("EDGE_CURVE('',{x},{y},{curve},.T.)"));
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
    fn face(&mut self, rings: Vec<Vec<(String, bool)>>, surface: String, forward: bool) {
        self.faces.push(FaceSpec {
            rings,
            surface,
            forward,
        });
    }
}
use crate::workbench::spline::{ruled_arc, Patch, Skin, Spline};
pub(crate) fn knots(s: &Spline) -> (String, String) {
    let mut counts: Vec<usize> = vec![];
    let mut values = vec![];
    for &x in &s.knots {
        if values.last() == Some(&x) {
            *counts.last_mut().unwrap() += 1
        } else {
            values.push(x);
            counts.push(1)
        }
    }
    (
        counts
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(","),
        values
            .iter()
            .map(|v| format!("{v:.16E}"))
            .collect::<Vec<_>>()
            .join(","),
    )
}
fn roof(file: &mut File, shape: &Shape, p: &Patch) -> String {
    let mut rows = vec![];
    let mut weights = vec![];
    for row in &p.net {
        let pts = row
            .iter()
            .map(|&[x, y, z, _]| file.point(shape.world([x, y, z])))
            .collect::<Vec<_>>();
        let w = row
            .iter()
            .map(|q| format!("{:.16E}", q[3]))
            .collect::<Vec<_>>();
        rows.push(format!("({})", pts.join(",")));
        weights.push(format!("({})", w.join(",")));
    }
    let (mu, u) = knots(&p.u);
    let (mv, v) = knots(&p.v);
    file.add(format!("(BOUNDED_SURFACE() B_SPLINE_SURFACE({},{},({}),.UNSPECIFIED.,.F.,.F.,.F.) B_SPLINE_SURFACE_WITH_KNOTS(({mu}),({mv}),({u}),({v}),.UNSPECIFIED.) GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_SURFACE(({})) REPRESENTATION_ITEM('') SURFACE())",p.u.degree,p.v.degree,rows.join(","),weights.join(",")))
}
pub(crate) fn emit(
    file: &mut File,
    shape: &Shape,
    id: u32,
    patch: Option<&Skin>,
) -> Result<Vec<String>, String> {
    emit_checked(file, shape, id, patch, None)
}

/// Collect cap flux and section endpoints independently of the STEP reader.
/// Only for axis-aligned stock whose arcs are split at quadrant boundaries.
pub(crate) fn stock_measures(shape: &Shape) -> Result<Vec<(f64, [Point; 2])>, String> {
    let mut measures = Vec::new();
    emit_checked(&mut header("validate"), shape, 0, None, Some(&mut measures))?;
    Ok(measures)
}

fn emit_checked(
    file: &mut File,
    shape: &Shape,
    id: u32,
    patch: Option<&Skin>,
    mut measures: Option<&mut Vec<(f64, [Point; 2])>>,
) -> Result<Vec<String>, String> {
    let mut corners = BTreeMap::new();
    if let Some(Skin::Blend(shell)) = patch {
        return blend::emit(file, shape, id, shell);
    }
    if let Some(Skin::Arrangement(s)) = patch {
        return Ok(arrangement(file, shape, id, s));
    }
    if let Some(Skin::Trimmed(t)) = patch {
        return trimmed(file, shape, id, t);
    }
    let graph = match patch {
        Some(Skin::Window(w)) => Some(&w.sheet),
        Some(Skin::Roof(p)) if !p.level_rim() => Some(p),
        _ => None,
    };
    let flow = if let Some(Skin::Flow(f)) = patch {
        Some(f)
    } else {
        None
    };
    let (layers, mut caps) = if let Some(f) = flow {
        (shape.layers.clone(), f.caps(shape))
    } else {
        shape.boundary()?
    };
    let taper = if let Some(Skin::Taper(w)) = patch {
        if layers.len() != 1 || layers[0].loops.len() != 1 || w.len() != layers[0].loops[0].len() {
            return Err("Invalid taper topology".into());
        }
        for cap in &mut caps {
            if cap.up {
                cap.wires = vec![w.clone()]
            }
        }
        Some(w)
    } else {
        None
    };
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
        for (i, w) in l.loops.into_iter().enumerate() {
            let [lo, hi] = flow.map_or([l.lo, l.hi], |f| f.spans[i]);
            for (index, e) in w.into_iter().enumerate() {
                let top = flow.map_or_else(|| taper.map_or(e, |w| w[index]), |f| f.top[i][index]);
                let bow = flow.map_or([0.; 3], |f| f.bows[i]);
                s.adj.push(vec![]);
                let at = |p: Point, z| [p[0], p[1], z];
                if measures.is_some() {
                    corners.insert(
                        s.faces.len(),
                        [shape.world(at(e.a, lo)), shape.world(at(e.a, hi))],
                    );
                }
                let a = at(e.a, lo);
                let b = at(e.b, lo);
                let d = if let Some(p) = graph {
                    p.lift(top.a)?
                } else {
                    at(top.a, hi)
                };
                let c = if let Some(p) = graph {
                    p.lift(top.b)?
                } else {
                    at(top.b, hi)
                };
                let edges = [
                    s.rim(e, lo)?,
                    s.rail(b, c, bow)?,
                    if let Some(p) = graph {
                        s.lifted(top.reverse(), p)?
                    } else {
                        s.rim(top.reverse(), hi)?
                    },
                    s.rail(d, a, bow)?,
                ];

                let (surface, forward) = if flow.is_some()
                    && (bow != [0.; 3] || e.a != top.a || e.b != top.b || e.center != top.center)
                {
                    let wall = crate::workbench::flow::Flow::wall(e, top, lo, hi, bow)?;
                    (roof(s.file, shape, &wall), true)
                } else if e.center.is_some() && taper.is_some() {
                    (roof(s.file, shape, &ruled_arc(e, top, l.lo, hi)?), true)
                } else if let Some(p) = e.center {
                    let center = shape.world(at(p, lo));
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
                s.face(vec![edges.into()], surface, forward);
            }
        }
    }
    let mut cap_sides = BTreeMap::new();
    for cap in caps {
        for group in cap_groups(&cap.wires) {
            s.adj.push(vec![]);
            let area: f64 = group
                .iter()
                .map(|w| crate::workbench::kernel::signed_area(w))
                .sum();
            cap_sides.insert(s.faces.len(), (cap.z, cap.up));
            flux.push(area * cap.z * if cap.up { 1. } else { -1. });
            let mut bounds = vec![];
            for w in group {
                let mut edges = vec![];
                if cap.up {
                    for &e in w {
                        edges.push(if let Some(p) = graph {
                            s.lifted(e, p)?
                        } else {
                            s.rim(e, cap.z)?
                        })
                    }
                } else {
                    for &e in w.iter().rev() {
                        edges.push(s.rim(e.reverse(), cap.z)?)
                    }
                }
                bounds.push(edges);
            }
            let axis = zaxis.map(|x| if cap.up { x } else { -x });
            let axes = s
                .file
                .frame(shape.world([0., 0., cap.z]), axis, shape.axes[0]);
            let surface = if let Some(p) = graph.filter(|_| cap.up) {
                roof(s.file, shape, p)
            } else if let Some(Skin::Roof(p)) = patch.filter(|_| cap.up) {
                roof(s.file, shape, p)
            } else {
                s.file.add(format!("PLANE('',{axes})"))
            };
            s.face(bounds, surface, true);
        }
    }
    if s.edges.values().any(|x| x.2 != usize::MAX) {
        return Err("Open analytic shell".into());
    }
    let mut outer = vec![];
    let mut voids = vec![];
    let mut seen = BTreeSet::new();
    let mut cavity = 0.;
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
                faces.push(j)
            }
        }
        // Wall flux does not vanish on tapered or bent supports.
        // An enclosed void has an upward-facing lowest cap.
        let inner = if flow.is_some() {
            faces
                .iter()
                .filter_map(|j| cap_sides.get(j))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .ok_or("Missing section cap")?
                .1
        } else {
            if volume.abs() < 1e-10 {
                return Err("Degenerate STEP shell".into());
            }
            volume < 0.
        };
        if let Some(stats) = measures.as_mut() {
            if inner {
                cavity += volume;
            } else {
                let mut lo = [f64::INFINITY; 3];
                let mut hi = [f64::NEG_INFINITY; 3];
                for p in faces.iter().filter_map(|i| corners.get(i)).flatten() {
                    for k in 0..3 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                }
                stats.push((volume, [lo, hi]));
            }
        }
        let items = faces
            .iter()
            .map(|&j| s.faces[j].emit(s.file, inner))
            .collect::<Vec<_>>();
        let shell = s
            .file
            .add(format!("CLOSED_SHELL('',({}))", items.join(",")));
        if inner {
            voids.push(
                s.file
                    .add(format!("ORIENTED_CLOSED_SHELL('',*,{shell},.F.)")),
            )
        } else {
            outer.push(shell)
        }
    }
    file.placement = None;
    if voids.is_empty() {
        return Ok(outer
            .iter()
            .map(|shell| file.add(format!("MANIFOLD_SOLID_BREP('Part {id}',{shell})")))
            .collect());
    }
    if outer.len() != 1 {
        return Err("Separate disconnected bodies before exporting enclosed voids".into());
    }
    if let Some(stats) = measures {
        stats[0].0 += cavity;
    }
    Ok(vec![file.add(format!(
        "BREP_WITH_VOIDS('Part {id}',{},({}))",
        outer[0],
        voids.join(",")
    ))])
}

// Split each closed loop into four open splines. Both participating
// rational surfaces reference the same STEP edges with opposite senses.
fn trimmed(
    file: &mut File,
    shape: &Shape,
    id: u32,
    t: &crate::workbench::spline::intersection::Trimmed,
) -> Result<Vec<String>, String> {
    file.placement = Some(Placement {
        axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        origin: [0.; 3],
    });
    let mut s = Shell {
        file,
        shape,
        vertices: BTreeMap::new(),
        edges: BTreeMap::new(),
        adj: vec![vec![]; 6],
        faces: vec![],
    };
    let surfaces = t.sheets.each_ref().map(|p| roof(s.file, shape, p));
    let mut rings = vec![];
    for net in &t.curves {
        let mut ring = vec![];
        let n = (net.len() - 1) / 3 - usize::from(t.wall.is_some());
        for j in 0..4 {
            let pts = &net[3 * (j * n / 4)..=3 * ((j + 1) * n / 4)];
            let a = s.vertex(pts[0]);
            let b = s.vertex(pts[pts.len() - 1]);
            if a == b {
                return Err("Collapsed spline trim".into());
            }
            let world = pts.iter().map(|&p| shape.world(p)).collect::<Vec<_>>();
            let c = super::spatial::cubic(s.file, &world);
            ring.push(s.file.add(format!("EDGE_CURVE('',{a},{b},{c},.T.)")));
        }
        rings.push(ring);
    }
    let side = |file: &mut File, i: usize, bounds: Vec<String>, up: bool| {
        let sense = if up { "T" } else { "F" };
        file.add(format!(
            "ADVANCED_FACE('Feature {} roof',({}),{},.{sense}.)",
            t.ids[i],
            bounds.join(","),
            surfaces[i]
        ))
    };
    let mut shell_faces = vec![];
    let mut solids = vec![];
    let solid = |file: &mut File, faces: &[String]| {
        let shell = file.add(format!("CLOSED_SHELL('',({}))", faces.join(",")));
        file.add(format!("MANIFOLD_SOLID_BREP('Part {id}',{shell})"))
    };
    let mut holes = vec![];
    for ring in &rings {
        let mut pos = ring.iter().map(|e| (e.as_str(), true)).collect::<Vec<_>>();
        let mut neg = ring
            .iter()
            .rev()
            .map(|e| (e.as_str(), false))
            .collect::<Vec<_>>();
        if let Some(wall) = &t.wall {
            let (a, b) = (wall[0][0], *wall[0].last().unwrap());
            let (x, y) = (s.vertex(a), s.vertex(b));
            let [top, bottom] = wall.each_ref().map(|net| {
                let pts = net.iter().map(|&p| shape.world(p)).collect::<Vec<_>>();
                let curve = super::spatial::cubic(s.file, &pts);
                s.file.add(format!("EDGE_CURVE('',{x},{y},{curve},.T.)"))
            });
            pos.push((&top, true));
            neg.push((&bottom, false));
            let up = s.file.bound(&pos, true, false);
            let down = s.file.bound(&neg, true, false);
            let rim = s.file.bound(&[(&bottom, true), (&top, false)], true, false);
            let dir = sub(shape.world(b), shape.world(a));
            let axes = s.file.frame(shape.world(a), cross(dir, shape.axes[2]), dir);
            let plane = s.file.add(format!("PLANE('',{axes})"));
            let face = s.file.add(format!(
                "ADVANCED_FACE('Feature {} wall',({rim}),{plane},.T.)",
                t.ids[2]
            ));
            let upper = side(s.file, 0, vec![up], true);
            let lower = side(s.file, 1, vec![down], false);
            solids.push(solid(s.file, &[upper, lower, face]));
            continue;
        }
        let up = s.file.bound(&pos, !t.band, false);
        let down = s.file.bound(&neg, t.outer.is_none(), false);
        match t.outer {
            None => {
                let a = side(s.file, 0, vec![up], true);
                let b = side(s.file, 1, vec![down], false);
                solids.push(solid(s.file, &[a, b]));
            }
            Some(o) => {
                if !t.band {
                    shell_faces.push(side(s.file, 1 - o, vec![up.clone()], true))
                }
                holes.push((down, up));
            }
        }
    }
    if let Some(o) = t.outer {
        let [x, y, _, _] = t.sheets[0].net[0][0];
        let h = t.sheets[o].net[0][0][2];
        let end = t.sheets[0].net.last().unwrap().last().unwrap();
        let (u, v) = (end[0], end[1]);
        let low = if t.band { t.sheets[1].net[0][0][2] } else { 0. };
        let points = [[x, y, low], [u, y, low], [u, v, low], [x, v, low]];
        for j in 0..4 {
            let (a, b) = (points[j], points[(j + 1) % 4]);
            let c = [b[0], b[1], h];
            let d = [a[0], a[1], h];
            let edges = vec![
                s.curve(a, b, None)?,
                s.curve(b, c, None)?,
                s.curve(c, d, None)?,
                s.curve(d, a, None)?,
            ];
            let dir = sub(shape.world(b), shape.world(a));
            let axes = s.file.frame(shape.world(a), cross(dir, shape.axes[2]), dir);
            let plane = s.file.add(format!("PLANE('',{axes})"));
            s.face(vec![edges], plane, true);
        }
        for wall in &s.faces {
            shell_faces.push(wall.emit(s.file, false))
        }
        for top in [true, false] {
            let mut ring = vec![];
            for j in 0..4 {
                let (mut a, mut b) = (points[j], points[(j + 1) % 4]);
                if top {
                    a[2] = h;
                    b[2] = h;
                    ring.push(s.curve(a, b, None)?)
                } else {
                    ring.insert(0, s.curve(b, a, None)?)
                }
            }
            // Both caps share vertices with the walls but no edges with
            // each other. Reserve a separate incidence index for each.
            s.face(vec![], String::new(), true);
            let mut bounds = vec![s.file.bound(
                &ring
                    .iter()
                    .map(|(e, d)| (e.as_str(), *d))
                    .collect::<Vec<_>>(),
                true,
                false,
            )];
            if top || t.band {
                bounds.extend(
                    holes
                        .iter()
                        .map(|(a, b)| if top { a.clone() } else { b.clone() }),
                );
                shell_faces.push(side(s.file, if top { o } else { 1 }, bounds, top));
            } else {
                let axes = s.file.frame(
                    shape.world(points[0]),
                    shape.axes[2].map(|v| -v),
                    shape.axes[0],
                );
                let plane = s.file.add(format!("PLANE('',{axes})"));
                shell_faces.push(
                    s.file
                        .add(format!("ADVANCED_FACE('',({}),{plane},.T.)", bounds[0])),
                );
            }
        }
        if s.edges.values().any(|e| e.2 != usize::MAX) {
            return Err("Open spline shell".into());
        }
        solids.push(solid(s.file, &shell_faces))
    }
    s.file.placement = None;
    Ok(solids)
}

fn arrangement(
    file: &mut File,
    shape: &Shape,
    id: u32,
    s: &crate::workbench::spline::intersection::arrange::Boundary,
) -> Vec<String> {
    file.placement = Some(Placement {
        axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        origin: [0.; 3],
    });
    let vertices = s
        .points
        .iter()
        .map(|&p| {
            let point = file.point(shape.world(p));
            file.add(format!("VERTEX_POINT('',{point})"))
        })
        .collect::<Vec<_>>();
    let edges = s
        .edges
        .iter()
        .map(|edge| {
            let pts = edge.net.iter().map(|&p| shape.world(p)).collect::<Vec<_>>();
            let c = if pts.len() == 2 {
                let p = file.point(pts[0]);
                let d = file.unit_direction(sub(pts[1], pts[0]));
                let v = file.add(format!("VECTOR('',{d},1.)"));
                file.add(format!("LINE('',{p},{v})"))
            } else {
                super::spatial::cubic(file, &pts)
            };
            file.add(format!(
                "EDGE_CURVE('',{},{},{c},.T.)",
                vertices[edge.ends[0]], vertices[edge.ends[1]]
            ))
        })
        .collect::<Vec<_>>();
    let mut surfaces = BTreeMap::new();
    let mut faces = vec![];
    for (k, f) in s.faces.iter().enumerate() {
        let inner = s.holes.iter().flatten().any(|v| v.contains(&k));
        let surf = &s.supports[f.surface];
        let geometry = surfaces.entry(f.surface).or_insert_with(|| {
            let world = |q| shape.world(surf.world(q));
            if let Some(sheet) = &surf.sheet {
                let mut patch = sheet.clone();
                for [x, y, z, _] in patch.net.iter_mut().flatten() {
                    [*x, *y, *z] = surf.world([*x, *y, *z]);
                }
                roof(file, shape, &patch)
            } else {
                let o = world([0.; 3]);
                let axes = file.frame(o, sub(world([0., 0., 1.]), o), sub(world([1., 0., 0.]), o));
                if surf.radius > 0. {
                    file.add(format!(
                        "CYLINDRICAL_SURFACE('',{axes},{:.16E})",
                        surf.radius
                    ))
                } else {
                    file.add(format!("PLANE('',{axes})"))
                }
            }
        });
        let rings = f
            .rings
            .iter()
            .enumerate()
            .map(|(i, ring)| {
                let refs = ring
                    .iter()
                    .map(|&(e, up)| (edges[e].as_str(), up))
                    .collect::<Vec<_>>();
                file.bound(&refs, i == 0, inner)
            })
            .collect::<Vec<_>>();
        let sense = if f.up != inner { "T" } else { "F" };
        faces.push(file.add(format!(
            "ADVANCED_FACE('Feature {} face {}',({}),{geometry},.{sense}.)",
            surf.id,
            surf.index,
            rings.join(",")
        )));
    }
    file.placement = None;
    let shell = |file: &mut File, group: &[usize]| {
        let refs = group
            .iter()
            .map(|&k| faces[k].as_str())
            .collect::<Vec<_>>()
            .join(",");
        file.add(format!("CLOSED_SHELL('',({refs}))"))
    };
    s.shells
        .iter()
        .zip(&s.holes)
        .map(|(outer, holes)| {
            let h = shell(file, outer);
            if holes.is_empty() {
                file.add(format!("MANIFOLD_SOLID_BREP('Part {id}',{h})"))
            } else {
                let voids = holes
                    .iter()
                    .map(|group| {
                        let inner = shell(file, group);
                        file.add(format!("ORIENTED_CLOSED_SHELL('',*,{inner},.F.)"))
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                file.add(format!("BREP_WITH_VOIDS('Part {id}',{h},({voids}))"))
            }
        })
        .collect()
}

mod blend;
