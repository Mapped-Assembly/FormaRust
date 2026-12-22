//! STEP trims. A single radical is a conic. Two independent radicals
//! require a bounded approximation, with a Bernstein residual enclosure
//! over each entire cubic span, not a check at selected sample points.
use super::*;
use shell::Curve;
const CHOOSE: [f64; 7] = [1., 6., 15., 20., 15., 6., 1.];
fn controls(f: impl Fn(f64) -> f64) -> [f64; 4] {
    let (a, b, c, d) = (f(0.), f(1. / 3.), f(2. / 3.), f(1.));
    [
        a,
        (-5. * a + 18. * b - 9. * c + 2. * d) / 6.,
        (2. * a - 9. * b + 18. * c - 5. * d) / 6.,
        d,
    ]
}
fn square(p: [f64; 4]) -> [f64; 7] {
    let mut out = [0.; 7];
    let q = [p[0], 3. * p[1], 3. * p[2], p[3]];
    for i in 0..4 {
        for j in 0..4 {
            out[i + j] += q[i] * q[j] / CHOOSE[i + j]
        }
    }
    out
}
impl Rail {
    fn fit(&self, base: f64, span: f64, a: f64, b: f64, out: &mut Vec<P>) -> R<()> {
        if out.len() > 12000 || b - a < 1e-9 {
            return Err("Cannot bound STEP intersection within 0.000001 mm".into());
        }
        // Quadratic station slows to rest at the radical endpoint.
        let t = |x: f64| base + span * (a + (b - a) * x).powi(2);
        let tc = controls(t);
        let mut pts = tc.map(|v| add(self.p, mul(self.v, v)));
        let mut error = 0.;
        for &(r, d) in &self.terms {
            // Evaluate (t-mid)^2-r^2 as 2*sign*r*delta+delta^2
            // near a pole to avoid catastrophic cancellation.
            let sign = if t(0.5) > r.mid { 1. } else { -1. };
            // Subtract the pole before restricting the quadratic. Forming
            // large absolute controls first loses the tiny offset at t=0.
            let mut offset = base - (r.mid + sign * r.r);
            if offset.abs() <= 8. * f64::EPSILON * (1. + r.mid.abs() + r.r) {
                offset = 0.
            }
            let delta = controls(|x| offset + span * (a + (b - a) * x).powi(2));
            let root = |x: f64| {
                let d = offset + span * (a + (b - a) * x).powi(2);
                (-d * (2. * sign * r.r + d)).max(0.).sqrt()
            };
            let c = controls(root);
            let mut residual = square(c);
            let mut linear = [0.; 7];
            let k = [1., 3., 3., 1.];
            for i in 0..4 {
                for j in 0..4 {
                    linear[i + j] += k[i] * k[j] * delta[i] / CHOOSE[i + j]
                }
            }
            for (i, z) in square(delta).iter().enumerate() {
                residual[i] += z + 2. * r.r * sign * linear[i];
            }
            let max = residual.iter().map(|v| v.abs()).fold(0., f64::max);
            let low = c.into_iter().fold(f64::INFINITY, f64::min);
            let lower = low + c[0].min(c[3]);
            error += norm(d)
                * if lower > 0. {
                    max / lower
                } else {
                    max.sqrt() + 2. * (-low).max(0.)
                };
            for (p, v) in pts.iter_mut().zip(c) {
                *p = add(*p, mul(d, v))
            }
        }
        if error < TOL * 0.5 {
            out.extend_from_slice(&pts[usize::from(!out.is_empty())..]);
            return Ok(());
        }
        let mid = (a + b) * 0.5;
        self.fit(base, span, a, mid, out)?;
        self.fit(base, span, mid, b, out)
    }
    pub(super) fn curve(&self, lo: f64, hi: f64, strict: bool) -> R<Curve> {
        match self.terms.as_slice() {
            [] => Ok(Curve::Line),
            &[(r, d)] => {
                // Principal axes of the affine image of a unit circle.
                let center = add(self.p, mul(self.v, r.mid));
                let a = mul(self.v, r.r);
                let b = mul(d, r.r);
                let (s, c) = (0.5 * (2. * dot(a, b)).atan2(dot(a, a) - dot(b, b))).sin_cos();
                let u = add(mul(a, c), mul(b, s));
                let v = sub(mul(b, c), mul(a, s));
                let normal = unit(cross(b, a));
                Ok(Curve::Conic {
                    center,
                    normal,
                    major: u,
                    minor: norm(v),
                })
            }
            _ if strict => {
                let reason =
                    "Exact Boolean needs a non-conic trim. Clear Exact only for bounded curves.";
                Err(reason.into())
            }
            _ => {
                let mid = (lo + hi) / 2.;
                let (mut a, mut b) = (vec![], vec![]);
                self.fit(lo, mid - lo, 0., 1., &mut a)?;
                self.fit(hi, mid - hi, 0., 1., &mut b)?;
                a.extend(b.into_iter().rev().skip(1));
                Ok(Curve::Cubic(a))
            }
        }
    }
}
