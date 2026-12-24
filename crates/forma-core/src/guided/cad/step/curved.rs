//! Analytic AP214 extrusion. Corresponding loops share edge entities, including
//! the edges on blind floors and the quadrant boundaries of cylindrical faces.
use super::super::profile::{Contour, Profile, Segment};
use super::{extended_base, finish, header, sub, File, Point};

impl File {
    pub(super) fn unit_direction(&mut self, vector: Point) -> String {
        let n = vector[0].hypot(vector[1]).hypot(vector[2]);
        let d = vector.map(|a| a / n);
        self.direction_ratios(d)
    }
    pub(super) fn direction_ratios(&mut self, d: Point) -> String {
        let [x, y, z] = self.placement.map_or(d, |pose| pose.vector(d));
        self.add(format!("DIRECTION('',({x:.16E},{y:.16E},{z:.16E}))"))
    }
    pub(super) fn point(&mut self, p: Point) -> String {
        let [x, y, z] = self.placement.map_or(p, |pose| pose.point(p));
        self.add(format!("CARTESIAN_POINT('',({x:.16E},{y:.16E},{z:.16E}))"))
    }
    pub(super) fn frame(&mut self, p: Point, normal: Point, x: Point) -> String {
        let origin = self.point(p);
        let axis = self.direction(normal);
        let reference = self.direction(x);
        self.add(format!(
            "AXIS2_PLACEMENT_3D('',{origin},{axis},{reference})"
        ))
    }
    fn edge(&mut self, from: &str, to: &str, a: Point, b: Point, center: Option<Point>) -> String {
        let curve = if let Some(c) = center {
            let r = (a[0] - c[0]).hypot(a[1] - c[1]);
            let frame = self.frame(c, [0., 0., 1.], sub(a, c));
            self.add(format!("CIRCLE('',{frame},{r:.16E})"))
        } else {
            let point = self.point(a);
            let d = sub(b, a);
            let axis = if d[2] != 0. && (d[0] != 0. || d[1] != 0.) {
                self.unit_direction(d)
            } else {
                self.direction(d)
            };
            let vector = self.add(format!("VECTOR('',{axis},1.)"));
            self.add(format!("LINE('',{point},{vector})"))
        };
        self.add(format!("EDGE_CURVE('',{from},{to},{curve},.T.)"))
    }
    pub(super) fn bound(&mut self, edges: &[(&str, bool)], outer: bool, reverse: bool) -> String {
        let mut ids = edges
            .iter()
            .map(|(edge, forward)| {
                let sense = if *forward != reverse { "T" } else { "F" };
                self.add(format!("ORIENTED_EDGE('',*,*,{edge},.{sense}.)"))
            })
            .collect::<Vec<_>>();
        if reverse {
            ids.reverse()
        }
        let wire = self.add(format!("EDGE_LOOP('',({}))", ids.join(",")));
        let kind = if outer {
            "FACE_OUTER_BOUND"
        } else {
            "FACE_BOUND"
        };
        self.add(format!("{kind}('',{wire},.T.)"))
    }
    fn cap(&mut self, center: Point, up: bool, bounds: &[String]) -> String {
        let frame = self.frame(center, [0., 0., if up { 1. } else { -1. }], [1., 0., 0.]);
        let plane = self.add(format!("PLANE('',{frame})"));
        self.add(format!(
            "ADVANCED_FACE('',({}),{plane},.T.)",
            bounds.join(",")
        ))
    }
    fn walls(
        &mut self,
        c: Contour,
        origin: Point,
        top: f64,
        inside: bool,
        faces: &mut Vec<String>,
    ) -> [String; 2] {
        self.edge_walls(c, origin, top, inside, faces, &c.edges())
    }
    fn edge_walls(
        &mut self,
        c: Contour,
        origin: Point,
        top: f64,
        inside: bool,
        faces: &mut Vec<String>,
        edges: &[Segment],
    ) -> [String; 2] {
        let [x, y, z] = origin;
        let at = |[u, v]: [f64; 2], level: f64| [x + u, y + v, z + level];

        let levels = [c.bottom, top];
        let verts = levels.map(|h| {
            edges
                .iter()
                .map(|s| {
                    let p = self.point(at(s.a, h));
                    self.add(format!("VERTEX_POINT('',{p})"))
                })
                .collect::<Vec<_>>()
        });
        let up = edges
            .iter()
            .enumerate()
            .map(|(i, e)| {
                self.edge(
                    &verts[0][i],
                    &verts[1][i],
                    at(e.a, c.bottom),
                    at(e.a, top),
                    None,
                )
            })
            .collect::<Vec<_>>();
        let mut rims = [vec![], vec![]];
        for (i, e) in edges.iter().enumerate() {
            let j = (i + 1) % edges.len();
            for (k, h) in levels.into_iter().enumerate() {
                rims[k].push(self.edge(
                    &verts[k][i],
                    &verts[k][j],
                    at(e.a, h),
                    at(e.b, h),
                    e.center.map(|p| at(p, h)),
                ));
            }
            let bound = self.bound(
                &[
                    (&rims[0][i], true),
                    (&up[j], true),
                    (&rims[1][i], false),
                    (&up[i], false),
                ],
                true,
                inside,
            );
            let a = at(e.a, c.bottom);
            let surface = if let Some(p) = e.center {
                let center = at(p, c.bottom);
                let frame = self.frame(center, [0., 0., 1.], sub(a, center));
                self.add(format!("CYLINDRICAL_SURFACE('',{frame},{:.16E})", c.r))
            } else {
                let d = sub(at(e.b, c.bottom), a);
                let frame = self.frame(a, [d[1], -d[0], 0.], d);
                self.add(format!("PLANE('',{frame})"))
            };
            let sense = if inside { "F" } else { "T" };
            faces.push(self.add(format!("ADVANCED_FACE('',({bound}),{surface},.{sense}.)")));
        }
        let mut rim = |k: usize, reverse, outer| {
            let refs = rims[k]
                .iter()
                .map(|s| (s.as_str(), true))
                .collect::<Vec<_>>();
            self.bound(&refs, outer, reverse)
        };
        let blind = inside && c.bottom > -top;
        [rim(0, !inside, !inside || blind), rim(1, inside, !inside)]
    }
}

pub(in crate::guided::cad) fn profile(
    id: &str,
    index: usize,
    p: &Profile,
    origin: Point,
) -> String {
    placed_profile(id, index, p, origin, None)
}
pub(in crate::guided::cad) fn placed_profile(
    id: &str,
    index: usize,
    p: &Profile,
    origin: Point,
    pose: Option<super::Placement>,
) -> String {
    extrusion(id, index, p.stock, &p.stock.edges(), &p.cuts, origin, pose)
}

/// Closed CCW polycurve with straight edges and positive circular arcs of
/// the stock radius. Both caps share the same analytic rim as the walls.
pub(in crate::guided::cad) fn extrusion(
    id: &str,
    index: usize,
    stock: Contour,
    edges: &[Segment],
    cuts: &[Contour],
    origin: Point,
    pose: Option<super::Placement>,
) -> String {
    let mut file = header(id);
    file.placement = pose;
    file.last += extended_base(index);
    let z = -stock.bottom;
    let mut faces = vec![];
    let [lo, hi] = file.edge_walls(stock, origin, z, false, &mut faces, edges);
    let (mut bottom, mut top) = (vec![lo], vec![hi]);
    let center = |x: f64, y: f64, h: f64| [origin[0] + x, origin[1] + y, origin[2] + h];
    for &c in cuts {
        let [floor, hole] = file.walls(c, origin, z, true, &mut faces);
        top.push(hole);
        if c.bottom > -z {
            faces.push(file.cap(center(c.x, c.y, c.bottom), true, &[floor]))
        } else {
            bottom.push(floor)
        }
    }
    faces.push(file.cap(center(0., 0., z), true, &top));
    faces.push(file.cap(center(0., 0., -z), false, &bottom));
    let shell = file.add(format!("CLOSED_SHELL('',({}))", faces.join(",")));
    let body = file.add(format!("MANIFOLD_SOLID_BREP('{id}',{shell})"));
    debug_assert!(file.last < extended_base(index + 1));
    finish(file, &body)
}

// Revolve a counter-clockwise radius/height section with a positive bore.
// Split at cardinal meridians so no face needs a periodic seam edge.
pub(in crate::guided::cad) fn revolve(
    id: &str,
    index: usize,
    p: &super::super::turning::Section,
    origin: Point,
) -> String {
    // Keep the original carousel STEP bytes for its existing checkpoints.
    revolve_with_angle(id, index, p, origin, f64::atan)
}

pub(in crate::guided::cad) fn revolve_with_angle(
    id: &str,
    index: usize,
    p: &super::super::turning::Section,
    origin: Point,
    cone_angle: fn(f64) -> f64,
) -> String {
    placed_turning(id, index, p, origin, cone_angle, None)
}
pub(in crate::guided::cad) fn placed_turning(
    id: &str,
    index: usize,
    p: &super::super::turning::Section,
    [x, y, z]: Point,
    cone_angle: fn(f64) -> f64,
    pose: Option<super::Placement>,
) -> String {
    let mut f = header(id);
    f.placement = pose;
    f.text = f.text.replace("rectangular solid", "turned solid");
    f.last += extended_base(index);
    let mut faces = vec![];
    let center = |h| [x, y, z + h];
    let mut rings = vec![];
    for &[r, h] in &p.path {
        let points = [
            [x + r, y, z + h],
            [x, y + r, z + h],
            [x - r, y, z + h],
            [x, y - r, z + h],
        ];
        let ids = points.map(|a| {
            let v = f.point(a);
            f.add(format!("VERTEX_POINT('',{v})"))
        });
        let arcs = [0, 1, 2, 3].map(|i| {
            let j = (i + 1) % 4;
            f.edge(&ids[i], &ids[j], points[i], points[j], Some(center(h)))
        });
        rings.push((points, ids, arcs));
    }
    for (i, ([r, h], [s, k])) in p.segments().enumerate() {
        let j = (i + 1) % rings.len();
        let (a, v, lo) = &rings[i];
        let (b, w, hi) = &rings[j];
        if h == k {
            let up = r > s;
            let (outer, inner) = if up { (lo, hi) } else { (hi, lo) };
            let mut bounds = vec![
                f.bound(&outer.each_ref().map(|e| (e.as_str(), true)), true, !up),
                f.bound(&inner.each_ref().map(|e| (e.as_str(), true)), false, up),
            ];
            if Some(i) == p.deck {
                for &hole in &p.holes {
                    let [floor, cut] = f.walls(hole, [x, y, z], h, true, &mut faces);
                    bounds.push(cut);
                    faces.push(f.cap([x + hole.x, y + hole.y, z + hole.bottom], true, &[floor]));
                }
            }
            faces.push(f.cap(center(h), up, &bounds));
            continue;
        }
        let rails = [0, 1, 2, 3].map(|q| f.edge(&v[q], &w[q], a[q], b[q], None));
        let slope = (s - r) / (k - h);
        let axis = if slope < 0. { -1. } else { 1. };
        let frame = f.frame(center(h), [0., 0., axis], [1., 0., 0.]);
        let surface = if r == s {
            f.add(format!("CYLINDRICAL_SURFACE('',{frame},{r:.16E})"))
        } else {
            f.add(format!(
                "CONICAL_SURFACE('',{frame},{r:.16E},{:.16E})",
                cone_angle(slope.abs())
            ))
        };
        for q in 0..4 {
            let t = (q + 1) % 4;
            let bound = f.bound(
                &[
                    (&lo[q], true),
                    (&rails[t], true),
                    (&hi[q], false),
                    (&rails[q], false),
                ],
                true,
                false,
            );
            let sense = if k > h { "T" } else { "F" };
            faces.push(f.add(format!("ADVANCED_FACE('',({bound}),{surface},.{sense}.)")));
        }
    }
    let shell = f.add(format!("CLOSED_SHELL('',({}))", faces.join(",")));
    let body = f.add(format!("MANIFOLD_SOLID_BREP('{id}',{shell})"));
    debug_assert!(f.last < extended_base(index + 1));
    finish(f, &body)
}
