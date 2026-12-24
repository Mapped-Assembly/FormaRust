//! A circular arc symmetric about local X, closed by a chain of straight
//! segments. Used for the case between port flats and the key seat.
use super::super::profile::Segment;
use super::*;
use std::fmt::Write;

pub(super) struct Blank {
    pub radius: f64,
    pub half_angle: f64,
    pub length: f64,
    /// Intermediate points from upper arc end to lower, mirrored about X.
    pub back: Vec<[f64; 2]>,
}
impl Blank {
    fn arc(&self, a: f64) -> [f64; 2] {
        [self.radius * a.cos(), self.radius * a.sin()]
    }
    fn boundary(&self, n: usize) -> Vec<[f64; 2]> {
        (0..=n)
            .map(|i| self.arc(self.half_angle * (2. * i as f64 / n as f64 - 1.)))
            .chain(self.back.iter().copied())
            .collect()
    }
    pub fn step(&self, name: &str, index: usize, pose: Placement) -> String {
        // Canonicalize libm rounding below the exchange precision so native
        // and WASM emit the same trimmed edges and product hash.
        let p: Vec<_> = self
            .boundary(4)
            .into_iter()
            .map(|v| v.map(|x| (x * 1e10).round() / 1e10))
            .collect();
        let edges: Vec<_> = p
            .iter()
            .enumerate()
            .map(|(i, &a)| Segment {
                a,
                b: p[(i + 1) % p.len()],
                center: (i < 4).then_some([0., 0.]),
            })
            .collect();
        let stock = Contour {
            x: 0.,
            y: 0.,
            w: 2. * self.radius,
            h: 2. * self.radius,
            r: self.radius,
            bottom: -self.length / 2.,
        };
        step::extrusion(name, index, stock, &edges, &[], [0.; 3], Some(pose))
    }
    // Circular sector plus the signed triangles from the origin to each chord.
    pub fn properties(&self) -> (f64, f64, Point) {
        let (r, a, t) = (self.radius, self.half_angle, self.length);
        let mut area = r * r * a;
        let mut mx = 2. * r.powi(3) * a.sin() / 3.;
        let mut xx = r.powi(4) * (a + (2. * a).sin() / 2.) / 4.;
        let mut yy = r.powi(4) * (a - (2. * a).sin() / 2.) / 4.;
        let p = self.boundary(1);
        for i in 1..p.len() {
            let [x, y] = p[i];
            let [u, v] = p[(i + 1) % p.len()];
            let s = (x * v - y * u) / 2.;
            area += s;
            mx += s * (x + u) / 3.;
            xx += s * (x * x + x * u + u * u) / 6.;
            yy += s * (y * y + y * v + v * v) / 6.;
        }
        let center = mx / area;
        xx -= area * center * center;
        let zz = area * t * t / 12.;
        (
            area * t,
            center,
            [(yy + zz) * t, (xx + zz) * t, (xx + yy) * t],
        )
    }
    pub fn mesh(&self, index: usize) -> String {
        let p = self.boundary(96);
        let n = p.len();
        let (mut verts, mut faces) = (String::new(), String::new());
        for z in [-self.length / 2., self.length / 2.] {
            for [x, y] in &p {
                write!(verts, "{} {} {} ", x / 1000., y / 1000., z / 1000.).unwrap();
            }
        }
        for i in 0..n {
            let j = (i + 1) % n;
            write!(faces, "{i} {j} {} {i} {} {} ", j + n, j + n, i + n).unwrap();
            if i > 0 && j != 0 {
                write!(faces, "0 {j} {i} {n} {} {} ", i + n, j + n).unwrap();
            }
        }
        format!(r#"<mesh name="blank_{index}" inertia="convex" vertex="{verts}" face="{faces}"/>"#)
    }
}
