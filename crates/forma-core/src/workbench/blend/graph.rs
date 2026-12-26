//! Networks of crossing splines on a common, possibly warped, parameter
//! chart. Factor out coincident section lines before tracing the other
//! roots. Each interval between two junctions is a separate editable edge.
use super::*;
const BAD: &str = "Branch topology changed or contact strips overlap";
const FIRST: usize = 810_000;
type Root = (f64, usize);
#[derive(Clone)]
pub(super) struct Graph {
    faces: [Patch; 2],
    ids: [Id; 2],
    sign: f64,
    cuts: Vec<Root>,
    orders: Vec<usize>,
    residual: Vec<Vec<f64>>,
    implicit: Option<crossings::Crossings>,
}
pub(super) fn eval(c: &[f64], t: f64) -> f64 {
    c.iter().rev().fold(0., |s, &v| s * t + v)
}
pub(super) fn power(c: &[f64]) -> Vec<f64> {
    let mut row = c.to_vec();
    let mut bin = 1.;
    (0..c.len())
        .map(|j| {
            let a = bin * row[0];
            for i in 0..c.len() - j - 1 {
                row[i] = row[i + 1] - row[i]
            }
            bin *= (c.len() - 1 - j) as f64 / (j + 1) as f64;
            a
        })
        .collect()
}
// Derivative roots partition each polynomial into monotone intervals.
// Repeated contacts are counted at the partition points, not by sampling
// for sign changes, which would miss every even multiplicity.
pub(super) fn roots(c: &[f64]) -> Vec<Root> {
    let mut out = vec![];
    if c.len() <= 1 {
        return out;
    }
    let deriv: Vec<_> = c
        .iter()
        .enumerate()
        .skip(1)
        .map(|(i, v)| i as f64 * v)
        .collect();
    let mut a = 0.;
    let mut fa = eval(c, a);
    for (b, n) in roots(&deriv).into_iter().chain([(1., 0)]) {
        let fb = eval(c, b);
        if fb.abs() < 1e-10 && b < 1. {
            out.push((b, n + 1))
        } else if fa.abs() > 1e-10 && fb.abs() > 1e-10 && fa.signum() != fb.signum() {
            let (mut l, mut h) = (a, b);
            for _ in 0..52 {
                let t = (l + h) * 0.5;
                if eval(c, t).signum() == fa.signum() {
                    l = t
                } else {
                    h = t
                }
            }
            out.push(((l + h) * 0.5, 1))
        }
        a = b;
        fa = fb;
    }
    out
}
fn divide(c: &[f64], t: f64) -> Option<Vec<f64>> {
    if c.len() < 2 || eval(c, t).abs() > 1e-9 {
        return None;
    }
    let mut p = c.to_vec();
    for i in (1..c.len()).rev() {
        p[i - 1] += p[i] * t
    }
    Some(p[1..].to_vec())
}
#[derive(Clone, Copy)]
struct Span {
    axis: usize,
    line: usize,
    segment: usize,
}
impl Span {
    fn id(self) -> usize {
        FIRST + 100 * self.axis + 10 * (self.line - 1) + self.segment
    }
}
impl Graph {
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
            || x.net.len() != x.u.degree + 1
            || x.net[0].len() != x.v.degree + 1
            || x.u.degree != y.u.degree
            || x.v.degree != y.v.degree
            || x.net.len() != y.net.len()
            || x.net[0].len() != y.net[0].len()
            || x.net
                .iter()
                .flatten()
                .zip(y.net.iter().flatten())
                .any(|(p, q)| p[..2] != q[..2] || p[3] != q[3])
        {
            return None;
        }
        let mut residual: Vec<_> = (0..x.net[0].len())
            .map(|j| {
                power(
                    &x.net
                        .iter()
                        .zip(&y.net)
                        .map(|(p, q)| (p[j][2] - q[j][2]) * p[j][3])
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        let mut cuts = vec![(0., 0)];
        for (u, n) in roots(&residual[0]) {
            let mut order = 0;
            for _ in 0..n {
                let Some(reduced) = residual
                    .iter()
                    .map(|p| divide(p, u))
                    .collect::<Option<Vec<_>>>()
                else {
                    break;
                };
                residual = reduced;
                order += 1
            }
            if order > 0 {
                cuts.push((u, order))
            }
        }
        let implicit = if cuts.len() == 1 {
            Some(crossings::Crossings::read(&residual)?)
        } else {
            None
        };
        cuts.push((1., 0));
        let mut graph = Self {
            faces: [x.clone(), y.clone()],
            ids: [a.id, b.id],
            sign: if mode == Mode::Union { 1. } else { -1. },
            cuts,
            orders: vec![],
            residual,
            implicit,
        };
        if let Some(g) = &graph.implicit {
            let [nx, ny] = g.shape();
            graph.orders = (0..ny).map(|j| usize::from(j > 0 && j + 1 < ny)).collect();
            graph.cuts = (0..nx)
                .map(|i| (0., usize::from(i > 0 && i + 1 < nx)))
                .collect();
            return Some((graph, s.clone()));
        }
        graph.orders = graph.rows(0.).ok()?.iter().map(|r| r.1).collect();
        if graph.orders.len() <= 2
            || !graph.orders.contains(&1) && !graph.cuts.iter().any(|r| r.1 == 1)
        {
            return None;
        }
        for j in 1..=32 {
            graph.rows(j as f64 / 32.).ok()?;
        }
        Some((graph, s.clone()))
    }
    fn rows(&self, u: f64) -> R<Vec<Root>> {
        let q: Vec<_> = self.residual.iter().map(|p| eval(p, u)).collect();
        if q[0].abs() < 1e-8 || q.last().unwrap().abs() < 1e-8 {
            return Err(BAD.into());
        }
        let mut r = vec![(0., 0)];
        r.extend(roots(&power(&q)));
        r.push((1., 0));
        if !self.orders.is_empty() && !r.iter().map(|q| q.1).eq(self.orders.iter().copied())
            || r.windows(2).any(|w| w[1].0 - w[0].0 < 1e-5)
        {
            return Err(BAD.into());
        }
        Ok(r)
    }
    fn count(&self, axis: usize) -> usize {
        if axis == 0 {
            self.cuts.len()
        } else {
            self.orders.len()
        }
    }
    fn order(&self, e: Span) -> usize {
        if e.axis == 0 {
            self.orders[e.line]
        } else {
            self.cuts[e.line].1
        }
    }
    fn point(&self, e: Span, t: f64) -> R<P> {
        if let Some(g) = &self.implicit {
            let [u, v, _] = g.point(e.axis, e.line, e.segment, t)?;
            return Ok(self.faces[0].at(u, v));
        }
        let lerp = |a: f64, b: f64| a + (b - a) * t;
        let u = if e.axis == 0 {
            lerp(self.cuts[e.segment].0, self.cuts[e.segment + 1].0)
        } else {
            self.cuts[e.line].0
        };
        let rows = self.rows(u)?;
        let v = if e.axis == 0 {
            rows[e.line].0
        } else {
            lerp(rows[e.segment].0, rows[e.segment + 1].0)
        };
        Ok(self.faces[0].at(u, v))
    }
    fn owner(&self, i: usize, j: usize) -> R<usize> {
        if let Some(g) = &self.implicit {
            return Ok(usize::from(self.sign * g.sign(i, j) < 0.));
        }
        let u = (self.cuts[i].0 + self.cuts[i + 1].0) * 0.5;
        let r = self.rows(u)?;
        let v = (r[j].0 + r[j + 1].0) * 0.5;
        let d = self.sign * (self.faces[1].at(u, v)[2] - self.faces[0].at(u, v)[2]);
        if d.abs() < 1e-10 {
            return Err(BAD.into());
        }
        Ok(usize::from(d > 0.))
    }
    fn left(&self, e: Span) -> R<usize> {
        if e.axis == 0 {
            self.owner(e.segment, e.line - 1)
        } else {
            self.owner(e.line - 1, e.segment)
        }
    }
    pub fn targets(&self, s: &Solid, picks: &mut Picks) {
        let orders: Vec<_> = self.cuts.iter().map(|q| q.1).collect();
        for axis in 0..2 {
            for line in 1..self.count(1 - axis) - 1 {
                for segment in 0..self.count(axis) - 1 {
                    let e = Span {
                        axis,
                        line,
                        segment,
                    };
                    if self.order(e) != 1 {
                        continue;
                    }
                    if let (Ok(a), Ok(path)) = (
                        self.left(e),
                        (0..=32)
                            .map(|i| self.point(e, i as f64 / 32.).map(|p| s.world(p)))
                            .collect::<R<Vec<_>>>(),
                    ) {
                        let owners = [self.ids[a], self.ids[1 - a]];
                        let legacy = format!(
                            "graph/{axis}/{line}/{segment}/{orders:?}/{:?}/{}/{}",
                            self.orders, owners[0], owners[1]
                        );
                        // Only a single simple crossing has one arm per side.
                        // For multiple or repeated roots keep the entire layout.
                        let key = if orders == [0, 1, 0] && self.orders == [0, 1, 0] {
                            branch_key(2 * axis + segment, owners, self.sign, segment == 0)
                        } else {
                            format!("{legacy}/{}", self.sign)
                        };
                        picks.legacy.insert(e.id(), legacy);
                        picks.push(e.id(), key, &path);
                    }
                }
            }
        }
    }
    // Intersect true normal offsets of the two section curves. Use the
    // horizontal coordinate of the common offset center as the scalar unknown.
    fn arc(&self, e: Span, t: f64, laws: &Laws) -> R<Rail> {
        let p = self.point(e, t)?;
        let k = 1 - e.axis;
        let left = self.left(e)?;
        let Some(&[a, b]) = laws.get(&e.id()) else {
            return Ok(vec![pole(p, 1.); 3]);
        };
        if (t == 0. && e.segment != 0) || (t == 1. && e.segment + 2 != self.count(e.axis)) {
            return Ok(vec![pole(p, 1.); 3]);
        }
        let d = self.sign * (a + (b - a) * t);
        let slope = |i: usize, x: f64| -> R<(P, P)> {
            let mut q = p;
            q[k] = x;
            let h = self.faces[i].height(q)?;
            q[2] = h[2];
            Ok((q, unit(sub(BASIS[2], mul(BASIS[k], h[k])))))
        };
        let contact = |i, x: f64| -> R<(P, P, P)> {
            let mut u = p[k];
            for _ in 0..15 {
                let (q, n) = slope(i, u)?;
                let c = add(q, mul(n, d));
                if (c[k] - x).abs() < 2e-12 {
                    return Ok((q, n, c));
                }
                let delta = (x - u).abs().max(1.) * 1e-5;
                let at = if u > p[k] { u - delta } else { u + delta };
                let derivative = 1. + d * (slope(i, at)?.1[k] - n[k]) / (at - u);
                if derivative <= 1e-6 {
                    return Err(BAD.into());
                }
                u += (x - c[k]) / derivative;
            }
            Err(BAD.into())
        };
        let mut x = p[k];
        for _ in 0..16 {
            let (l, n, c) = contact(left, x)?;
            let (r, m, f) = contact(1 - left, x)?;
            let dz = c[2] - f[2];
            if dz.abs() < 2e-12 {
                if l[k] >= p[k] || r[k] <= p[k] || dot(n, m) <= -0.99999 {
                    return Err(BAD.into());
                }
                let mut arc = corner::circle(mul(add(c, f), 0.5), -d, n, m);
                arc[0] = pole(l, 1.);
                arc[2] = pole(r, 1.);
                return Ok(arc);
            }
            let grad = m[k] / m[2] - n[k] / n[2];
            if grad.abs() < 1e-12 {
                return Err(BAD.into());
            }
            x -= dz / grad
        }
        Err(BAD.into())
    }
    pub fn blend(&self, laws: &Laws) -> R<Shell> {
        for n in [1, 2, 4, 8] {
            let mut shell = Shell::default();
            let mut gap = 0f64;
            let mut seams = BTreeMap::new();
            let count = n * 12;
            let nx = self.count(0) - 1;
            let ny = self.count(1) - 1;
            for axis in 0..2 {
                for line in 1..self.count(1 - axis) - 1 {
                    for segment in 0..self.count(axis) - 1 {
                        let e = Span {
                            axis,
                            line,
                            segment,
                        };
                        let arcs = (0..=count)
                            .map(|i| self.arc(e, i as f64 / count as f64, laws))
                            .collect::<R<Vec<_>>>()?;
                        if laws.contains_key(&e.id()) {
                            for j in 0..n {
                                let rows: Vec<_> = arcs[12 * j..=12 * (j + 1)]
                                    .iter()
                                    .map(|a| vec![(a.clone(), BASIS[2])])
                                    .collect();
                                gap = gap.max(fit::strip(&mut shell, &rows)?)
                            }
                        }
                        seams.insert(e.id(), arcs);
                    }
                }
            }
            let mut rims: [Vec<Rail>; 4] = std::array::from_fn(|_| vec![]);
            for i in 0..nx {
                for j in 0..ny {
                    let owner = self.owner(i, j)?;
                    let face = &self.faces[owner];
                    // Trace all four sides from the very same sections used by the fillets.
                    // At the outside walls the two contact points replace the sharp corner.
                    let side = |axis, line, segment, idx: usize| -> R<Vec<P>> {
                        let e = Span {
                            axis,
                            line,
                            segment,
                        };
                        if line == 0 || line + 1 == self.count(1 - axis) {
                            return Ok(vec![]);
                        }
                        Ok(seams[&e.id()].iter().map(|a| xyz(a[idx])).collect())
                    };
                    let mut sides = [
                        side(0, j, i, 2)?,
                        side(0, j + 1, i, 0)?,
                        side(1, i, j, 2)?,
                        side(1, i + 1, j, 0)?,
                    ];
                    for k in 0..4 {
                        if !sides[k].is_empty() {
                            continue;
                        }
                        let axis = k / 2;
                        let corner = |end: usize| -> R<P> {
                            let other = &sides[(1 - axis) * 2 + end];
                            if !other.is_empty() {
                                return Ok(other[count * (k % 2)]);
                            }
                            self.point(
                                Span {
                                    axis,
                                    line: if k % 2 == 0 {
                                        0
                                    } else {
                                        self.count(1 - axis) - 1
                                    },
                                    segment: if axis == 0 { i } else { j },
                                },
                                end as f64,
                            )
                        };
                        let (a, b) = (corner(0)?, corner(1)?);
                        sides[k] = (0..=count)
                            .map(|m| add(a, mul(sub(b, a), m as f64 / count as f64)))
                            .collect()
                    }
                    // Coons interpolation in the projection, then lift to the original
                    // surface. Reject reversed cells before fitting any retained face.
                    let mut grid = vec![];
                    let mix = |a, b, t| add(a, mul(sub(b, a), t));
                    for u in 0..=count {
                        let mut row = vec![];
                        let s = u as f64 / count as f64;
                        for v in 0..=count {
                            let t = v as f64 / count as f64;
                            let mut p = mix(sides[0][u], sides[1][u], t);
                            for (k, w) in [(2, 1. - s), (3, s)] {
                                p = add(
                                    p,
                                    mul(sub(sides[k][v], mix(sides[k][0], sides[k][count], t)), w),
                                )
                            }
                            p[2] = face.height(p)?[2];
                            if (self.implicit.is_some()
                                || u.is_multiple_of(6) && v.is_multiple_of(6))
                                && self.sign * (p[2] - self.faces[1 - owner].height(p)?[2]) < -1e-8
                            {
                                return Err(BAD.into());
                            }
                            row.push(p)
                        }
                        grid.push(row)
                    }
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
                                        let lower = &grid[u + 1][12 * b..=12 * (b + 1)];
                                        if cross(
                                            sub(lower[v], points[v]),
                                            sub(points[v + 1], points[v]),
                                        )[2] <= 1e-12
                                            || cross(
                                                sub(points[v + 1], lower[v + 1]),
                                                sub(lower[v], lower[v + 1]),
                                            )[2] <= 1e-12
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
                            for (k, take, ax, line, segment) in [
                                (0, j == 0 && b == 0, 1, i, 0),
                                (1, j + 1 == ny && b + 1 == n, 1, i, ny - 1),
                                (2, i == 0 && a == 0, 0, j, 0),
                                (3, i + 1 == nx && a + 1 == n, 0, j, nx - 1),
                            ] {
                                if !take {
                                    continue;
                                }
                                let end = k % 2;
                                let id = if line > 0 {
                                    Some(
                                        Span {
                                            axis: ax,
                                            line,
                                            segment,
                                        }
                                        .id(),
                                    )
                                } else {
                                    None
                                };
                                if (if ax == 0 { b } else { a }) == 0 {
                                    if let Some(id) = id.filter(|id| laws.contains_key(id)) {
                                        rims[k].push(seams[&id][end * count].clone())
                                    }
                                }
                                let rail = if ax == 0 {
                                    rows[12 * end][0].0.clone()
                                } else {
                                    fit::interpolate(std::array::from_fn(|m| {
                                        rows[2 * m][0].0[6 * end]
                                    }))?
                                };
                                rims[k].push(rail);
                            }
                        }
                    }
                }
            }
            if gap > 2e-8 {
                continue;
            }
            let floor = |mut p: P| {
                p[2] = 0.;
                p
            };
            for (k, mut rim) in rims.into_iter().enumerate() {
                let a = xyz(rim[0][0]);
                let b = xyz(*rim.last().unwrap().last().unwrap());
                rim.extend([
                    line(b, floor(b)),
                    line(floor(b), floor(a)),
                    line(floor(a), a),
                ]);
                shell.plane(
                    rim,
                    mul(BASIS[1 - k / 2], if k % 2 == 0 { -1. } else { 1. }),
                )
            }
            let corners = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)]
                .map(|(u, v)| floor(self.faces[0].at(u, v)));
            shell.polygon(&corners, mul(BASIS[2], -1.));
            return Ok(shell);
        }
        Err("Network fitting tolerance exhausted".into())
    }
}
