//! Certify the XY projection of a validated rectangular graph patch.
//! Its boundary maps once around the rectangle. A strictly positive
//! Jacobian on every closed knot span rules out interior folds.
use super::*;

type Grid = Vec<Vec<f64>>;

fn choose(n: usize, k: usize) -> f64 {
    (1..=k).fold(1., |v, i| v * (n + 1 - i) as f64 / i as f64)
}

// Let H = (w*x,w*y,w) in homogeneous Bernstein form. The projected
// Jacobian is det(H,H_u,H_v)/w³. Multiplying each derivative by t(1-t)
// replaces its basis derivative with (index - degree*t) times the basis.
// The terms proportional to H vanish. Cauchy-Binet then gives one term
// per triple of poles, weighted by its signed index and XY triangle areas.
// Cancel u(1-u)v(1-v) by reducing each summed index by one and degree by two.
fn coefficients(patch: &Patch, row: usize, column: usize) -> Grid {
    let (p, q) = (patch.u.degree, patch.v.degree);
    let mut points = vec![];
    for i in 0..=p {
        for j in 0..=q {
            let [x, y, _, w] = patch.net[row + i][column + j];
            points.push((i, j, x, y, w * choose(p, i) * choose(q, j)));
        }
    }
    let mut g = vec![vec![0.; 3 * q - 1]; 3 * p - 1];
    for (a, &(i, j, x, y, w)) in points.iter().enumerate() {
        for (b, &(k, l, s, t, r)) in points.iter().enumerate().skip(a + 1) {
            for &(m, n, u, v, h) in &points[b + 1..] {
                let index =
                    (k - i) as f64 * (n as f64 - j as f64) - (m - i) as f64 * (l as f64 - j as f64);
                if index == 0. {
                    continue;
                }
                let left = (s - x) * (v - y);
                let right = (u - x) * (t - y);
                let factor = index * w * r * h;
                // Reserve roundoff margin for cancellation in the triple sum.
                let margin = 1e-11 * factor.abs() * (left.abs() + right.abs());
                g[i + k + m - 1][j + l + n - 1] += factor * (left - right) - margin;
            }
        }
    }
    for (i, row) in g.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v /= choose(3 * p - 2, i) * choose(3 * q - 2, j);
        }
    }
    g
}

fn positive_grid(g: &Grid, depth: usize, left: &mut usize) -> bool {
    if *left == 0 {
        return false;
    }
    *left -= 1;
    if g.iter().flatten().all(|&v| v.is_finite() && v > 0.) {
        return true;
    }
    if depth == 0
        || [0, g.len() - 1]
            .iter()
            .any(|&i| [0, g[0].len() - 1].iter().any(|&j| g[i][j] <= 0.))
    {
        return false;
    }
    // Midpoint subdivision transposes the net, alternating directions.
    contact::split(g)
        .iter()
        .all(|part| positive_grid(part, depth - 1, left))
}

impl Patch {
    pub(in crate::workbench) fn check_projection(&self) -> R<()> {
        let mut patch = self.clone();
        for (axis, spline) in [(Direction::U, &self.u), (Direction::V, &self.v)] {
            let mut knots = spline.knots.clone();
            knots.dedup();
            for &t in &knots[1..knots.len() - 1] {
                let mult = spline.knots.iter().filter(|&&k| k == t).count();
                for _ in mult..spline.degree {
                    patch.refine_clamped(axis, t)?;
                }
            }
        }
        let mut left = 8192;
        for i in (0..patch.net.len() - 1).step_by(self.u.degree) {
            for j in (0..patch.net[0].len() - 1).step_by(self.v.degree) {
                if !positive_grid(&coefficients(&patch, i, j), 40, &mut left) {
                    return Err("Folded STEP roof projection or unresolved orientation".into());
                }
            }
        }
        Ok(())
    }
}

#[test]
fn step_projection_coefficients_match_rational_derivatives() {
    let axis = |degree| Spline {
        degree,
        knots: [vec![0.; degree + 1], vec![1.; degree + 1]].concat(),
    };
    let patch = Patch {
        u: axis(2),
        v: axis(3),
        net: (0..3)
            .map(|i| {
                (0..4)
                    .map(|j| {
                        [
                            i as f64 - 10.,
                            j as f64 + 8.,
                            5.,
                            1. + ((i + 3 * j) % 5) as f64,
                        ]
                    })
                    .collect()
            })
            .collect(),
        steps: 12,
    };
    patch.validate().unwrap();
    let g = coefficients(&patch, 0, 0);
    let eval = |g: &Grid, u: f64, v: f64| {
        let a = axis(g.len() - 1).basis(u);
        let b = axis(g[0].len() - 1).basis(v);
        g.iter()
            .zip(a)
            .map(|(row, x)| x * row.iter().zip(&b).map(|(c, y)| c * y).sum::<f64>())
            .sum::<f64>()
    };
    let weights = patch
        .net
        .iter()
        .map(|r| r.iter().map(|p| p[3]).collect())
        .collect();
    for u in [0., 0.23, 0.62, 1.] {
        for v in [0., 0.15, 0.8, 1.] {
            let [_, du, dv] = patch.jet(u, v);
            let expected = cross(du, dv)[2] * eval(&weights, u, v).powi(3);
            assert!((eval(&g, u, v) - expected).abs() < 1e-9 * expected.abs());
        }
    }
}
