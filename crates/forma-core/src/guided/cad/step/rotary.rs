//! Analytic surfaces split at quadrant boundaries. The last patch uses
//! the first meridian's edge, including on both seams of a ring torus.
use super::{finish, header, sub, Placement, Point};

const X: Point = [1., 0., 0.];
const Z: Point = [0., 0., 1.];
const RADIAL: [Point; 4] = [X, [0., 1., 0.], [-1., 0., 0.], [0., -1., 0.]];

#[derive(Clone, Copy)]
pub(crate) enum Surface {
    Sphere(f64),
    Cone(f64, f64, f64),
    Torus(f64, f64),
}
impl Surface {
    pub(crate) fn step(self, origin: Point, axes: [Point; 3]) -> String {
        let mut f = header("rotary");
        f.placement = Some(Placement { origin, axes });
        let frame = f.frame([0.; 3], Z, X);
        let (surface, stations, major) = match self {
            Self::Sphere(r) => (
                format!("SPHERICAL_SURFACE('',{frame},{r:.16E})"),
                vec![(0., -r), (r, 0.), (0., r)],
                0.,
            ),
            Self::Torus(a, b) => (
                format!("TOROIDAL_SURFACE('',{frame},{a:.16E},{b:.16E})"),
                vec![(a + b, 0.), (a, b), (a - b, 0.), (a, -b)],
                a,
            ),
            Self::Cone(a, b, h) => {
                let slope = ((b - a).abs() / h).atan();
                let base = if b > a {
                    frame
                } else {
                    f.frame([0., 0., h], [0., 0., -1.], X)
                };
                (
                    format!("CONICAL_SURFACE('',{base},{:.16E},{slope:.16E})", a.min(b)),
                    vec![(a, 0.), (b, h)],
                    0.,
                )
            }
        };
        let surface = f.add(surface);
        let mut faces = vec![];
        let mut vertices = vec![];
        let mut rings = vec![];
        for &(r, z) in &stations {
            let mut row = vec![];
            for [x, y, _] in RADIAL {
                let p = f.point([r * x, r * y, z]);
                row.push(f.add(format!("VERTEX_POINT('',{p})")));
                if r == 0. {
                    row.resize(4, row[0].clone());
                    break;
                }
            }
            let mut ring = vec![];
            if r > 0. {
                let frame = f.frame([0., 0., z], Z, X);
                let c = f.add(format!("CIRCLE('',{frame},{r:.16E})"));
                for i in 0..4 {
                    ring.push(f.add(format!(
                        "EDGE_CURVE('',{},{},{c},.T.)",
                        row[i],
                        row[(i + 1) % 4]
                    )))
                }
                if matches!(self, Self::Cone(..)) {
                    let up = z > 0.;
                    let edges: Vec<_> = ring.iter().map(|e| (e.as_str(), true)).collect();
                    let bound = f.bound(&edges, true, !up);
                    let plane = f.add(format!("PLANE('',{frame})"));
                    let sense = if up { "T" } else { "F" };
                    faces.push(f.add(format!("ADVANCED_FACE('',({bound}),{plane},.{sense}.)")));
                }
            }
            vertices.push(row);
            rings.push(ring);
        }
        let bands = if major > 0. { 4 } else { stations.len() - 1 };
        for j in 0..bands {
            let k = (j + 1) % stations.len();
            let mut sides = vec![];
            for (i, [x, y, _]) in RADIAL.into_iter().enumerate() {
                let curve = match self {
                    Self::Cone(a, b, h) => {
                        let p = f.point([a * x, a * y, 0.]);
                        let d = f.unit_direction(sub([b * x, b * y, h], [a * x, a * y, 0.]));
                        let v = f.add(format!("VECTOR('',{d},1.)"));
                        f.add(format!("LINE('',{p},{v})"))
                    }
                    Self::Sphere(r) | Self::Torus(_, r) => {
                        let frame = f.frame([major * x, major * y, 0.], [y, -x, 0.], [x, y, 0.]);
                        f.add(format!("CIRCLE('',{frame},{r:.16E})"))
                    }
                };
                sides.push(f.add(format!(
                    "EDGE_CURVE('',{},{},{curve},.T.)",
                    vertices[j][i], vertices[k][i]
                )));
            }
            for i in 0..4 {
                let mut edges = vec![];
                if let Some(e) = rings[j].get(i) {
                    edges.push((e.as_str(), true))
                }
                edges.push((sides[(i + 1) % 4].as_str(), true));
                if let Some(e) = rings[k].get(i) {
                    edges.push((e.as_str(), false))
                }
                edges.push((sides[i].as_str(), false));
                let bound = f.bound(&edges, true, false);
                faces.push(f.add(format!("ADVANCED_FACE('',({bound}),{surface},.T.)")));
            }
        }
        let shell = f.add(format!("CLOSED_SHELL('',({}))", faces.join(",")));
        let solid = f.add(format!("MANIFOLD_SOLID_BREP('Part 1',{shell})"));
        finish(f, &solid)
    }
}
