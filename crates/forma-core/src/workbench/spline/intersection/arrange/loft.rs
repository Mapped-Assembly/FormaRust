//! Exact rational graphs for the moving half-planes of a certified convex loft.
use super::*;

impl Program {
    pub(in crate::workbench) fn twisted(id: Id, rings: &[Face; 2], height: f64) -> Option<Self> {
        let [low, high] = rings;
        if low.len() > 28 || height <= EPS {
            return None;
        }
        let mut surfaces = vec![];
        let center = low[0];
        let radius = rings
            .iter()
            .flatten()
            .map(|&p| norm(sub(p, center)))
            .fold(0., f64::max);
        for index in 0..low.len() {
            let j = (index + 1) % low.len();
            let origin = low[index];
            let shift = sub(high[index], origin);
            let a = sub(low[j], origin);
            let b = sub(high[j], high[index]);
            if dot(a, b) <= 0. {
                return None;
            }
            let x = unit(add(unit(a), unit(b)));
            let z = cross(x, BASIS[2]);
            // Projected edge length D stays positive. At a fixed chart
            // coordinate u, the normal displacement multiplied by D is
            // quadratic in t. Convert midpoint samples to Bernstein poles.
            let d0 = dot(a, x);
            let d1 = dot(b, x);
            let dm = (d0 + d1) * 0.5;
            let net = [-2. * radius, 2. * radius]
                .map(|u| {
                    let numerator = |t| {
                        let edge = add(a, mul(sub(b, a), t));
                        t * dot(shift, z) * dot(edge, x) + (u - t * dot(shift, x)) * dot(edge, z)
                    };
                    let (p, q) = (numerator(0.), numerator(1.));
                    vec![
                        [u, 0., p / d0, d0 / dm],
                        [
                            u,
                            height * d0 / (2. * dm),
                            (2. * numerator(0.5) - 0.5 * (p + q)) / dm,
                            1.,
                        ],
                        [u, height, q / d1, d1 / dm],
                    ]
                })
                .to_vec();
            let sheet = Some(Patch {
                u: Spline {
                    degree: 1,
                    knots: vec![0., 0., 1., 1.],
                },
                v: Spline {
                    degree: 2,
                    knots: vec![0., 0., 0., 1., 1., 1.],
                },
                net,
                steps: 16,
            });
            surfaces.push(Support {
                origin,
                axes: [x, BASIS[2], z],
                sheet,
                radius: 0.,
                affine: (d0 - d1).abs() < 1e-14 * dm,
                id,
                index,
            });
        }
        for (h, sign) in [(0., -1.), (height, 1.)] {
            surfaces.push(Support {
                origin: [0., 0., h],
                axes: axes(mul(BASIS[2], sign)),
                sheet: None,
                radius: 0.,
                affine: false,
                id,
                index: surfaces.len(),
            });
        }
        let expr = (0..surfaces.len()).fold(Expr::Constant(true), |e, i| {
            e.join(Mode::Intersect, Expr::Half(i))
        });
        Some(Self {
            surfaces,
            expr,
            center,
            radius,
        })
    }
}
