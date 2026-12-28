//! Sweep a round conductor along a route of tangent straights and quarter bends.
//! Circular sections and toroidal patches share the same transported frame.
use super::super::dot;
use super::{cross, finish, header, sub, File, Placement, Point};
use std::{
    f64::consts::{FRAC_PI_2, PI, TAU},
    fmt::Write,
};

pub(super) fn base(i: usize) -> usize {
    5_000_000 + 100_000 * i
}
fn add(p: Point, q: Point) -> Point {
    std::array::from_fn(|i| p[i] + q[i])
}
fn mul(p: Point, f: f64) -> Point {
    p.map(|x| x * f)
}
fn length(p: Point) -> f64 {
    dot(p, p).sqrt()
}
fn unit(p: Point) -> Point {
    mul(p, 1. / length(p))
}
fn rotate(p: Point, axis: Point, t: f64) -> Point {
    let (s, c) = if t == 1. {
        (1., 0.)
    } else {
        (FRAC_PI_2 * t).sin_cos()
    };
    add(
        add(mul(p, c), mul(cross(axis, p), s)),
        mul(axis, (1. - c) * dot(p, axis)),
    )
}

#[derive(Clone, Copy)]
struct Section {
    p: Point,
    d: Point,
    u: Point,
}
impl Section {
    fn at(self, x: f64, y: f64) -> Point {
        add(self.p, add(mul(self.u, x), mul(cross(self.d, self.u), y)))
    }
}
struct Span {
    start: Section,
    len: f64,
    bend: Option<(Point, Point)>,
}
impl Span {
    fn section(&self, t: f64) -> Section {
        let Section { p, d, u } = self.start;
        match self.bend {
            Some((o, n)) => Section {
                p: add(o, rotate(sub(p, o), n, t)),
                d: rotate(d, n, t),
                u: rotate(u, n, t),
            },
            None => Section {
                p: add(p, mul(d, t * self.len)),
                d,
                u,
            },
        }
    }
}
pub(in crate::guided::cad) struct Wire {
    spans: Vec<Span>,
    radius: f64,
}
impl Wire {
    pub fn new(path: &[Point], up: Point, radius: f64, bend: f64) -> Result<Self, String> {
        if path.len() < 3 || !(bend > radius && radius > 0.) {
            return Err("Invalid wire section".into());
        }
        let d = unit(sub(path[1], path[0]));
        let mut start = Section {
            p: path[0],
            d,
            u: unit(cross(d, up)),
        };
        let mut spans = vec![];
        for i in 1..path.len() {
            let last = i + 1 == path.len();
            let len = dot(sub(path[i], start.p), start.d) - if last { 0. } else { bend };
            if !len.is_finite() || len < 1e-6 || !start.u.iter().all(|v| v.is_finite()) {
                return Err("Bends overlap or wire has no frame".into());
            }
            let line = Span {
                start,
                len,
                bend: None,
            };
            start = line.section(1.);
            spans.push(line);
            if !last {
                let next = unit(sub(path[i + 1], path[i]));
                if dot(next, start.d).abs() > 1e-10 {
                    return Err("Expected orthogonal bends".into());
                }
                let center = add(start.p, mul(next, bend));
                let axis = unit(cross(start.d, next));
                let elbow = Span {
                    start,
                    len: bend * FRAC_PI_2,
                    bend: Some((center, axis)),
                };
                start = elbow.section(1.);
                spans.push(elbow);
            }
        }
        Ok(Self { spans, radius })
    }
    // Integrate disk moments along the centerline. At a bend the Jacobian is
    // 1 - curvature dot offset, so the disk centroid shifts toward the outside.
    pub fn properties(&self) -> (f64, Point, [Point; 3]) {
        let mut volume = 0.;
        let mut first = [0.; 3];
        let mut moment = [[0.; 3]; 3];
        let q = self.radius.powi(2) / 4.;
        for span in &self.spans {
            for (node, weight) in [
                (0.1834346424956498, 0.362683783378362),
                (0.525532409916329, 0.3137066458778873),
                (0.7966664774136267, 0.2223810344533745),
                (0.9602898564975363, 0.1012285362903763),
            ] {
                for sign in [-1., 1.] {
                    let Section { p, d, .. } = span.section((1. + sign * node) * 0.5);
                    let k = span.bend.map_or([0.; 3], |(o, _)| {
                        mul(sub(o, p), (FRAC_PI_2 / span.len).powi(2))
                    });
                    let dv = weight * span.len * PI * self.radius.powi(2) * 0.5;
                    volume += dv;
                    first = add(first, mul(sub(p, mul(k, q)), dv));
                    for i in 0..3 {
                        for j in 0..3 {
                            let delta = if i == j { 1. } else { 0. };
                            moment[i][j] += dv
                                * (p[i] * p[j]
                                    + q * (delta - d[i] * d[j] - p[i] * k[j] - k[i] * p[j]));
                        }
                    }
                }
            }
        }
        let c = mul(first, 1. / volume);
        for i in 0..3 {
            for j in 0..3 {
                moment[i][j] -= volume * c[i] * c[j];
            }
        }
        let trace = moment[0][0] + moment[1][1] + moment[2][2];
        for (i, row) in moment.iter_mut().enumerate() {
            *row = mul(*row, -1.);
            row[i] += trace;
        }
        (volume, c, moment)
    }
    pub fn mesh(&self) -> String {
        const SIDES: usize = 20;
        let mut verts = String::new();
        let mut faces = String::new();
        let mut offset = 0;
        for span in &self.spans {
            let n = if span.bend.is_some() { 7 } else { 1 };
            for j in 0..=n {
                if j == 0 && offset > 0 {
                    continue;
                }
                let s = span.section(j as f64 / n as f64);
                for i in 0..SIDES {
                    let (v, u) = (TAU * i as f64 / SIDES as f64).sin_cos();
                    for x in s.at(self.radius * u, self.radius * v) {
                        write!(verts, "{:.10} ", x * 0.001).unwrap();
                    }
                    if offset > 0 {
                        let (a, b) = (offset + i, offset + (i + 1) % SIDES);
                        write!(
                            faces,
                            "{} {} {b} {} {b} {a} ",
                            a - SIDES,
                            b - SIDES,
                            a - SIDES
                        )
                        .unwrap();
                    }
                }
                offset += SIDES;
            }
        }
        let end = offset - SIDES;
        for i in 1..SIDES - 1 {
            write!(faces, "0 {} {i} {end} {} {} ", i + 1, end + i, end + i + 1).unwrap();
        }
        format!(r#"<mesh name="conductor" inertia="convex" vertex="{verts}" face="{faces}"/>"#)
    }
    pub fn step(&self, name: &str, i: usize, pose: Placement) -> String {
        let mut f = header(name);
        f.placement = Some(pose);
        f.last += base(i);
        let mut faces = vec![];
        let mut rim = Rim::new(&mut f, self.spans[0].start, self.radius);
        faces.push(rim.cap(&mut f, self.spans[0].start, true));
        for span in &self.spans {
            let end = span.section(1.);
            let next = Rim::new(&mut f, end, self.radius);
            let Section { p, d, u } = span.start;
            let rails = [0, 1, 2, 3].map(|k| {
                let a = rim.points[k];
                let curve = if let Some((o, n)) = span.bend {
                    let center = add(o, mul(n, dot(sub(a, o), n)));
                    circle(&mut f, center, n, a)
                } else {
                    let pt = f.point(a);
                    let axis = f.direction(d);
                    let v = f.add(format!("VECTOR('',{axis},1.)"));
                    f.add(format!("LINE('',{pt},{v})"))
                };
                f.add(format!(
                    "EDGE_CURVE('',{},{},{curve},.T.)",
                    rim.ids[k], next.ids[k]
                ))
            });
            let surface = if let Some((o, n)) = span.bend {
                let frame = f.frame(o, n, sub(p, o));
                f.add(format!(
                    "TOROIDAL_SURFACE('',{frame},{:.16E},{:.16E})",
                    span.len / FRAC_PI_2,
                    self.radius
                ))
            } else {
                let frame = f.frame(p, d, u);
                f.add(format!(
                    "CYLINDRICAL_SURFACE('',{frame},{:.16E})",
                    self.radius
                ))
            };
            for k in 0..4 {
                let j = (k + 1) % 4;
                let wire = f.bound(
                    &[
                        (&rim.arcs[k], true),
                        (&rails[j], true),
                        (&next.arcs[k], false),
                        (&rails[k], false),
                    ],
                    true,
                    false,
                );
                faces.push(f.add(format!("ADVANCED_FACE('',({wire}),{surface},.T.)")));
            }
            rim = next;
        }
        faces.push(rim.cap(&mut f, self.spans.last().unwrap().section(1.), false));
        let shell = f.add(format!("CLOSED_SHELL('',({}))", faces.join(",")));
        let body = f.add(format!("MANIFOLD_SOLID_BREP('{name}',{shell})"));
        assert!(f.last < base(i + 1));
        finish(f, &body)
    }
}
fn circle(f: &mut File, o: Point, n: Point, p: Point) -> String {
    let frame = f.frame(o, n, sub(p, o));
    f.add(format!("CIRCLE('',{frame},{:.16E})", length(sub(p, o))))
}
struct Rim {
    points: [Point; 4],
    ids: [String; 4],
    arcs: [String; 4],
}
impl Rim {
    fn new(f: &mut File, s: Section, r: f64) -> Self {
        let points = [s.at(r, 0.), s.at(0., r), s.at(-r, 0.), s.at(0., -r)];
        let ids = points.map(|p| {
            let v = f.point(p);
            f.add(format!("VERTEX_POINT('',{v})"))
        });
        let arcs = [0, 1, 2, 3].map(|i| {
            let curve = circle(f, s.p, s.d, points[i]);
            f.add(format!(
                "EDGE_CURVE('',{},{},{curve},.T.)",
                ids[i],
                ids[(i + 1) % 4]
            ))
        });
        Self { points, ids, arcs }
    }
    fn cap(&self, f: &mut File, s: Section, back: bool) -> String {
        let bound = f.bound(
            &self.arcs.each_ref().map(|a| (a.as_str(), true)),
            true,
            back,
        );
        let frame = f.frame(s.p, if back { mul(s.d, -1.) } else { s.d }, s.u);
        let plane = f.add(format!("PLANE('',{frame})"));
        f.add(format!("ADVANCED_FACE('',({bound}),{plane},.T.)"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_degenerate_wires() {
        let p = [[0.; 3], [4., 0., 0.], [4., 1., 0.]];
        let up = [0., 0., 1.];
        assert!(Wire::new(&p, up, 0.5, 0.5).is_err());
        assert!(Wire::new(&p, up, 0.1, 1.1).is_err());
        assert!(Wire::new(&p, [1., 0., 0.], 0.1, 0.5).is_err());
        assert!(Wire::new(&[p[0], p[1], [5., 1., 0.]], up, 0.1, 0.5).is_err());
    }

    #[test]
    fn round_bends_share_rims_and_conserve_cross_section() {
        let p = [[0.; 3], [4., 0., 0.], [4., 3., 0.], [4., 3., -5.]];
        let wire = Wire::new(&p, [0., 0., 1.], 0.2, 0.7).unwrap();
        for pair in wire.spans.windows(2) {
            let a = pair[0].section(1.);
            let b = pair[1].section(0.);
            assert!(length(sub(a.p, b.p)) < 1e-10);
            assert!(length(sub(a.d, b.d)) < 1e-10);
            assert!(length(sub(a.u, b.u)) < 1e-10);
        }
        let (volume, _, _) = wire.properties();
        assert!((volume - PI * 0.04 * (12. - 2.8 + PI * 0.7)).abs() < 1e-10);
        assert!(length(sub(wire.spans.last().unwrap().section(1.).p, p[3])) < 1e-10);
    }
}
