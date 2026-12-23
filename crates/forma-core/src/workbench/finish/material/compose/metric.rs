//! Bounded, reusable cumulative lengths along the two parameter directions.
//! Independent of the display mesh. The exact point probe uses quadrature.
use super::*;
use crate::workbench::spline::sheet::{Surface, Trim};

const N: usize = 128;
pub(super) struct Metric {
    lengths: Vec<Pair>,
    pub trims: Vec<Trim>,
}
impl Metric {
    pub fn new(s: &Surface) -> R<Self> {
        if s.u.periodic || s.v.periodic {
            return Err("Split periodic sheets at a chart seam before baking".into());
        }
        let patch = s.patch()?;
        let trims = s.flatten(&patch)?;
        let mut lengths = vec![[0.; 2]; (N + 1) * (N + 1)];
        let mut above = vec![[0.; 3]; N + 1];
        for j in 0..=N {
            let mut prev = [0.; 3];
            for (i, up) in above.iter_mut().enumerate() {
                let [p, du, dv] = patch.jet(i as f64 / N as f64, j as f64 / N as f64);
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
        Ok(Self { lengths, trims })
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
    pub fn offset(&self, [a, b]: Pair, [u, v]: Pair) -> Pair {
        [
            self.at([u, b], 0) - self.at([a, b], 0),
            self.at([u, v], 1) - self.at([u, b], 1),
        ]
    }
    pub fn size(&self) -> Pair {
        [self.at([1., 0.5], 0), self.at([0.5, 1.], 1)]
    }
}
