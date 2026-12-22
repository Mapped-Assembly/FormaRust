//! Exact section-radius law on a height profile extruded across its width.
//! Rational longitudinal weights are preserved. An affine radius in the
//! station coordinate is represented by the same weighted basis.
use super::*;
pub(super) struct Profile {
    rows: Vec<Pole>,
    axis: usize,
    limits: [f64; 2],
}
impl Profile {
    pub fn read(s: &Patch) -> Option<Self> {
        for axis in 0..2 {
            let mut net = s.net.clone();
            let mut degree = s.u.degree;
            if axis == 1 {
                net = (0..s.net[0].len())
                    .map(|j| s.net.iter().map(|row| row[j]).collect())
                    .collect();
                degree = s.v.degree;
            }
            let k = 1 - axis;
            if net.len() != degree + 1
                || net.iter().any(|row| {
                    row.iter()
                        .any(|p| p[axis] != row[0][axis] || p[2] != row[0][2] || p[3] != row[0][3])
                })
            {
                continue;
            }
            let limits = [net[0][0][k], net[0].last()?[k]];
            let rows = net.iter().map(|row| row[0]).collect();
            return Some(Self { rows, axis, limits });
        }
        None
    }
    pub fn targets(&self, s: &Patch, stock: &Solid, picks: &mut Picks) {
        for side in 0..2 {
            let pts: Vec<_> = (0..=48)
                .map(|i| {
                    let (t, v) = (i as f64 / 48., side as f64);
                    stock.world(if self.axis == 0 {
                        s.at(t, v)
                    } else {
                        s.at(v, t)
                    })
                })
                .collect();
            picks.push(
                RAIL + 2 * self.axis + side,
                format!("rail/{}/{side}", self.axis),
                &pts,
            )
        }
    }
    pub fn blend(&self, side: usize, r: f64, end: f64) -> R<Shell> {
        let k = 1 - self.axis;
        let y = self.limits[side];
        let other = self.limits[1 - side];
        let sign = (other - y).signum();
        let start = self.rows[0][self.axis];
        let length = self.rows.last().unwrap()[self.axis] - start;
        let mut profiles = vec![];
        for p in &self.rows {
            let t = (p[self.axis] - start) / length;
            let radius = r + (end - r) * t;
            let z = p[2];
            if radius + EPS >= z.min((other - y).abs()) {
                return Err("Section radius reaches floor or opposing wall".into());
            }
            let at = |v, h| {
                add(
                    mul(BASIS[self.axis], p[self.axis]),
                    add(mul(BASIS[k], v), mul(BASIS[2], h)),
                )
            };
            let (a, b, c, d, e) = (
                at(y, 0.),
                at(other, 0.),
                at(other, z),
                at(y + sign * radius, z),
                at(y, z - radius),
            );
            profiles.push([
                line(a, b),
                line(b, c),
                line(c, d),
                arc(d, at(y, z), e),
                line(e, a),
            ]);
        }
        let mut shell = Shell::default();
        for (j, dir) in [
            mul(BASIS[2], -1.),
            mul(BASIS[k], sign),
            BASIS[2],
            sub(BASIS[2], mul(BASIS[k], sign)),
            mul(BASIS[k], -sign),
        ]
        .into_iter()
        .enumerate()
        {
            let net = profiles
                .iter()
                .zip(&self.rows)
                .map(|(row, p)| {
                    let mut controls = row[j].clone();
                    for c in &mut controls {
                        c[3] *= p[3]
                    }
                    controls
                })
                .collect();
            shell.patch(net, dir)
        }
        // Scale endpoint weights too, so shared rails have matching poles.
        for (i, d) in [(0, -1.), (profiles.len() - 1, 1.)] {
            let mut edges = profiles[i].to_vec();
            for c in edges.iter_mut().flatten() {
                c[3] *= self.rows[i][3]
            }
            shell.plane(edges, mul(BASIS[self.axis], d))
        }
        Ok(shell)
    }
}
