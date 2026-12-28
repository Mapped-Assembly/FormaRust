//! Along a face ruling each clipping condition is quadratic or linear in
//! height. Its coefficients are polynomials in the chart parameter after
//! multiplying height by the positive half-angle denominator. Discriminants
//! mark tangencies. Pairwise resultants mark possible exchanges of order.
use super::super::events::{accumulate, isolate, product, Poly};
use super::*;
fn roots(p: Poly) -> Vec<f64> {
    isolate(p, true)
}
struct Equation {
    a: f64,
    b: Poly,
    c: Poly,
}
fn diff(a: &Poly, x: f64, b: &Poly, y: f64) -> Poly {
    let mut p = vec![];
    accumulate(&mut p, a, x);
    accumulate(&mut p, b, -y);
    p
}
impl Equation {
    fn single(&self) -> Poly {
        if self.a == 0. {
            return self.c.clone();
        }
        diff(&product(&self.b, &self.b), 1., &self.c, 4. * self.a)
    }
    fn pair(&self, other: &Self) -> Poly {
        let p = diff(
            &product(&self.b, &other.c),
            1.,
            &product(&self.c, &other.b),
            1.,
        );
        if self.a == 0. && other.a == 0. {
            return p;
        }
        let q = diff(&other.c, self.a, &self.c, other.a);
        let r = diff(&other.b, self.a, &self.b, other.a);
        diff(&product(&q, &q), 1., &product(&p, &r), 1.)
    }
}
impl Chart {
    fn equation(&self, s: Surface) -> Equation {
        let offset = sub(self.center, s.origin);
        let (den, p) = if self.radius > 0. {
            let u = mul(self.u, self.radius);
            (
                [1., 0., 1.],
                [
                    add(offset, u),
                    mul(self.v, 2. * self.radius),
                    sub(offset, u),
                ],
            )
        } else {
            ([1., 0., 0.], [offset, mul(self.u, self.width), [0.; 3]])
        };
        if s.radius == 0. {
            let slope = dot(self.z, s.axis);
            return Equation {
                a: 0.,
                b: vec![if slope.abs() < 1e-12 { 0. } else { slope }],
                c: p.map(|v| dot(v, s.axis)).to_vec(),
            };
        }
        let z = cross(self.z, s.axis);
        let q = p.map(|v| cross(v, s.axis));
        let mut c = vec![0.; 5];
        for i in 0..3 {
            for j in 0..3 {
                c[i + j] += dot(q[i], q[j]) - s.radius * s.radius * den[i] * den[j];
            }
        }
        if norm(z) < 1e-12 {
            return Equation {
                a: 0.,
                b: vec![0.],
                c,
            };
        }
        Equation {
            a: dot(z, z),
            b: q.map(|v| 2. * dot(z, v)).to_vec(),
            c,
        }
    }
    pub(super) fn events(&self, model: &Model) -> R<Vec<f64>> {
        let mut out = vec![-1., 0., 1.];
        let mut eqs = vec![];
        for (i, &s) in model.surfaces.iter().enumerate() {
            if i == self.id {
                continue;
            }
            let equation = self.equation(s);
            out.extend(roots(equation.single()));
            if equation.a != 0. || equation.b[0] != 0. {
                for q in &eqs {
                    out.extend(roots(equation.pair(q)))
                }
                eqs.push(equation);
            }
            // Split at extrema of the shared curve coordinate on this
            // cylinder. The other cylinder's extrema are tangencies above.
            if self.radius > 0. {
                if let Some(y) = parameter(model, self.id, i) {
                    let x = dot(self.u, y);
                    let v = dot(self.v, y);
                    out.extend(roots(vec![v, -2. * x, -v]));
                }
            }
        }
        // Multiple roots at quadrant seams can split by sqrt(machine
        // epsilon) in half-angle coordinates after polynomial elimination.
        for t in &mut out {
            if (*t - t.round()).abs() < 2. * f64::EPSILON.sqrt() {
                *t = t.round();
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() * self.width < EPS);
        if out.len() > 512 {
            return Err("Excessive Boolean face subdivisions".into());
        }
        Ok(out)
    }
}
