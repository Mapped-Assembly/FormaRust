//! One Boehm insertion along a clamped tensor-product direction.
use super::*;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::workbench) enum Direction {
    U,
    V,
}

impl Patch {
    pub(in crate::workbench) fn insert_knot(&mut self, axis: Direction, t: f64) -> R<()> {
        // Closed sweep charts have different seam and multiplicity rules.
        self.validate()?;
        let along_u = matches!(axis, Direction::U);
        let spline = if along_u { &self.u } else { &self.v };
        let p = spline.degree;
        let k = &spline.knots;
        let count = k.len() - p - 1;
        if count >= 16 {
            return Err("Refinement would exceed 16 controls in this direction".into());
        }
        if !(0. < t && t < 1.) || k.iter().any(|&x| x != t && (x - t).abs() < 1e-9) {
            return Err("Use an interior knot at least 1e-9 from other distinct knots".into());
        }
        self.refine_clamped(axis, t)?;
        self.validate()
    }

    // Internal Bézier extraction may exceed the authoring pole limit.
    // The caller validates the input chart and supplies an interior knot.
    pub(in crate::workbench) fn refine_clamped(&mut self, axis: Direction, t: f64) -> R<()> {
        let along_u = matches!(axis, Direction::U);
        let spline = if along_u { &self.u } else { &self.v };
        let p = spline.degree;
        let k = &spline.knots;
        let end = k.partition_point(|&x| x <= t);
        let mult = end - k.partition_point(|&x| x < t);
        if mult >= p {
            return Err("Interior knot multiplicity cannot exceed the degree".into());
        }

        // For a fixed transverse control, blend in homogeneous coordinates.
        // Equal coordinates stay bit-identical, including flat STEP rims.
        let control = |i: usize, j: usize| {
            let get = |a: usize| {
                if along_u {
                    self.net[a][j]
                } else {
                    self.net[j][a]
                }
            };
            if i < end - p {
                return get(i);
            }
            if i >= end - mult {
                return get(i - 1);
            }
            let (a, b) = (get(i - 1), get(i));
            let alpha = (t - k[i]) / (k[i + p] - k[i]);
            let w = a[3] + alpha * (b[3] - a[3]);
            let f = alpha * b[3] / w;
            let blend = |n: usize| a[n] + f * (b[n] - a[n]);
            [blend(0), blend(1), blend(2), w]
        };
        let m = self.net.len() + usize::from(along_u);
        let n = self.net[0].len() + usize::from(!along_u);
        let net = (0..m)
            .map(|i| {
                (0..n)
                    .map(|j| {
                        if along_u {
                            control(i, j)
                        } else {
                            control(j, i)
                        }
                    })
                    .collect()
            })
            .collect();
        let spline = if along_u { &mut self.u } else { &mut self.v };
        spline.knots.insert(end, t);
        self.net = net;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_circle_keeps_radius_tangents_and_normals_at_repeated_knots() {
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let a = 10. * w;
        let mut patch = Patch {
            u: Spline {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
            },
            v: Spline {
                degree: 1,
                knots: vec![0., 0., 1., 1.],
            },
            net: [(-a, a, 1.), (0., 2. * a, w), (a, a, 1.)]
                .map(|(x, z, b)| vec![[x, 0., z, b], [x, 12., z, b]])
                .to_vec(),
            steps: 12,
        };
        let original = patch.clone();
        for t in [0.5, 0.25, 0.5, 0.875] {
            patch.insert_knot(Direction::U, t).unwrap();
        }
        patch.insert_knot(Direction::V, 0.3).unwrap();
        for i in 0..=64 {
            for v in [0., 0.3, 0.65, 1.] {
                let u = i as f64 / 64.;
                let [p, du, dv] = patch.jet(u, v);
                assert!((p[0].hypot(p[2]) - 10.).abs() < 1e-12);
                assert!((p[1] - 12. * v).abs() < 1e-12);
                assert!(norm(sub(unit(cross(du, dv)), [p[0] / 10., 0., p[2] / 10.])) < 1e-12);
                for (before, after) in original.jet(u, v).into_iter().zip([p, du, dv]) {
                    assert!(norm(sub(before, after)) < 1e-11);
                }
            }
        }
    }
}
