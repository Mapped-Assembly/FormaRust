//! Bounded, reusable cumulative lengths along the two parameter directions.
//! Independent of the display mesh. The exact point probe uses quadrature.
use super::*;
use crate::workbench::spline::sheet::{Surface, Trim};

const N: usize = 128;
pub(super) struct Metric {
    lengths: Vec<Pair>,
    pub trims: Vec<Trim>,
    pub periodic: [bool; 2],
}
impl Metric {
    pub fn new(s: &Surface) -> R<Self> {
        let periodic = [s.u.periodic, s.v.periodic];
        let patch = s.patch()?;
        let trims = s.flatten(&patch)?;
        let mut lengths = vec![[0.; 2]; (N + 1) * (N + 1)];
        let mut above = vec![[0.; 3]; N + 1];
        for j in 0..=N {
            let mut prev = [0.; 3];
            for (i, up) in above.iter_mut().enumerate() {
                let [u, v] = s.wrap([i as f64 / N as f64, j as f64 / N as f64]);
                let [p, du, dv] = patch.jet(u, v);
                if norm(crate::workbench::cross(du, dv)) < 1e-12 {
                    return Err("Singular sheet chart".into());
                }
                let k = j * (N + 1) + i;
                if i > 0 {
                    lengths[k][0] = lengths[k - 1][0] + norm(sub(p, prev));
                }
                if j > 0 {
                    lengths[k][1] = lengths[k - N - 1][1] + norm(sub(p, *up));
                }
                prev = p;
                *up = p;
            }
        }
        Ok(Self {
            lengths,
            trims,
            periodic,
        })
    }
    fn at(&self, [u, v]: Pair, d: usize) -> f64 {
        let locate = |x: f64| {
            let f = x * N as f64;
            let i = (f as usize).min(N - 1);
            (i, f - i as f64)
        };
        let (x, tx) = locate(u);
        let (y, ty) = locate(v);
        let row = |j: usize| {
            let i = j * (N + 1) + x;
            self.lengths[i][d] * (1. - tx) + self.lengths[i + 1][d] * tx
        };
        row(y) * (1. - ty) + row(y + 1) * ty
    }
    // Match anchor::length, including the negative half-turn tie break.
    fn distance(&self, start: Pair, end: Pair, d: usize) -> f64 {
        let mut delta = self.at(end, d) - self.at(start, d);
        if self.periodic[d] {
            let mut rim = start;
            rim[d] = 1.;
            delta -= ((end[d] - start[d] + 0.5).floor()) * self.at(rim, d);
        }
        delta
    }
    fn canonical(&self, mut q: Pair) -> Pair {
        for (x, periodic) in q.iter_mut().zip(self.periodic) {
            if periodic && *x == 1. {
                *x = 0.;
            }
        }
        q
    }
    pub fn offset(&self, origin: Pair, sample: Pair) -> Pair {
        let [a, b] = self.canonical(origin);
        let [u, v] = self.canonical(sample);
        [
            self.distance([a, b], [u, b], 0),
            self.distance([u, b], [u, v], 1),
        ]
    }
    pub fn edge(&self, sample: Pair, [w, h]: Pair) -> f64 {
        let [u, v] = self.canonical(sample);
        let mut d = f64::INFINITY;
        if !self.periodic[0] {
            d = d.min(u.min(1. - u) * w);
        }
        if !self.periodic[1] {
            d = d.min(v.min(1. - v) * h);
        }
        for t in &self.trims {
            for (a, b) in t.points.iter().zip(t.points.iter().cycle().skip(1)) {
                let i = (b[0] - a[0]) * w;
                let j = (b[1] - a[1]) * h;
                let copies = |p| if p { -1..=1 } else { 0..=0 };
                for du in copies(self.periodic[0]) {
                    for dv in copies(self.periodic[1]) {
                        let x = (u + f64::from(du) - a[0]) * w;
                        let y = (v + f64::from(dv) - a[1]) * h;
                        let k = ((x * i + y * j) / (i * i + j * j)).clamp(0., 1.);
                        d = d.min((x - k * i).hypot(y - k * j));
                    }
                }
            }
        }
        // A closed untrimmed chart has no wear edge. Use a finite sentinel.
        d.min(f64::MAX)
    }
    pub fn size(&self) -> Pair {
        [self.at([1., 0.5], 0), self.at([0.5, 1.], 1)]
    }
}
