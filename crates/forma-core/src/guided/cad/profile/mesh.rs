//! Display tessellation only. STEP curves and mass properties remain analytic.
use super::{Contour, Point, Profile};
use std::collections::BTreeMap;
use std::fmt::Write;
type XY = [f64; 2];
struct Ring {
    points: Vec<XY>,
    bottom: f64,
}
impl Ring {
    fn new(contour: Contour) -> Self {
        let mut points = vec![];
        for edge in contour.edges() {
            points.push(edge.a);
            if let Some([x, y]) = edge.center {
                let (u, v) = (edge.a[0] - x, edge.a[1] - y);
                let n = if contour.r > 30. { 32 } else { 16 };
                for i in 1..n {
                    let (s, c) = (std::f64::consts::FRAC_PI_2 * i as f64 / n as f64).sin_cos();
                    points.push([x + c * u - s * v, y + s * u + c * v])
                }
            }
        }
        Self {
            points,
            bottom: contour.bottom,
        }
    }
    fn edges(&self) -> impl Iterator<Item = (XY, XY)> + '_ {
        self.points
            .iter()
            .copied()
            .zip(self.points.iter().copied().cycle().skip(1))
    }
}
#[derive(Default)]
struct Mesh {
    ids: BTreeMap<[i64; 3], usize>,
    verts: String,
    faces: String,
}
impl Mesh {
    fn vertex(&mut self, p: Point) -> usize {
        let key = p.map(|v| (v * 1e7).round() as i64);
        let next = self.ids.len();
        *self.ids.entry(key).or_insert_with(|| {
            for v in p {
                write!(self.verts, "{:.10} ", v * 0.001).unwrap()
            }
            next
        })
    }
    fn quad(&mut self, p: [Point; 4], reverse: bool) {
        let [a, b, c, d] = p.map(|p| self.vertex(p));
        for (u, v) in [(b, c), (c, d)] {
            if a != u && a != v && u != v {
                let (x, y) = if reverse { (v, u) } else { (u, v) };
                write!(self.faces, "{a} {x} {y} ").unwrap()
            }
        }
    }
    // Between successive vertex ordinates no boundary crosses another. Pair
    // sorted intersections by the even/odd rule to preserve holes in both caps.
    fn cap(&mut self, rings: &[&Ring], z: f64, reverse: bool) -> Result<(), String> {
        let mut levels = rings
            .iter()
            .flat_map(|r| r.points.iter().map(|p| p[1]))
            .collect::<Vec<_>>();
        levels.sort_by(f64::total_cmp);
        levels.dedup_by(|a, b| (*a - *b).abs() < 1e-8);
        for band in levels.windows(2) {
            let (a, b) = (band[0], band[1]);
            let mid = 0.5 * (a + b);
            let mut edges = vec![];
            for (p, q) in rings.iter().flat_map(|r| r.edges()) {
                if (p[1] > mid) == (q[1] > mid) {
                    continue;
                }
                let at = |y| p[0] + (y - p[1]) * (q[0] - p[0]) / (q[1] - p[1]);
                edges.push([at(mid), at(a), at(b)]);
            }
            if edges.len() % 2 != 0 {
                return Err("Open cap in profile tessellation".into());
            }
            edges.sort_by(|a, b| a[0].total_cmp(&b[0]));
            for pair in edges.as_chunks::<2>().0 {
                let (l, r) = (pair[0], pair[1]);
                self.quad(
                    [[l[1], a, z], [r[1], a, z], [r[2], b, z], [l[2], b, z]],
                    reverse,
                );
            }
        }
        Ok(())
    }
}
impl Profile {
    pub(in crate::guided::cad) fn mesh(&self, index: usize) -> Result<String, String> {
        let outer = Ring::new(self.stock);
        let top = -outer.bottom;
        let mut mesh = Mesh::default();
        let tools = self.cuts.iter().copied().map(Ring::new).collect::<Vec<_>>();
        let rows = std::iter::once(&outer).chain(&tools).collect::<Vec<_>>();
        mesh.cap(&rows, top, false)?;
        let base = rows
            .iter()
            .copied()
            .filter(|r| r.bottom == outer.bottom)
            .collect::<Vec<_>>();
        mesh.cap(&base, outer.bottom, true)?;
        for (i, r) in rows.iter().enumerate() {
            let z = r.bottom;
            if z != outer.bottom {
                mesh.cap(&[r], z, false)?
            }
            for ([x, y], [u, v]) in r.edges() {
                mesh.quad([[x, y, z], [u, v, z], [u, v, top], [x, y, top]], i > 0);
            }
        }
        Ok(format!(
            r#"<mesh name="profile_{index}" inertia="convex" vertex="{}" face="{}"/>"#,
            mesh.verts, mesh.faces
        ))
    }
}

impl super::super::turning::Section {
    pub(in crate::guided::cad) fn mesh(&self, index: usize) -> Result<String, String> {
        let mut mesh = Mesh::default();
        let unit: Vec<_> = (0..96)
            .map(|i| (std::f64::consts::TAU * i as f64 / 96.).sin_cos())
            .collect();
        let ring = |r: f64, bottom| Ring {
            bottom,
            points: unit.iter().map(|(s, c)| [r * c, r * s]).collect(),
        };
        for (i, ([r, h], [s, k])) in self.segments().enumerate() {
            let a = ring(r, h);
            let b = ring(s, k);
            if Some(i) == self.deck {
                let cuts = self
                    .holes
                    .iter()
                    .copied()
                    .map(Ring::new)
                    .collect::<Vec<_>>();
                let bounds = [&a, &b].into_iter().chain(&cuts).collect::<Vec<_>>();
                mesh.cap(&bounds, h, false)?;
                for cut in &cuts {
                    let z = cut.bottom;
                    mesh.cap(&[cut], z, false)?;
                    for ([x, y], [u, v]) in cut.edges() {
                        mesh.quad([[x, y, z], [u, v, z], [u, v, h], [x, y, h]], true);
                    }
                }
            } else {
                for (([x, y], [u, v]), ([l, m], [j, t])) in a.edges().zip(b.edges()) {
                    mesh.quad([[x, y, h], [u, v, h], [j, t, k], [l, m, k]], false);
                }
            }
        }
        Ok(format!(
            r#"<mesh name="turned_{index}" inertia="convex" vertex="{}" face="{}"/>"#,
            mesh.verts, mesh.faces
        ))
    }
}
