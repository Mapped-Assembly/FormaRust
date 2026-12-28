//! Free-standing spatial NURBS curves. Authored parameters stay in their
//! native knot domain, even when used as probes against normalized sheets.
use super::*;
use sheet::Axis;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::workbench) struct Curve {
    pub(in crate::workbench) axis: Axis,
    pub(in crate::workbench) controls: Vec<[f64; 4]>,
    pub(in crate::workbench) tolerance_mm: f64,
}

#[derive(Serialize)]
pub(in crate::workbench) struct Drawing {
    id: Id,
    bounds: [P; 2],
    points: Vec<P>,
    domain: [f64; 2],
}

pub(in crate::workbench) struct Path {
    pub axis: Spline,
    pub poles: Vec<[f64; 4]>,
}
impl Path {
    pub fn domain(&self) -> [f64; 2] {
        [
            self.axis.knots[self.axis.degree],
            self.axis.knots[self.poles.len()],
        ]
    }
    pub fn breaks(&self) -> Vec<f64> {
        let mut b = self.axis.knots[self.axis.degree..=self.poles.len()].to_vec();
        b.dedup();
        b
    }
    pub fn jet(&self, t: f64) -> (P, P) {
        let (i, b, d) = self.axis.jet(t);
        let (mut x, mut dx, mut w, mut dw) = ([0.; 3], [0.; 3], 0., 0.);
        for j in 0..=self.axis.degree {
            let [a, y, z, r] = self.poles[i + j];
            x = add(x, mul([a, y, z], b[j] * r));
            dx = add(dx, mul([a, y, z], d[j] * r));
            w += b[j] * r;
            dw += d[j] * r;
        }
        let point = mul(x, 1. / w);
        (point, mul(sub(dx, mul(point, dw)), 1. / w))
    }
    pub fn eval(&self, t: f64) -> R<Value> {
        let [lo, hi] = self.domain();
        if !(lo..=hi).contains(&t) {
            return Err("Parameter outside the active knot domain".into());
        }
        let (point, derivative) = self.jet(t);
        if norm(derivative) < 1e-12 {
            return Err("Singular curve tangent".into());
        }
        Ok(json!({"t":t,"point":point,"derivative":derivative,"tangent":unit(derivative)}))
    }
    pub fn bezier(points: &[P]) -> R<Self> {
        if !(2..=4).contains(&points.len())
            || points.windows(2).all(|s| norm(sub(s[1], s[0])) < 1e-10)
        {
            return Err("Use two to four Bézier controls with nonzero extent".into());
        }
        let mut knots = vec![0.; points.len()];
        knots.extend(vec![1.; points.len()]);
        Ok(Self {
            axis: Spline {
                degree: points.len() - 1,
                knots,
            },
            poles: points.iter().map(|&[x, y, z]| [x, y, z, 1.]).collect(),
        })
    }
}

fn insert(knots: &mut Vec<f64>, poles: &mut Vec<[f64; 4]>, p: usize, t: f64) {
    let end = knots.partition_point(|&x| x <= t);
    let begin = knots.partition_point(|&x| x < t);
    poles.insert(begin, poles[begin - 1]);
    for i in (end - p..begin).rev() {
        let a = poles[i - 1];
        let b = poles[i];
        let f = (t - knots[i]) / (knots[i + p] - knots[i]);
        let w = (1. - f) * a[3] + f * b[3];
        poles[i] = std::array::from_fn(|j| {
            if j == 3 {
                w
            } else {
                a[j] + (b[j] - a[j]) * f * b[3] / w
            }
        });
    }
    knots.insert(end, t);
}
impl Curve {
    pub(in crate::workbench) fn path(&self, pose: Pose) -> R<Path> {
        if !matches!(pose.mate, Mate::Free) || pose.parent != 0 {
            return Err("A curve requires free placement".into());
        }
        self.axis.basis(self.controls.len())?;
        if !(1e-5..=1000.).contains(&self.tolerance_mm)
            || self
                .controls
                .iter()
                .any(|p| !(0.001..=1000.).contains(&p[3]))
        {
            return Err("Invalid curve weight or tolerance".into());
        }
        let mut poles = vec![];
        for &[x, y, z, w] in &self.controls {
            let q = add(rotate([x, y, z], pose), [pose.x, pose.y, pose.z]);
            if q.iter().any(|v| !v.is_finite() || v.abs() > 1e6) {
                return Err("Curve outside workbench".into());
            }
            poles.push([q[0], q[1], q[2], w])
        }
        let degree = self.axis.degree;
        if self.axis.periodic {
            poles.extend_from_within(..degree)
        }
        Ok(Path {
            axis: Spline {
                degree,
                knots: self.axis.knots.clone(),
            },
            poles,
        })
    }
    pub(in crate::workbench) fn draw(&self, id: Id, pose: Pose) -> R<Drawing> {
        let path = self.path(pose)?;
        let domain = path.domain();
        let mut points = vec![path.jet(domain[0]).0];
        for w in path.breaks().windows(2) {
            let mut stack = vec![(w[0], w[1], 0)];
            while let Some((a, b, depth)) = stack.pop() {
                let start = *points.last().unwrap();
                let end = path.jet(b).0;
                let delta = sub(end, start);
                if [0.2, 0.4, 0.5, 0.6, 0.8].iter().any(|&f| {
                    norm(sub(path.jet(a + (b - a) * f).0, add(start, mul(delta, f))))
                        > self.tolerance_mm
                }) {
                    if depth >= 18 {
                        return Err("Curve subdivision limit".into());
                    }
                    let mid = (a + b) * 0.5;
                    stack.extend([(mid, b, depth + 1), (a, mid, depth + 1)]);
                } else {
                    points.push(end)
                }
                if points.len() > 4096 {
                    return Err("Curve display budget exceeded".into());
                }
            }
        }
        if points.windows(2).all(|w| norm(sub(w[1], w[0])) < 1e-10) {
            return Err("Collapsed curve".into());
        }
        if self.axis.periodic {
            *points.last_mut().unwrap() = points[0]
        }
        let bounds = bounds(&vec![points.clone()]);
        Ok(Drawing {
            id,
            bounds,
            points,
            domain,
        })
    }
    pub(in crate::workbench) fn insert(&mut self, t: f64) -> R<()> {
        let n = self.controls.len();
        let p = self.axis.degree;
        let k = &self.axis.knots;
        let [lo, hi] = self.path(Pose::default())?.domain();
        let mult = k.iter().filter(|&&x| x == t).count();
        if n >= 32 || !(lo < t && t < hi) || mult >= p || (self.axis.periodic && mult > 0) {
            return Err("Use an interior knot within the curve degree and pole limit".into());
        }
        if self.axis.periodic {
            // Refine three periods, then retain the middle period with
            // its exterior knots. This also covers both sides of the seam.
            let mut knots: Vec<_> = (0..3 * n + 2 * p + 1)
                .map(|i| k[i % n] + (i / n) as f64 * (hi - lo) - (hi - lo))
                .collect();
            let mut poles: Vec<_> = (0..3 * n + p).map(|i| self.controls[i % n]).collect();
            for x in [t - (hi - lo), t, t + (hi - lo)] {
                insert(&mut knots, &mut poles, p, x)
            }
            let first = n + 1;
            self.controls = poles[first..first + n + 1].to_vec();
            self.axis.knots = knots[first..first + n + 2 * p + 2].to_vec();
        } else {
            insert(&mut self.axis.knots, &mut self.controls, p, t)
        }
        self.axis.basis(self.controls.len())?;
        Ok(())
    }
}

pub(in crate::workbench) fn write(nodes: &[Node]) -> R<String> {
    use crate::guided::cad::step::{header, knots};
    let mut file = header("curves");
    let mut items = vec![];
    for node in nodes {
        if let Kind::Curve { curve } = &node.feature {
            let p = curve.path(node.pose)?;
            let points = p
                .poles
                .iter()
                .map(|[x, y, z, _]| {
                    file.add(format!("CARTESIAN_POINT('',({x:.16E},{y:.16E},{z:.16E}))"))
                })
                .collect::<Vec<_>>()
                .join(",");
            let (m, k) = knots(&p.axis);
            let d = p.axis.degree;
            let closed = if curve.axis.periodic { ".T." } else { ".F." };
            let s = format!("{d},({points}),.UNSPECIFIED.,{closed},.F.");
            let basis = format!("({m}),({k}),.UNSPECIFIED.");
            let entry = if p.poles.iter().all(|p| p[3] == 1.) {
                format!("B_SPLINE_CURVE_WITH_KNOTS('',{s},{basis})")
            } else {
                let weights = p
                    .poles
                    .iter()
                    .map(|v| format!("{:.16E}", v[3]))
                    .collect::<Vec<_>>()
                    .join(",");
                format!("(BOUNDED_CURVE() B_SPLINE_CURVE({s}) B_SPLINE_CURVE_WITH_KNOTS({basis}) CURVE() GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE(({weights})) REPRESENTATION_ITEM(''))")
            };
            items.push(file.add(entry));
        }
    }
    let set = file.add(format!("GEOMETRIC_CURVE_SET('',({}))", items.join(",")));
    let shape = file.add(format!(
        "GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION('',({set}),#13)"
    ));
    file.add(format!("SHAPE_DEFINITION_REPRESENTATION(#8,{shape})"));
    file.text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    Ok(file
        .text
        .replace("Forma rectangular solid, mm", "Forma NURBS curves, mm"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clamped_and_cyclic_refinement() {
        for periodic in [false, true] {
            let mut c = if periodic {
                Curve {
                    axis: Axis {
                        degree: 3,
                        periodic,
                        knots: (-3..=11).map(|i| i as f64).collect(),
                    },
                    controls: (0..8)
                        .map(|i| {
                            let a = i as f64 * std::f64::consts::FRAC_PI_4;
                            [a.cos(), a.sin(), a.cos() * a.sin(), 1. + a.sin() * 0.25]
                        })
                        .collect(),
                    tolerance_mm: 0.001,
                }
            } else {
                Curve {
                    axis: Axis {
                        degree: 2,
                        periodic,
                        knots: vec![2., 2., 2., 4., 4., 4.],
                    },
                    controls: vec![
                        [10., 0., 0., 1.],
                        [10., 10., 0., 0.5f64.sqrt()],
                        [0., 10., 0., 1.],
                    ],
                    tolerance_mm: 0.01,
                }
            };
            let base = c.path(Pose::default()).unwrap();
            let [lo, hi] = base.domain();
            if periodic {
                c.insert(0.1).unwrap();
                c.insert(7.9).unwrap()
            } else {
                c.insert(3.).unwrap();
                c.insert(3.).unwrap();
                assert!(c.insert(3.).is_err())
            }
            let modified = c.path(Pose::default()).unwrap();
            for i in 0..=100 {
                let t = lo + (hi - lo) * i as f64 / 100.;
                let (x, d) = base.jet(t);
                let (y, e) = modified.jet(t);
                assert!(norm(sub(x, y)) < 1e-10 && norm(sub(d, e)) < 1e-9);
                if !periodic {
                    assert!((norm(y) - 10.).abs() < 1e-10)
                }
            }
        }
    }
}
