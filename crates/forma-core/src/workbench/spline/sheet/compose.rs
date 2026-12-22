//! Exact homogeneous composition on each knot span. De Boor blends
//! Bernstein polynomials instead of scalar controls. The common positive
//! denominator cancels when the resulting 4D curve is dehomogenized.
use super::curve::Arc;
use super::*;
type H = [f64; 4];
type Poly = Vec<H>;

fn choose(n: usize, k: usize) -> f64 {
    (1..=k).fold(1., |c, i| c * (n + 1 - i) as f64 / i as f64)
}
fn blend(a: &Poly, b: &Poly, factors: &[[f64; 2]]) -> Poly {
    let (n, m) = (a.len() - 1, factors.len() - 1);
    let mut out = vec![[0.; 4]; m + n + 1];
    for i in 0..=n {
        for (j, &[s, t]) in factors.iter().enumerate() {
            let w = choose(n, i) * choose(m, j) / choose(n + m, i + j);
            for k in 0..4 {
                out[i + j][k] += w * (s * a[i][k] + t * b[i][k]);
            }
        }
    }
    out
}
fn compose(axis: &Spline, start: usize, c: &[P], i: usize, mut d: Vec<Poly>) -> Poly {
    let k = &axis.knots;
    let p = axis.degree;
    for r in 1..=p {
        for j in (r..=p).rev() {
            let lo = k[start + j];
            let hi = k[start + j + p + 1 - r];
            let factors: Vec<_> = c
                .iter()
                .map(|v| {
                    [
                        (hi * v[2] - v[i]) / (hi - lo),
                        (v[i] - lo * v[2]) / (hi - lo),
                    ]
                })
                .collect();
            d[j] = blend(&d[j - 1], &d[j], &factors);
        }
    }
    d.pop().unwrap()
}
impl Arc {
    fn restrict(self, a: f64, b: f64) -> Vec<P> {
        let first = [self.0[0], self.0[1], 1.];
        let end = [self.2[0], self.2[1], 1.];
        let mix = |x, y, t| add(mul(x, 1. - t), mul(y, t));
        if let Some([x, y, w]) = self.1 {
            let mid = [x * w, y * w, w];
            let blossom = |s, t| mix(mix(first, mid, s), mix(mid, end, s), t);
            vec![blossom(a, a), blossom(a, b), blossom(b, b)]
        } else {
            vec![mix(first, end, a), mix(first, end, b)]
        }
    }
    pub(super) fn lift(self, p: &Patch) -> R<(Spline, Vec<H>)> {
        let mut breaks = vec![0., 1.];
        for (i, s) in [&p.u, &p.v].iter().enumerate() {
            for &k in &s.knots {
                if k > 0. && k < 1. {
                    breaks.extend(
                        self.roots(i, k)
                            .into_iter()
                            .filter(|t| *t > 1e-12 && *t < 1. - 1e-12),
                    );
                }
            }
        }
        breaks.sort_by(f64::total_cmp);
        breaks.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
        let degree = (p.u.degree + p.v.degree) * if self.1.is_some() { 2 } else { 1 };
        let mut knots = vec![0.];
        let mut net = vec![];
        for pair in breaks.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let q = self.eval((a + b) * 0.5);
            let c = self.restrict(a, b);
            let span = |axis: &Spline, x| {
                axis.knots
                    .partition_point(|&t| t <= x)
                    .min(axis.knots.len() - axis.degree - 1)
                    - 1
                    - axis.degree
            };
            let (u, v) = (span(&p.u, q[0]), span(&p.v, q[1]));
            let rows = (v..=v + p.v.degree)
                .map(|j| {
                    let col = (u..=u + p.u.degree)
                        .map(|i| {
                            let [x, y, z, w] = p.net[i][j];
                            vec![[x * w, y * w, z * w, w]]
                        })
                        .collect();
                    compose(&p.u, u, &c, 0, col)
                })
                .collect();
            let segment = compose(&p.v, v, &c, 1, rows);
            knots.extend(std::iter::repeat_n(a, degree));
            for [x, y, z, w] in segment.into_iter().skip(usize::from(a > 0.)) {
                if w <= 0. || !w.is_finite() {
                    return Err("Ill-conditioned STEP edge".into());
                }
                net.push([x / w, y / w, z / w, w]);
            }
        }
        knots.extend(std::iter::repeat_n(1., degree + 1));
        Ok((Spline { degree, knots }, net))
    }
}
