//! Trace transverse saddle graphs even when no branch is an iso-curve.
//! For each interior vertex we need f=fu=fv=0, with indefinite Hessian.
//! Continuation tracks the sign of the transverse derivative along each
//! arm, preventing an exchange of roots at the saddle.
use super::graph::{eval, power, roots};
use super::*;
#[derive(Clone)]
pub(super) struct Crossings {
    grid: Vec<Vec<P>>,
    coeff: Vec<Vec<f64>>,
    sign: f64,
}
fn derivative(c: &[f64]) -> Vec<f64> {
    c.iter()
        .enumerate()
        .skip(1)
        .map(|(i, v)| i as f64 * v)
        .collect()
}
fn boundary(c: &[f64]) -> Option<Vec<f64>> {
    let roots = roots(c);
    if roots.is_empty()
        || roots.iter().any(|q| q.1 != 1)
        || eval(c, 0.).abs() < EPS
        || eval(c, 1.).abs() < EPS
    {
        return None;
    }
    Some(
        std::iter::once(0.)
            .chain(roots.into_iter().map(|q| q.0))
            .chain([1.])
            .collect(),
    )
}
impl Crossings {
    fn restrict(&self, k: usize, t: f64) -> Vec<f64> {
        if k == 0 {
            self.coeff.iter().map(|q| eval(q, t)).collect()
        } else {
            (0..self.coeff[0].len())
                .map(|j| self.coeff.iter().rev().fold(0., |v, r| v * t + r[j]))
                .collect()
        }
    }
    pub fn read(cols: &[Vec<f64>]) -> Option<Self> {
        let rows: Vec<_> = (0..cols[0].len())
            .map(|j| power(&cols.iter().map(|p| p[j]).collect::<Vec<_>>()))
            .collect();
        let coeff = (0..cols.len())
            .map(|i| rows.iter().map(|p| p[i]).collect())
            .collect();
        let mut g = Self {
            coeff,
            grid: vec![],
            sign: cols[0][0].signum(),
        };
        let [l, r, b, t] = [(0, 0.), (0, 1.), (1, 0.), (1, 1.)].map(|(k, x)| g.restrict(k, x));
        let (l, r, b, t) = (boundary(&l)?, boundary(&r)?, boundary(&b)?, boundary(&t)?);
        if l.len() != r.len() || b.len() != t.len() {
            return None;
        }
        for (i, (&x, &end)) in b.iter().zip(&t).enumerate() {
            let mut row = vec![];
            for (j, (&y, &last)) in l.iter().zip(&r).enumerate() {
                let p = if i == 0 {
                    [0., y, 0.]
                } else if i + 1 == b.len() {
                    [1., last, 0.]
                } else if j == 0 {
                    [x, 0., 0.]
                } else if j + 1 == l.len() {
                    [end, 1., 0.]
                } else {
                    g.vertex((x + end) * 0.5, (y + last) * 0.5)?
                };
                row.push(p)
            }
            g.grid.push(row)
        }
        if g.grid
            .iter()
            .any(|r| r.windows(2).any(|w| w[1][1] - w[0][1] < 1e-5))
            || g.grid
                .windows(2)
                .any(|r| r[0].iter().zip(&r[1]).any(|(a, b)| b[0] - a[0] < 1e-5))
        {
            return None;
        }
        Some(g)
    }
    fn vertex(&self, mut x: f64, mut y: f64) -> Option<P> {
        for _ in 0..20 {
            let a = self.restrict(1, y);
            let b = self.restrict(0, x);
            let (du, dv) = (derivative(&a), derivative(&b));
            let (u, v) = (eval(&du, x), eval(&dv, y));
            let xx = eval(&derivative(&du), x);
            let yy = eval(&derivative(&dv), y);
            let xy = eval(
                &derivative(
                    &self
                        .coeff
                        .iter()
                        .map(|c| eval(&derivative(c), x))
                        .collect::<Vec<_>>(),
                ),
                y,
            );
            let det = xx * yy - xy * xy;
            if det >= -1e-12 {
                return None;
            }
            if u.abs().max(v.abs()) < 1e-11 {
                return (eval(&a, x).abs() < 1e-10).then_some([x, y, 0.]);
            }
            x -= (yy * u - xy * v) / det;
            y -= (xx * v - xy * u) / det;
            if !(0.0..1.).contains(&x) || !(0.0..1.).contains(&y) {
                return None;
            }
        }
        None
    }
    pub fn shape(&self) -> [usize; 2] {
        [self.grid.len(), self.grid[0].len()]
    }
    pub fn sign(&self, i: usize, j: usize) -> f64 {
        if (i + j).is_multiple_of(2) {
            self.sign
        } else {
            -self.sign
        }
    }
    pub fn point(&self, axis: usize, line: usize, seg: usize, t: f64) -> R<P> {
        let at = |i: usize| {
            if axis == 0 {
                self.grid[i][line]
            } else {
                self.grid[line][i]
            }
        };
        let (a, b) = (at(seg), at(seg + 1));
        if t == 0. {
            return Ok(a);
        }
        if t == 1. {
            return Ok(b);
        }
        let mut p = add(a, mul(sub(b, a), t));
        let c = self.restrict(axis, p[axis]);
        let d = derivative(&c);
        let k = 1 - axis;
        let hits = roots(&c)
            .into_iter()
            .filter(|&(u, m)| m == 1 && eval(&d, u) * self.sign(seg, line) > 0.)
            .map(|r| r.0);
        p[k] = hits
            .min_by(|x, y| (x - p[k]).abs().total_cmp(&(y - p[k]).abs()))
            .ok_or("Lost saddle branch")?;
        Ok(p)
    }
}
