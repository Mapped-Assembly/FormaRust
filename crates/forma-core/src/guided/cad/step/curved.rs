//! Analytic AP214 extrusion. Corresponding loops share edge entities, including
//! the edges on blind floors and the quadrant boundaries of cylindrical faces.
use super::super::profile::{Contour, Profile};
use super::{extended_base, finish, header, sub, File, Point};

impl File {
    fn point(&mut self, [x, y, z]: Point) -> String {
        self.add(format!("CARTESIAN_POINT('',({x:.16E},{y:.16E},{z:.16E}))"))
    }
    fn frame(&mut self, p: Point, normal: Point, x: Point) -> String {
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
            let axis = self.direction(sub(b, a));
            let vector = self.add(format!("VECTOR('',{axis},1.)"));
            self.add(format!("LINE('',{point},{vector})"))
        };
        self.add(format!("EDGE_CURVE('',{from},{to},{curve},.T.)"))
    }
    fn bound(&mut self, edges: &[(&str, bool)], outer: bool, reverse: bool) -> String {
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
        let [x, y, z] = origin;
        let at = |[u, v]: [f64; 2], level: f64| [x + u, y + v, z + level];
        let edges = c.edges();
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
    let mut file = header(id);
    file.last += extended_base(index);
    let z = -p.stock.bottom;
    let mut faces = vec![];
    let [lo, hi] = file.walls(p.stock, origin, z, false, &mut faces);
    let (mut bottom, mut top) = (vec![lo], vec![hi]);
    let center = |x: f64, y: f64, h: f64| [origin[0] + x, origin[1] + y, origin[2] + h];
    for &c in &p.cuts {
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
