//! Tangent circular chains on coaxial steps, through bores and bosses.
//! Work in the oriented radius/height section before revolving the rails.
use super::*;
pub(super) struct Profile {
    center: P,
    points: Vec<P>,
    outer_len: usize,
}
fn radial(r: f64, z: f64) -> P {
    [r, 0., z]
}
fn spoke(i: usize) -> P {
    [BASIS[0], BASIS[1], [-1., 0., 0.], [0., -1., 0.]][i % 4]
}
impl Profile {
    pub fn read(stock: &Solid) -> Option<Self> {
        let center = stock.layers.first()?.loops.first()?.first()?.center?;
        let mut outer = vec![];
        let mut inner = vec![];
        let mut previous: Option<(f64, f64, f64)> = None;
        for l in &stock.layers {
            let mut radii = [0.; 2];
            for w in &l.loops {
                let e = w[0];
                if w.iter().any(|a| {
                    a.center.is_none_or(|c| norm(sub(c, center)) > EPS)
                        || a.ccw != e.ccw
                        || (a.radius() - e.radius()).abs() > EPS
                }) {
                    return None;
                }
                let k = usize::from(!e.ccw);
                if radii[k] != 0. {
                    return None;
                }
                radii[k] = e.radius();
            }
            let [r, h] = radii;
            if r - h < EPS {
                return None;
            }
            if let Some((z, a, b)) = previous {
                if (z - l.lo).abs() > EPS || r.min(a) - h.max(b) < EPS {
                    return None;
                }
            }
            previous = Some((l.hi, r, h));
            for (path, x) in [(&mut outer, r), (&mut inner, h)] {
                let p = radial(x, l.lo);
                if path.last().is_some_and(|&q| norm(sub(p, q)) < EPS) {
                    path.pop();
                } else {
                    path.push(p)
                }
                path.push(radial(x, l.hi));
            }
        }
        let outer_len = outer.len();
        outer.extend(inner.into_iter().rev());
        Some(Self {
            center,
            points: outer,
            outer_len,
        })
    }
    fn point(&self, i: usize) -> P {
        self.points[i % self.points.len()]
    }
    fn world(&self, p: P, d: P) -> P {
        add(self.center, add(mul(d, p[0]), mul(BASIS[2], p[2])))
    }
    fn quarter(&self, [p, q]: [P; 2], i: usize, varying: bool) -> Rail {
        let (a, b) = (spoke(i), spoke(i + 1));
        if !varying {
            return arc(self.world(p, a), self.world(p, add(a, b)), self.world(p, b));
        }
        // The radius varies as (1-cos(theta))/2, returning smoothly to
        // its start value. Multiply two quadratic Bernstein polynomials
        // in homogeneous coordinates to preserve the moving trim exactly.
        let d = [a, add(a, b), b];
        let w = [1., W, 1.];
        let bin = [1., 2., 1.];
        let mut net = [[0.; 4]; 5];
        for j in 0..3 {
            let section = add(p, mul(sub(q, p), (1. - d[j][0]) * 0.5));
            for k in 0..3 {
                let factor = bin[j] * bin[k] * w[j] * w[k] / [1., 4., 6., 4., 1.][j + k];
                let v = self.world(section, d[k]);
                let row = &mut net[j + k];
                for m in 0..3 {
                    row[m] += factor * v[m]
                }
                row[3] += factor;
            }
        }
        net.map(|v| pole(mul(xyz(v), 1. / v[3]), v[3])).to_vec()
    }
    pub fn targets(&self, stock: &Solid, list: &mut Picks) {
        let shape: String = (0..self.points.len())
            .map(|i| {
                let [x, _, z] = sub(self.point(i + 1), self.point(i));
                if x > EPS {
                    '>'
                } else if x < -EPS {
                    '<'
                } else if z > 0. {
                    'u'
                } else {
                    'd'
                }
            })
            .collect();
        // Include both cap directions, but only the steps on this wall.
        // Walk the outside upwards and the bore downwards. The leading
        // cap also distinguishes these keys from old full contours.
        let outside = format!(">{}", &shape[..self.outer_len]);
        let bore = &shape[self.outer_len - 1..];
        for (i, &p) in self.points.iter().enumerate() {
            if p[0] < EPS {
                continue;
            }
            let path: Vec<_> = (0..=64)
                .map(|k| {
                    let (s, c) = (std::f64::consts::TAU * k as f64 / 64.).sin_cos();
                    stock.world(self.world(p, [c, s, 0.]))
                })
                .collect();
            let (wall, station) = if i < self.outer_len {
                (outside.as_str(), i + 1)
            } else {
                (bore, i + 1 - self.outer_len)
            };
            list.legacy.insert(RIM + i, format!("rim/{shape}/{i}"));
            list.push(RIM + i, format!("rim/{wall}/{station}"), &path)
        }
    }
    fn check(&self, i: usize, radii: [f64; 2]) -> R<()> {
        let r = radii[0].max(radii[1]);
        let n = self.points.len();
        let p = self.point(i);
        let (a, b) = (sub(self.point(i + n - 1), p), sub(self.point(i + 1), p));
        if r + EPS >= norm(a).min(norm(b)) {
            return Err("Radius reaches the next wall or cap".into());
        }
        let (a, b) = (unit(a), unit(b));
        if dot(a, b).abs() > EPS {
            return Err("Expected a right angle between wall and cap".into());
        }
        // A nonincident wall entering the swept corner square would
        // intersect the fillet or leave an isolated sliver.
        let c = add(p, mul(add(a, b), r));
        for j in 0..n {
            if i == j || i == (j + 1) % n {
                continue;
            }
            let (u, v) = (self.point(j), self.point(j + 1));
            if [0, 2].iter().all(|&k| {
                u[k].min(v[k]) <= p[k].max(c[k]) + EPS && u[k].max(v[k]) >= p[k].min(c[k]) - EPS
            }) {
                return Err("Radius collides with a neighboring profile edge".into());
            }
        }
        Ok(())
    }

    pub fn blend(&self, laws: &Laws) -> R<Shell> {
        // Keep the same angular basis on both sides of every trimmed rail.
        let varying = laws.values().any(|r| r[0] != r[1]);
        let n = self.points.len();
        let mut shell = Shell::default();
        let mut start: Vec<_> = self.points.iter().map(|&p| [p; 2]).collect();
        let mut end = start.clone();
        for (&key, &radii) in laws {
            let i = key - RIM;
            self.check(i, radii)
                .map_err(|e| format!("Rim {key}: {e}"))?;
            let p = self.point(i);
            let offset = |q| radii.map(|r| add(p, mul(unit(sub(q, p)), r)));
            start[i] = offset(self.point(i + n - 1));
            end[i] = offset(self.point(i + 1));
        }
        for (j, &u) in end.iter().enumerate() {
            let k = (j + 1) % n;
            let v = start[k];
            // Both laws are affine in cos(theta), so clearance reaches
            // its minimum at one of the two angular endpoints.
            let d = unit(sub(self.point(k), self.point(j)));
            if (0..2).any(|a| dot(sub(v[a], u[a]), d) <= EPS) {
                return Err(format!(
                    "Overlapping trims between rims {} and {}",
                    RIM + j,
                    RIM + k
                ));
            }
            if u[0][0] == 0. || v[0][0] == 0. {
                if u[0][0] != v[0][0] {
                    let q = if u[0][0] == 0. { v } else { u };
                    shell.plane(
                        (0..4).map(|k| self.quarter(q, k, varying)).collect(),
                        mul(BASIS[2], (u[0][0] - v[0][0]).signum()),
                    );
                }
            } else {
                self.revolve(&mut shell, varying, &[(u, 1.), (v, 1.)]);
            }
        }
        for key in laws.keys() {
            let i = key - RIM;
            self.revolve(
                &mut shell,
                varying,
                &[(start[i], 1.), ([self.point(i); 2], W), (end[i], 1.)],
            );
        }
        Ok(shell)
    }
    fn revolve(&self, shell: &mut Shell, varying: bool, section: &[([P; 2], f64)]) {
        let [dr, _, dz] = sub(section.last().unwrap().0[0], section[0].0[0]);
        for k in 0..4 {
            let d = add(spoke(k), spoke(k + 1));
            let net = section
                .iter()
                .map(|&(points, weight)| {
                    let mut row = self.quarter(points, k, varying);
                    for q in &mut row {
                        q[3] *= weight
                    }
                    row
                })
                .collect();
            shell.patch(net, add(mul(d, dz), mul(BASIS[2], -dr)))
        }
    }
}
