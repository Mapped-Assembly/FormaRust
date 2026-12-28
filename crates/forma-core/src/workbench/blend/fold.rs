//! Return folds in rational cross sections. Work in section coordinates,
//! where an overhang has a single parameter even at a vertical tangent.
use super::*;

const BAD: &str = "Fold contacts overlap or leave their spans";

pub(super) struct Fold {
    spans: Vec<Rail>,
    width: f64,
    chart: Option<Patch>,
    turns: Vec<i8>,
    smooth: Vec<usize>,
}

// Rational de Casteljau subdivision in Euclidean pole + weight storage.
fn split(edge: &Rail, t: f64) -> (Rail, Rail) {
    let mut row = edge.clone();
    let mut left = vec![];
    let mut right = vec![];
    for n in (1..=edge.len()).rev() {
        left.push(row[0]);
        right.push(row[n - 1]);
        for i in 0..n - 1 {
            let a = row[i];
            let b = row[i + 1];
            let w = (1. - t) * a[3] + t * b[3];
            row[i] = pole(add(xyz(a), mul(sub(xyz(b), xyz(a)), t * b[3] / w)), w);
        }
    }
    right.reverse();
    (left, right)
}

fn offset(edge: &Rail, t: f64, r: f64) -> (P, P) {
    let (a, b) = split(edge, t);
    let tangent = sub(xyz(b[1]), xyz(a[a.len() - 2]));
    let normal = unit(cross(tangent, BASIS[1]));
    (add(xyz(b[0]), mul(normal, r)), normal)
}

fn contact(a: &Rail, b: &Rail, r: f64) -> R<(f64, f64, Rail)> {
    let (mut u, mut v) = (1., 0.);
    for _ in 0..24 {
        let (p, x) = offset(a, u, r);
        let (q, y) = offset(b, v, r);
        let gap = sub(q, p);
        if norm(gap) < 1e-11 {
            if dot(x, y) <= -1. + EPS || cross(x, y)[1] * r >= 0. {
                break;
            }
            return Ok((u, v, corner::circle(p, -r, x, y)));
        }
        let derivative = |rail, t: f64| {
            let lo = (t - 1e-6).max(0.);
            let hi = (t + 1e-6).min(1.);
            mul(
                sub(offset(rail, hi, r).0, offset(rail, lo, r).0),
                1. / (hi - lo),
            )
        };
        let du = derivative(a, u);
        let dv = derivative(b, v);
        let det = cross(du, dv)[1];
        if det.abs() < EPS {
            break;
        }
        u += cross(gap, dv)[1] / det;
        v += cross(gap, du)[1] / det;
        if !(0.0..1.).contains(&u) || !(0.0..1.).contains(&v) {
            break;
        }
    }
    Err(BAD.into())
}

impl Fold {
    pub(super) fn read(p: &Patch) -> R<Option<Self>> {
        if p.net.len() < 3
            || p.net.iter().any(Vec::is_empty)
            || !p.net.windows(2).any(|r| r[0][0][0] > r[1][0][0])
            || p.net.first() == p.net.last()
        {
            return Ok(None);
        }
        let m = p.net[0].len();
        p.u.validate(p.net.len())?;
        p.v.validate(m)?;
        if !(4..=56).contains(&p.steps)
            || p.net.iter().any(|row| row.len() != m)
            || p.net[0].windows(2).any(|w| w[1][1] - w[0][1] < 0.001)
        {
            return Err("Expected ordered transverse stations on the return fold".into());
        }
        if p.v.knots[p.v.degree + 1..m]
            .windows(p.v.degree)
            .any(|w| w[0] == w[w.len() - 1])
        {
            return Err("A transverse crease requires a separate junction".into());
        }
        let last = p.net.last().unwrap();
        for row in &p.net {
            for (j, &[x, y, z, w]) in row.iter().enumerate() {
                // Equal relative column weights keep each V station planar.
                if y != p.net[0][j][1]
                    || z < 0.001
                    || !(0.001..=1000.).contains(&w)
                    || (w / row[0][3] - p.net[0][j][3] / p.net[0][0][3]).abs() > 1e-12
                    || last[j][0] <= p.net[0][j][0]
                    || x < p.net[0][j][0]
                    || x > last[j][0]
                {
                    return Err("Expected bounded fold sections with common Y stations".into());
                }
            }
        }
        let width = p.net[0][m - 1][1] - p.net[0][0][1];
        let straight = m == 2
            && p.net
                .iter()
                .all(|r| r[0][0] == r[1][0] && r[0][2..] == r[1][2..]);
        // Extract Bézier spans on a working chart only. Smooth U knots
        // subdivide the stock but must not change an existing crease pick.
        let mut chart = p.clone();
        let d = p.u.degree;
        let mut smooth = vec![];
        for (i, knots) in p.u.knots[d + 1..p.net.len()]
            .chunk_by(|a, b| a == b)
            .enumerate()
        {
            if knots.len() < d {
                smooth.push(i);
                for _ in knots.len()..d {
                    chart.refine_clamped(spline::Direction::U, knots[0])?;
                }
            }
        }
        let mut first = Self::station(&chart, 0., width)?;
        if smooth.iter().any(|&i| first.turns[i] != 0) {
            return Err("Unresolved tangent at a smooth fold knot".into());
        }
        first.smooth = smooth;
        if !straight {
            first.chart = Some(chart);
        }
        Ok(Some(first))
    }

    // Contract the transverse basis in homogeneous coordinates. The
    // remaining U control polygon is still rational.
    fn transverse(row: &[Pole], basis: &[f64]) -> Pole {
        let mut position = [0.; 3];
        let mut weight = 0.;
        for (&q, &b) in row.iter().zip(basis) {
            let w = q[3] * b;
            position = add(position, mul(xyz(q), w));
            weight += w;
        }
        pole(mul(position, 1. / weight), weight)
    }

    fn station(p: &Patch, t: f64, width: f64) -> R<Self> {
        let d = p.u.degree;
        if !(p.net.len() - 1).is_multiple_of(d)
            || p.u.knots[d + 1..p.net.len()]
                .chunks(d)
                .any(|c| c.iter().any(|&k| k != c[0]))
        {
            return Err("Use full-multiplicity span breaks on return folds".into());
        }
        let basis = p.v.basis(t);
        let spans: Vec<Rail> = p
            .net
            .windows(d + 1)
            .step_by(d)
            .map(|rows| rows.iter().map(|r| Self::transverse(r, &basis)).collect())
            .collect();
        if !simple(&spans) {
            return Err(BAD.into());
        }
        let turns = spans
            .windows(2)
            .map(|w| {
                let a = offset(&w[0], 1., 0.).1;
                let b = offset(&w[1], 0., 0.).1;
                let turn = cross(a, b)[1];
                if turn.abs() < EPS {
                    0
                } else if turn > 0. {
                    -1
                } else {
                    1
                }
            })
            .collect();
        Ok(Self {
            spans,
            width,
            turns,
            smooth: vec![],
            chart: None,
        })
    }

    pub(super) fn targets(&self, s: &Solid, picks: &mut Picks) {
        let binding: Vec<_> = self
            .turns
            .iter()
            .enumerate()
            .filter_map(|(i, &turn)| (!self.smooth.contains(&i)).then_some(turn))
            .collect();
        for (i, &turn) in self.turns.iter().enumerate() {
            if turn != 0 {
                let a = xyz(self.spans[i + 1][0]);
                let b = add(a, mul(BASIS[1], self.width));
                if let Some(chart) = &self.chart {
                    let rail = &chart.net[(i + 1) * chart.u.degree];
                    let points: Vec<_> = (0..=32)
                        .map(|k| {
                            s.world(xyz(Self::transverse(rail, &chart.v.basis(k as f64 / 32.))))
                        })
                        .collect();
                    picks.push(NETWORK, format!("fold/sheet/{binding:?}"), &points);
                    continue;
                }
                picks.push(
                    NETWORK,
                    format!("fold/{binding:?}"),
                    &[s.world(a), s.world(b)],
                );
            }
        }
    }

    fn profile(&self, radius: f64, law: Option<&NetworkRadii>) -> R<Vec<Rail>> {
        let count = self.turns.iter().filter(|&&t| t != 0).count();
        if law.is_some_and(|l| l.edges.len() != count || !l.vertices.is_empty()) {
            return Err("Expected one radius per fold crease and no vertex radii".into());
        }
        let mut profile = vec![];
        let mut start = 0.;
        let mut crease = 0;
        for (i, span) in self.spans.iter().enumerate() {
            let turn = self.turns.get(i).copied().unwrap_or(0);
            let (end, next, arc) = if radius > 0. && turn != 0 {
                let r = law.map_or(radius, |l| l.edges[crease]);
                positive(r)?;
                crease += 1;
                contact(span, &self.spans[i + 1], r * turn as f64)?
            } else {
                (1., 0., vec![])
            };
            if end - start <= EPS {
                return Err(BAD.into());
            }
            let mut trimmed = split(&split(span, end).0, start / end).1;
            // A projective change of parameter makes both transverse
            // seams unit-weight without moving the rational curve.
            let w = trimmed[0][3];
            let ratio = w / trimmed.last().unwrap()[3];
            let degree = trimmed.len() - 1;
            for (j, p) in trimmed.iter_mut().enumerate() {
                // Use the same IEEE square root on native and WASM. Their
                // general pow implementations can round x^0.5 differently.
                let factor = if degree == 2 && j == 1 {
                    ratio.sqrt()
                } else {
                    ratio.powf(j as f64 / degree as f64)
                };
                p[3] *= factor / w;
            }
            profile.push(trimmed);
            if !arc.is_empty() {
                profile.push(arc);
            }
            start = next;
        }
        let a = xyz(profile[0][0]);
        let b = xyz(*profile.last().unwrap().last().unwrap());
        if !simple(&profile)
            || profile.iter().any(|e| {
                e.iter()
                    .any(|q| q[2] <= EPS || q[0] < a[0] - EPS || q[0] > b[0] + EPS)
            })
        {
            return Err(BAD.into());
        }
        let lo = [a[0], a[1], 0.];
        let hi = [b[0], b[1], 0.];
        profile.extend([line(b, hi), line(hi, lo), line(lo, a)]);
        Ok(profile)
    }

    fn sheet(&self, p: &Patch, radius: f64, law: Option<&NetworkRadii>) -> R<Shell> {
        // Refine all strips together. A change in the crease sequence would
        // invalidate both the selection and the correspondence of the rows.
        let intervals: Vec<_> = p.v.knots.windows(2).filter(|w| w[0] < w[1]).collect();
        for count in [1, 2, 4, 8, 16] {
            let mut shell = Shell::default();
            let mut error = 0_f64;
            for interval in &intervals {
                for span in 0..count {
                    let mut rows = vec![];
                    for k in 0..=12 {
                        let f = (span * 12 + k) as f64 / (count * 12) as f64;
                        let t = interval[0] * (1. - f) + interval[1] * f;
                        let section = Self::station(p, t, self.width)?;
                        if section.turns != self.turns {
                            return Err(
                                "Fold crease changes sign or vanishes along the sheet".into()
                            );
                        }
                        let profile = section.profile(radius, law)?;
                        if span == 0 && k == 0 && interval[0] == 0. {
                            shell.plane(profile.clone(), mul(BASIS[1], -1.));
                        }
                        if span + 1 == count && k == 12 && interval[1] == 1. {
                            shell.plane(profile.clone(), BASIS[1]);
                        }
                        rows.push(
                            profile
                                .into_iter()
                                .map(|rail| {
                                    let chord = sub(xyz(*rail.last().unwrap()), xyz(rail[0]));
                                    (rail, cross(chord, BASIS[1]))
                                })
                                .collect(),
                        );
                    }
                    error = error.max(fit::strip(&mut shell, &rows)?);
                }
            }
            if error < 1e-9 {
                return Ok(shell);
            }
        }
        Err("Fold exceeds the transverse fit tolerance".into())
    }

    pub(super) fn build(&self, radius: f64, law: Option<&NetworkRadii>) -> R<Shell> {
        if let Some(chart) = &self.chart {
            return self.sheet(chart, radius, law);
        }
        let profile = self.profile(radius, law)?;
        let mut shell = Shell::default();
        let mut back = vec![];
        for edge in &profile {
            let far: Rail = edge
                .iter()
                .map(|&q| pole(add(xyz(q), mul(BASIS[1], self.width)), q[3]))
                .collect();
            let chord = sub(xyz(*edge.last().unwrap()), xyz(edge[0]));
            shell.patch(vec![edge.clone(), far.clone()], cross(chord, BASIS[1]));
            back.push(far);
        }
        shell.plane(profile, mul(BASIS[1], -1.));
        shell.plane(back, BASIS[1]);
        Ok(shell)
    }
}

// Intersect the half-lines dx*s + sign*dz > 0 for every control
// segment. Positive rational weights preserve strict projected order.
fn ordered<'a>(pairs: impl Iterator<Item = (&'a Pole, &'a Pole)>) -> bool {
    let mut ranges = [(f64::NEG_INFINITY, f64::INFINITY); 2];
    for (a, b) in pairs {
        let [dx, _, dz] = sub(xyz(*b), xyz(*a));
        if !dx.is_finite() || !dz.is_finite() {
            return false;
        }
        for ((lo, hi), sign) in ranges.iter_mut().zip([1., -1.]) {
            let need = EPS - sign * dz;
            if dx > 0. {
                *lo = lo.max(need / dx);
            } else if dx < 0. {
                *hi = hi.min(need / dx);
            } else if need >= 0. {
                *lo = *hi;
            }
        }
    }
    ranges.iter().any(|(lo, hi)| lo < hi)
}

// Positive-weight Bezier curves stay in their control hulls. Every
// contiguous subchain with a strict projection is simple. When a return
// loses that projection, certify separation from earlier spans by boxes.
fn simple(spans: &[Rail]) -> bool {
    if separated(spans) {
        return true;
    }
    if spans.len() > 64 {
        return false;
    }
    let refined: Vec<_> = spans
        .iter()
        .flat_map(|edge| {
            let (a, b) = split(edge, 0.5);
            [a, b]
        })
        .collect();
    separated(&refined)
}

fn separated(spans: &[Rail]) -> bool {
    let monotone =
        |chain: &[Rail]| ordered(chain.iter().flat_map(|e| e.iter().zip(e.iter().skip(1))));
    if monotone(spans) {
        return true;
    }
    if spans.len() > 128 {
        return false;
    }
    let bounds: Vec<_> = spans
        .iter()
        .map(|e| {
            [0, 2].map(|k| {
                e.iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| {
                        (lo.min(q[k]), hi.max(q[k]))
                    })
            })
        })
        .collect();
    for (i, span) in spans.iter().enumerate() {
        if !monotone(std::slice::from_ref(span)) {
            return false;
        }
        for j in (0..i).rev() {
            if monotone(&spans[j..=i]) {
                continue;
            }
            if j + 1 == i
                || !bounds[i]
                    .iter()
                    .zip(bounds[j])
                    .any(|(&(a, b), (c, d))| b + EPS < c || d + EPS < a)
            {
                return false;
            }
        }
    }
    true
}
