//! Four-way saddle crossings and double-root tangencies. Resolve the
//! incident half-edges in the original rectangular chart. Each circular
//! section limits to one point at the common tangent. Adjacent retained
//! quadrants share the same contact samples as their incident strips.
use super::*;

const FIRST: usize = 800_000;
const BAD: &str = "Branch contacts overlap or leave the support";
#[derive(Clone)]
pub(super) struct Junction {
    faces: [Patch; 2],
    bounds: [P; 2],
    ids: [Id; 2],
    origin: P,
    sign: f64,
    tangent: Option<usize>,
}
fn regular(p: &Patch) -> bool {
    if p.u.degree > 2
        || p.v.degree > 2
        || p.u.degree + 1 != p.net.len()
        || p.v.degree + 1 != p.net[0].len()
    {
        return false;
    }
    let (a, b) = (p.at(0., 0.), p.at(1., 1.));
    p.net.iter().enumerate().all(|(i, row)| {
        row.iter().enumerate().all(|(j, q)| {
            q[3] == 1.
                && [i, j].iter().enumerate().all(|(k, &n)| {
                    let deg = if k == 0 { p.u.degree } else { p.v.degree };
                    (q[k] - a[k] - (b[k] - a[k]) * n as f64 / deg as f64).abs() < 1e-10
                })
        })
    })
}
// Classify a quadratic restriction as a line with one crossing, or
// a double root with no exchange of faces. Two simple roots are handled
// by the independent trim solver.
fn root(f: impl Fn(f64) -> f64) -> Option<(f64, bool)> {
    let c = f(0.);
    let a = 2. * (c + f(1.) - 2. * f(0.5));
    let b = f(1.) - c - a;
    let double = a.abs() > 1e-10;
    let t = if double { -b / (2. * a) } else { -c / b };
    ((1e-5..1. - 1e-5).contains(&t) && f(t).abs() < 1e-10 && c.abs() > EPS).then_some((t, double))
}
impl Junction {
    pub fn read(a: &Body, b: &Body, mode: Mode) -> Option<(Self, Solid)> {
        let (Skin::Roof(x), s) = a.patch.as_ref()? else {
            return None;
        };
        let (Skin::Roof(y), t) = b.patch.as_ref()? else {
            return None;
        };
        if mode == Mode::Cut
            || s.axes != t.axes
            || s.origin != t.origin
            || !regular(x)
            || !regular(y)
        {
            return None;
        }
        let bounds = [x.at(0., 0.), x.at(1., 1.)];
        if bounds[0][..2] != y.at(0., 0.)[..2] || bounds[1][..2] != y.at(1., 1.)[..2] {
            return None;
        }
        let d = |u, v| x.at(u, v)[2] - y.at(u, v)[2];
        let (u, du) = root(|t| d(t, 0.))?;
        let (v, dv) = root(|t| d(0., t))?;
        if du && dv {
            return None;
        }
        let tangent = if du {
            Some(1)
        } else if dv {
            Some(0)
        } else {
            None
        };
        // Both surfaces must be ruled across every active branch. The
        // 3x3 grid is unisolvent for their biquadratic difference.
        for i in [0., 0.5, 1.] {
            for j in [0., 0.5, 1.] {
                if (d(i, j) - d(i, 0.) * d(0., j) / d(0., 0.)).abs() > 1e-10 {
                    return None;
                }
            }
            for p in [x, y] {
                let h = |i, j| p.at(i, j)[2];
                if (!du && (h(0., i) + h(1., i) - 2. * h(0.5, i)).abs() > 1e-10)
                    || (!dv && (h(i, 0.) + h(i, 1.) - 2. * h(i, 0.5)).abs() > 1e-10)
                {
                    return None;
                }
            }
        }
        Some((
            Self {
                faces: [x.clone(), y.clone()],
                ids: [a.id, b.id],
                origin: x.at(u, v),
                bounds,
                sign: if mode == Mode::Union { 1. } else { -1. },
                tangent,
            },
            s.clone(),
        ))
    }
    fn jet(&self, face: usize, p: P) -> [P; 3] {
        let [a, b] = self.bounds;
        let size = sub(b, a);
        let [q, u, v] = self.faces[face].jet((p[0] - a[0]) / size[0], (p[1] - a[1]) / size[1]);
        [q, mul(u, 1. / size[0]), mul(v, 1. / size[1])]
    }
    fn along(&self, arm: usize, t: f64) -> P {
        let mut p = self.origin;
        let k = arm / 2;
        p[k] += t * (self.bounds[arm % 2][k] - p[k]);
        p
    }
    fn owner(&self, p: P) -> usize {
        usize::from(self.sign * (self.jet(1, p)[0][2] - self.jet(0, p)[0][2]) > 0.)
    }
    pub fn targets(&self, s: &Solid, picks: &mut Picks) {
        for arm in 0..4 {
            if self.tangent == Some(arm / 2) {
                continue;
            }
            let path = (0..=32)
                .map(|i| s.world(self.jet(0, self.along(arm, i as f64 / 32.))[0]))
                .collect::<Vec<_>>();
            let role = if self.tangent.is_some() {
                "tangent"
            } else {
                "fork"
            };
            let side = 1 - arm / 2;
            let mut probe = self.along(arm, 0.5);
            probe[side] = self.bounds[0][side];
            let left = self.owner(probe);
            let owners = [self.ids[left], self.ids[1 - left]];
            let legacy = format!("{role}/{arm}/{}/{}", owners[0], owners[1]);
            let key = if self.tangent.is_none() {
                branch_key(arm, owners, self.sign, false)
            } else {
                format!("{legacy}/{}", self.sign)
            };
            picks.legacy.insert(FIRST + arm, legacy);
            picks.push(FIRST + arm, key, &path);
        }
    }
    fn arc(&self, laws: &Laws, arm: usize, t: f64) -> R<Rail> {
        let k = 1 - arm / 2;
        let p = self.along(arm, t);
        let q = self.jet(0, p)[0];
        let Some(&[a, b]) = laws.get(&(FIRST + arm)) else {
            return Ok(vec![pole(q, 1.); 3]);
        };
        if t == 0. {
            return Ok(vec![pole(self.origin, 1.); 3]);
        }
        let mut probe = p;
        probe[k] = self.bounds[0][k];
        let left = self.owner(probe);
        let [n, m] =
            [left, 1 - left].map(|i| unit(sub(BASIS[2], mul(BASIS[k], self.jet(i, p)[k + 1][2]))));
        let d = self.sign * (a + t * (b - a));
        let w = 1. + dot(n, m);
        if w < 1e-7 {
            return Err(BAD.into());
        }
        let center = add(q, mul(add(n, m), d / w));
        let mut arc = corner::circle(center, -d, n, m);
        arc[1] = pole(q, arc[1][3]);
        if arc[0][k] <= self.bounds[0][k] + EPS
            || arc[2][k] >= self.bounds[1][k] - EPS
            || arc[0][k] > arc[2][k] + EPS
            || arc.iter().any(|p| p[2] <= EPS)
        {
            return Err(BAD.into());
        }
        Ok(arc)
    }
    pub fn blend(&self, laws: &Laws) -> R<Shell> {
        for n in [1, 2, 4, 8] {
            let mut shell = Shell::default();
            let mut gap = 0_f64;
            let mut rims: [Vec<Rail>; 4] = std::array::from_fn(|_| vec![]);
            // x/y half-edges. Interpolate all four section sets once,
            // including the collapsed section at their common endpoint.
            let count = 12 * n;
            let mut arcs = vec![];
            for arm in 0..4 {
                let rows = (0..=count)
                    .map(|i| self.arc(laws, arm, i as f64 / count as f64))
                    .collect::<R<Vec<_>>>()?;
                if laws.contains_key(&(FIRST + arm)) {
                    for i in 0..n {
                        let sections = rows[12 * i..=12 * (i + 1)]
                            .iter()
                            .map(|r| vec![(r.clone(), BASIS[2])])
                            .collect::<Vec<_>>();
                        gap = gap.max(fit::strip(&mut shell, &sections)?);
                    }
                }
                arcs.push(rows)
            }
            for i in 0..2 {
                for j in 0..2 {
                    let k = j + 2;
                    let face = self.owner([self.bounds[i][0], self.bounds[j][1], 0.]);
                    let mut grid = vec![];
                    for u in 0..=count {
                        let mut row = vec![];
                        for v in 0..=count {
                            let mut p = self.along(i, u as f64 / count as f64);
                            p[1] = self.along(k, v as f64 / count as f64)[1];
                            p[0] += (1. - u as f64 / count as f64)
                                * (arcs[k][v][2 * i][0] - self.origin[0]);
                            p[1] += (1. - v as f64 / count as f64)
                                * (arcs[i][u][2 * j][1] - self.origin[1]);
                            row.push(self.jet(face, p)[0])
                        }
                        grid.push(row)
                    }
                    let mut xedge = vec![];
                    let mut yedge = vec![];
                    for a in 0..n {
                        for b in 0..n {
                            let mut rows = vec![];
                            for u in 12 * a..=12 * (a + 1) {
                                let points = &grid[u][12 * b..=12 * (b + 1)];
                                let rail = fit::interpolate(std::array::from_fn(|v| {
                                    pole(points[2 * v], 1.)
                                }))?;
                                for v in 0..12 {
                                    if u < count {
                                        let du = sub(grid[u + 1][12 * b + v], points[v]);
                                        let dv = sub(points[v + 1], points[v]);
                                        if cross(du, dv)[2] * (if i == j { 1. } else { -1. })
                                            <= 1e-12
                                        {
                                            return Err(BAD.into());
                                        }
                                    }
                                    if v % 2 == 1 {
                                        gap = gap.max(norm(sub(
                                            points[v],
                                            xyz(fit::eval(&rail, v as f64 / 12.)),
                                        )))
                                    }
                                }
                                rows.push(vec![(rail, BASIS[2])])
                            }
                            gap = gap.max(fit::strip(&mut shell, &rows)?);
                            if a + 1 == n {
                                xedge.push(rows[12][0].0.clone())
                            }
                            if b + 1 == n {
                                yedge.push(fit::interpolate(std::array::from_fn(|u| {
                                    rows[2 * u][0].0[6]
                                }))?)
                            }
                        }
                    }
                    for (arm, side, mut rails) in [(i, j, xedge), (k, i, yedge)] {
                        if side == 0 {
                            rails.reverse();
                            for e in &mut rails {
                                e.reverse()
                            }
                        } else if laws.contains_key(&(FIRST + arm)) {
                            rims[arm].push(arcs[arm][count].clone())
                        }
                        rims[arm].extend(rails)
                    }
                }
            }
            if gap > 2e-7 {
                continue;
            }
            let floor = |mut p: P| {
                p[2] = 0.;
                p
            };
            for (arm, mut rim) in rims.into_iter().enumerate() {
                let a = xyz(rim[0][0]);
                let b = xyz(*rim.last().unwrap().last().unwrap());
                rim.extend([
                    line(b, floor(b)),
                    line(floor(b), floor(a)),
                    line(floor(a), a),
                ]);
                shell.plane(
                    rim,
                    mul(BASIS[arm / 2], if arm % 2 == 0 { -1. } else { 1. }),
                )
            }
            let [a, b] = self.bounds;
            shell.polygon(
                &[floor(a), [b[0], a[1], 0.], floor(b), [a[0], b[1], 0.]],
                mul(BASIS[2], -1.),
            );
            return Ok(shell);
        }
        Err("Branch fitting tolerance exhausted".into())
    }
}
