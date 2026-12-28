//! Sweep parametric cross sections. A transverse curve may reverse its
//! Y projection while remaining regular in YZ. Never invert it as z(x,y).
use super::*;
const LEFT: usize = 700_000;
const RIGHT: usize = LEFT + 1;
const SEAM: usize = LEFT + 2;
const BAD: &str = "Folded section loses contact or reaches another trim";

#[derive(Clone)]
pub(super) struct Fold {
    a: Patch,
    b: Option<Patch>,
    ids: [Id; 2],
    sign: f64,
    seam: Vec<P>,
    // Empty for legacy common Bernstein stations. Otherwise these are
    // normalized physical X stations at the union of the knot breaks.
    stations: Vec<f64>,
}

fn split(edge: &Rail, t: f64) -> [Rail; 2] {
    let mut q = edge.clone();
    let (mut left, mut right) = (vec![q[0]], vec![*q.last().unwrap()]);
    while q.len() > 1 {
        q = q
            .windows(2)
            .map(|w| {
                let a = w[0][3] * (1. - t);
                let b = w[1][3] * t;
                pole(
                    mul(add(mul(xyz(w[0]), a), mul(xyz(w[1]), b)), 1. / (a + b)),
                    a + b,
                )
            })
            .collect();
        left.push(q[0]);
        right.push(*q.last().unwrap())
    }
    right.reverse();
    [left, right]
}
fn piece(e: &Rail, a: f64, b: f64) -> R<Rail> {
    if a + 1e-7 >= b || a < 0. || b > 1. {
        return Err(BAD.into());
    }
    Ok(split(&split(e, b)[0], a / b)[1].clone())
}
fn at(edge: &Rail, t: f64) -> (P, P) {
    let pt = |v| xyz(fit::eval(edge, v));
    // The last de Casteljau segment gives the exact tangent direction
    // for a rational Bernstein curve, including endpoint evaluations.
    let a = xyz(fit::eval(&edge[..edge.len() - 1].to_vec(), t));
    let b = xyz(fit::eval(&edge[1..].to_vec(), t));
    (pt(t), unit(cross(BASIS[0], sub(b, a))))
}
fn wedge(a: P, b: P) -> f64 {
    cross(a, b)[0]
}
fn crossing(a: &Rail, b: &Rail) -> R<[f64; 2]> {
    let sample = |e: &Rail| {
        (0..=32)
            .map(|i| xyz(fit::eval(e, i as f64 / 32.)))
            .collect::<Vec<_>>()
    };
    let (x, y) = (sample(a), sample(b));
    let mut seed = None;
    for (i, p) in x.windows(2).enumerate() {
        for (j, q) in y.windows(2).enumerate() {
            let (u, v, d) = (sub(p[1], p[0]), sub(q[1], q[0]), sub(q[0], p[0]));
            let det = wedge(u, v);
            if det.abs() < 1e-12 {
                continue;
            }
            let (s, t) = (wedge(d, v) / det, wedge(d, u) / det);
            let hit = -1e-8..=1. + 1e-8;
            if hit.contains(&s) && hit.contains(&t) {
                let root = [(i as f64 + s) / 32., (j as f64 + t) / 32.];
                if seed.is_some_and(|p: [f64; 2]| (p[0] - root[0]).abs() > 1e-7) {
                    return Err(BAD.into());
                }
                seed = Some(root)
            }
        }
    }
    seed.ok_or(BAD.into())
}

// Solve C_a(u)+d N_a(u) = C_b(v)+d N_b(v) directly on the curves.
fn solve(a: &Rail, b: &Rail, [mut u, mut v]: [f64; 2], d: f64) -> R<([f64; 2], Rail)> {
    let offset = |e, t| {
        let (p, n) = at(e, t);
        add(p, mul(n, d))
    };
    for _ in 0..24 {
        let c = offset(a, u);
        let delta = sub(offset(b, v), c);
        if norm(delta) < 1e-10 {
            let (p, n) = at(a, u);
            let (q, m) = at(b, v);
            if u <= 0.
                || v >= 1.
                || !norm(c).is_finite()
                || dot(n, m).abs() > 1. - 1e-8
                || c[2] <= d.abs()
            {
                return Err(BAD.into());
            }
            let mut arc = corner::circle(c, -d, n, m);
            arc[0] = pole(p, 1.);
            arc[2] = pole(q, 1.);
            return Ok(([u, v], arc));
        }
        let derivative = |e, t: f64| {
            let lo = (t - 1e-6).max(0.);
            let hi = (t + 1e-6).min(1.);
            mul(sub(offset(e, hi), offset(e, lo)), 1. / (hi - lo))
        };
        let (x, y) = (derivative(a, u), derivative(b, v));
        let det = wedge(x, y);
        if det.abs() < 1e-9 {
            return Err(BAD.into());
        }
        u += wedge(delta, y) / det;
        v += wedge(delta, x) / det;
        if !(0. ..=1.).contains(&u) || !(0. ..=1.).contains(&v) {
            return Err(BAD.into());
        }
    }
    Err(BAD.into())
}
fn compatible(p: &Patch) -> bool {
    let m = p.net.len();
    let n = p.net.first().map_or(0, Vec::len);
    if p.u.validate(m).is_err()
        || p.v.validate(n).is_err()
        || !(4..=56).contains(&p.steps)
        // A longitudinal crease needs a separate junction, not a
        // smooth strip fitted across the discontinuous normal.
        || p.u.knots[p.u.degree + 1..m]
            .windows(p.u.degree)
            .any(|w| w[0] == w[w.len() - 1])
        || n != p.v.degree + 1
    {
        return false;
    }
    let (lo, hi) = (p.net[0][0][1], p.net[0][n - 1][1]);
    hi > lo + EPS
        && p.net.iter().enumerate().all(|(i, row)| {
            row.len() == n
                && row[0][1] == lo
                && row[n - 1][1] == hi
                && (i == 0 || row[0][0] > p.net[i - 1][0][0] + EPS)
                && row.iter().enumerate().all(|(j, &[x, y, z, w])| {
                    x == row[0][0]
                        && z > EPS
                        && (0.001..=1000.).contains(&w)
                        && w == p.net[0][j][3]
                        && (j == 0 || j == n - 1 || (lo < y && y < hi))
                })
        })
}
// Positive rational weights are identical down each column. After any
// transverse split, a longitudinal section is therefore a convex combination
// of the split rows with the SAME coefficients at every transverse pole.
// Prove injectivity for the whole span, including between display stations.
fn embedded(rows: &[Rail]) -> bool {
    let monotone = |pieces: &[Vec<Rail>]| {
        let a = &pieces[0][0];
        let b = &pieces.last().unwrap()[0];
        let d = unit(sub(xyz(*b.last().unwrap()), xyz(a[0])));
        pieces.iter().flatten().all(|row| {
            row.windows(2)
                .all(|w| dot(d, sub(xyz(w[1]), xyz(w[0]))) > EPS)
        })
    };
    let mut parts = vec![rows.to_vec()];
    for _ in 0..=6 {
        if parts.windows(2).all(&monotone)
            && (parts.len() > 1 || monotone(&parts))
            && parts.iter().enumerate().all(|(i, x)| {
                parts.iter().skip(i + 2).all(|y| {
                    // A separating direction can be different for each pair.
                    let mid = |r: &Rail| xyz(fit::eval(r, 0.5));
                    let chord = unit(sub(mid(&y[0]), mid(&x[0])));
                    [
                        chord,
                        BASIS[1],
                        BASIS[2],
                        mul(BASIS[1], -1.),
                        mul(BASIS[2], -1.),
                    ]
                    .iter()
                    .any(|&d| {
                        x.iter().zip(y).all(|(a, b)| {
                            let hi = a
                                .iter()
                                .map(|&p| dot(d, xyz(p)))
                                .fold(f64::NEG_INFINITY, f64::max);
                            b.iter().all(|&p| dot(d, xyz(p)) > hi + EPS)
                        })
                    })
                })
            })
        {
            return true;
        }
        let mut next = vec![];
        for piece in parts {
            let (l, r): (Vec<_>, Vec<_>) = piece
                .iter()
                .map(|e| {
                    let [a, b] = split(e, 0.5);
                    (a, b)
                })
                .unzip();
            next.extend([l, r])
        }
        parts = next;
    }
    false
}
// Column weights are constant along U. Strictly increasing X controls
// give a unique inverse independently on each chart. Matching endpoints
// alone do not imply that equal parameters denote the same section.
fn stations(p: &Patch, other: Option<&Patch>) -> Vec<f64> {
    let q = other.unwrap_or(p);
    if p.net.len() == p.u.degree + 1
        && q.net.len() == q.u.degree + 1
        && p.net.len() == q.net.len()
        && p.net.iter().zip(&q.net).all(|(a, b)| a[0][0] == b[0][0])
    {
        return Vec::new();
    }
    let lo = p.net[0][0][0];
    let width = p.net.last().unwrap()[0][0] - lo;
    let mut cuts = vec![0., 1.];
    for patch in [p, q] {
        for &k in &patch.u.knots[patch.u.degree + 1..patch.net.len()] {
            cuts.push((patch.at(k, 0.)[0] - lo) / width);
        }
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    cuts
}

fn section(p: &Patch, t: f64, physical: bool) -> Rail {
    if physical {
        let start = p.net[0][0][0];
        let stop = p.net.last().unwrap()[0][0];
        let x = start + (stop - start) * t;
        let mut low = 0.;
        let mut high = 1.;
        for _ in 0..52 {
            let mid = (low + high) * 0.5;
            let at: f64 =
                p.u.basis(mid)
                    .iter()
                    .zip(&p.net)
                    .map(|(b, row)| b * row[0][0])
                    .sum();
            if at < x {
                low = mid;
            } else {
                high = mid;
            }
        }
        let u = if t == 0. || t == 1. {
            t
        } else {
            (low + high) * 0.5
        };
        let basis = p.u.basis(u);
        return p.net[0]
            .iter()
            .enumerate()
            .map(|(j, pt)| {
                let mut q = [x, 0., 0., pt[3]];
                for (b, row) in basis.iter().zip(&p.net) {
                    q[1] += b * row[j][1];
                    q[2] += b * row[j][2];
                }
                q
            })
            .collect();
    }
    (0..p.net[0].len())
        .map(|j| fit::eval(&p.net.iter().map(|row| row[j]).collect(), t))
        .collect()
}
impl Fold {
    pub fn read(p: &Patch, id: Id) -> Option<Self> {
        if !compatible(p)
            || !p
                .net
                .iter()
                .any(|row| row.windows(2).any(|w| w[0][1] > w[1][1]))
        {
            return None;
        }
        let sign = (p.net[0][1][2] - p.net[0][0][2]).signum();
        if p.net
            .iter()
            .any(|row| row.windows(2).any(|w| (w[1][2] - w[0][2]) * sign <= EPS))
            && !embedded(&p.net)
        {
            return None;
        }
        Some(Self {
            a: p.clone(),
            b: None,
            ids: [id, id],
            sign: 1.,
            seam: vec![],
            stations: stations(p, None),
        })
    }
    fn source(body: &Body) -> Option<(&Patch, &Solid, bool)> {
        let (skin, s) = body.patch.as_ref()?;
        match skin {
            Skin::Roof(p) if compatible(p) => Some((p, s, false)),
            Skin::Blend(shell) => match shell.1.as_ref()? {
                Chain::Fold(f, l) if l.is_empty() && f.b.is_none() => Some((&f.a, s, true)),
                _ => None,
            },
            _ => None,
        }
    }
    pub fn cross(a: &Body, b: &Body, mode: Mode) -> Option<(Self, Solid)> {
        let (p, s, m) = Self::source(a)?;
        let (q, t, n) = Self::source(b)?;
        if !(m || n)
            || mode == Mode::Cut
            || s.axes != t.axes
            || s.origin != t.origin
            || p.net[0][0][..2] != q.net[0][0][..2]
            || p.net.last()?.last()?[..2] != q.net.last()?.last()?[..2]
        {
            return None;
        }
        let sign = if mode == Mode::Union { 1. } else { -1. };
        let (p, q, ids) = if sign * (p.at(0., 0.)[2] - q.at(0., 0.)[2]) > 0. {
            (p, q, [a.id, b.id])
        } else {
            (q, p, [b.id, a.id])
        };
        let mut seam = vec![];
        let stations = stations(p, Some(q));
        let mut samples: Vec<_> = (0..=32).map(|i| i as f64 / 32.).collect();
        samples.extend(stations.iter().copied());
        samples.sort_by(f64::total_cmp);
        samples.dedup();
        for t in samples {
            let (x, y) = (
                section(p, t, !stations.is_empty()),
                section(q, t, !stations.is_empty()),
            );
            if sign * (x[0][2] - y[0][2]) <= EPS || sign * (y.last()?[2] - x.last()?[2]) <= EPS {
                return None;
            }
            let ([u, _], _) = solve(&x, &y, crossing(&x, &y).ok()?, 0.).ok()?;
            seam.push(at(&x, u).0)
        }
        Some((
            Self {
                a: p.clone(),
                b: Some(q.clone()),
                ids,
                sign,
                seam,
                stations,
            },
            s.clone(),
        ))
    }
    pub fn targets(&self, s: &Solid, picks: &mut Picks) {
        for (id, p, t) in [
            (LEFT, &self.a, 0.),
            (RIGHT, self.b.as_ref().unwrap_or(&self.a), 1.),
        ] {
            let path = (0..=32)
                .map(|i| s.world(p.at(i as f64 / 32., t)))
                .collect::<Vec<_>>();
            picks.push(id, format!("fold/{id}/{:?}", self.ids), &path)
        }
        if self.b.is_some() {
            picks.push(
                SEAM,
                format!("fold/{SEAM}/{:?}", self.ids),
                &self.seam.iter().map(|&p| s.world(p)).collect::<Vec<_>>(),
            )
        }
    }
    fn row(&self, t: f64, laws: &Laws) -> R<fit::Section> {
        let radius = |id| laws.get(&id).map_or(0., |&[a, b]| a + t * (b - a));
        let a = section(&self.a, t, !self.stations.is_empty());
        let b = self
            .b
            .as_ref()
            .map(|p| section(p, t, !self.stations.is_empty()));
        let end = b.as_ref().unwrap_or(&a);
        let (p, q) = (xyz(a[0]), xyz(*end.last().unwrap()));
        let floor = |p: P| [p[0], p[1], 0.];
        let (left, right) = (line(floor(p), p), line(q, floor(q)));
        let mut row = vec![];
        let mut push = |e: Rail| {
            let n = at(&e, 0.5).1;
            row.push((e, n))
        };
        let mut start = 0.;
        if radius(LEFT) > 0. {
            let ([u, v], arc) = solve(&left, &a, [1., 0.], -radius(LEFT))?;
            push(piece(&left, 0., u)?);
            push(arc);
            start = v
        } else {
            push(left)
        }
        if let Some(b) = &b {
            let (uv, _) = solve(&a, b, crossing(&a, b)?, 0.)?;
            let r = radius(SEAM);
            let ([u, v], arc) = solve(&a, b, uv, r * self.sign)?;
            if r > 0. && (u >= uv[0] || v <= uv[1]) {
                return Err(BAD.into());
            }
            push(piece(&a, start, u)?);
            if r > 0. {
                push(arc)
            }
            start = v;
        }
        if radius(RIGHT) > 0. {
            let ([u, v], arc) = solve(end, &right, [1., 0.], -radius(RIGHT))?;
            push(piece(end, start, u)?);
            push(arc);
            push(piece(&right, v, 1.)?)
        } else {
            push(piece(end, start, 1.)?);
            push(right)
        }
        push(line(floor(q), floor(p)));
        // A converged local offset can still hit a distant part of the fold.
        let profile = row
            .iter()
            .flat_map(|(e, _)| {
                let n = if e.len() == 2 { 1 } else { 24 };
                (0..n).map(move |i| {
                    let [_, y, z] = xyz(fit::eval(e, i as f64 / n as f64));
                    [y, z, 0.]
                })
            })
            .collect::<Vec<_>>();
        profiles::simple(&profile).map_err(|_| BAD)?;
        Ok(row)
    }
    pub fn blend(&self, laws: &Laws) -> R<Shell> {
        for count in [1, 2, 4, 8, 16, 32] {
            let mut shell = Shell::default();
            let mut error = 0_f64;
            let spans = self.stations.len().saturating_sub(1).max(1);
            if spans * count > 32 {
                break;
            }
            for i in 0..spans * count {
                let rows = (0..=12)
                    .map(|j| {
                        let u = ((i % count) * 12 + j) as f64 / (12 * count) as f64;
                        let t = if self.stations.is_empty() {
                            u
                        } else {
                            let k = i / count;
                            self.stations[k] * (1. - u) + self.stations[k + 1] * u
                        };
                        self.row(t, laws)
                    })
                    .collect::<R<Vec<_>>>()?;
                error = error.max(fit::strip(&mut shell, &rows)?);
                for (j, side) in [(0, -1.), (12, 1.)] {
                    if (i == 0 && j == 0) || (i == spans * count - 1 && j == 12) {
                        shell.plane(
                            rows[j].iter().map(|(e, _)| e.clone()).collect(),
                            mul(BASIS[0], side),
                        )
                    }
                }
            }
            if error < 2e-7 {
                return Ok(shell);
            }
        }
        Err(BAD.into())
    }
}
