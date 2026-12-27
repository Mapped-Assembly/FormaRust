//! Oriented line/circle arrangement. Material is always left of the boundary.
use super::*;
use std::f64::consts::{PI, TAU};
pub(super) fn xy(x: f64, y: f64) -> P {
    [x, y, 0.]
}
pub(super) fn left(p: P) -> P {
    xy(-p[1], p[0])
}
fn det(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn angle(a: P, b: P) -> f64 {
    det(a, b).atan2(dot(a, b))
}
pub(super) fn near(a: P, b: P) -> bool {
    norm(sub(a, b)) < EPS
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Edge {
    pub a: P,
    pub b: P,
    pub center: Option<P>,
    pub ccw: bool,
}
pub(crate) type Loop = Vec<Edge>;
pub(crate) type Region = Vec<Loop>;
impl Edge {
    pub fn line(a: P, b: P) -> Self {
        Self {
            a,
            b,
            center: None,
            ccw: true,
        }
    }
    pub fn arc(a: P, b: P, c: P, ccw: bool) -> Self {
        Self {
            a,
            b,
            center: Some(c),
            ccw,
        }
    }
    pub fn reverse(self) -> Self {
        Self {
            a: self.b,
            b: self.a,
            ccw: !self.ccw,
            ..self
        }
    }
    pub fn sweep(self) -> f64 {
        let Some(c) = self.center else { return 0. };
        let t = angle(sub(self.a, c), sub(self.b, c));
        if self.ccw {
            t.rem_euclid(TAU)
        } else {
            -(-t).rem_euclid(TAU)
        }
    }
    pub fn at(self, t: f64) -> P {
        if t == 0. {
            return self.a;
        }
        if t == 1. {
            return self.b;
        }
        if let Some(c) = self.center {
            let d = sub(self.a, c);
            let (s, k) = (t * self.sweep()).sin_cos();
            add(c, add(mul(d, k), mul(left(d), s)))
        } else {
            add(self.a, mul(sub(self.b, self.a), t))
        }
    }
    pub fn dir(self, p: P) -> P {
        if let Some(c) = self.center {
            mul(unit(left(sub(p, c))), if self.ccw { 1. } else { -1. })
        } else {
            unit(sub(self.b, self.a))
        }
    }
    pub fn radius(self) -> f64 {
        self.center.map_or(0., |c| norm(sub(self.a, c)))
    }
    pub fn param(self, p: P) -> Option<f64> {
        if near(self.a, p) {
            return Some(0.);
        }
        if near(self.b, p) {
            return Some(1.);
        }
        let t = if let Some(c) = self.center {
            if (norm(sub(p, c)) - self.radius()).abs() > EPS {
                return None;
            }
            let s = self.sweep();
            (angle(sub(self.a, c), sub(p, c)) * s.signum()).rem_euclid(TAU) / s.abs()
        } else {
            let d = sub(self.b, self.a);
            if det(d, sub(p, self.a)).abs() > EPS * norm(d) {
                return None;
            }
            dot(sub(p, self.a), d) / dot(d, d)
        };
        (t > 0. && t < 1.).then_some(t)
    }
    fn offset(self, d: f64) -> R<Self> {
        let shift = |p| add(p, mul(left(self.dir(p)), d));
        if self.center.is_some() && self.radius() - if self.ccw { d } else { -d } <= EPS {
            return Err("Fillet consumes adjacent arc".into());
        }
        Ok(Self {
            a: shift(self.a),
            b: shift(self.b),
            ..self
        })
    }
    // Intersect untrimmed supports. Coincident supports are split at endpoints separately.
    pub(super) fn hits(self, b: Self) -> Vec<P> {
        let roots = |p: P, u: P, q: f64| {
            let tol = 32. * f64::EPSILON * self.radius().max(b.radius()).powi(2) + EPS * EPS;
            if q < -tol {
                vec![]
            } else if q <= tol {
                vec![p]
            } else {
                let d = mul(u, q.sqrt());
                vec![add(p, d), sub(p, d)]
            }
        };
        match (self.center, b.center) {
            (None, None) => {
                let u = self.dir(self.a);
                let v = b.dir(b.a);
                let k = det(u, v);
                if k.abs() < 1e-12 {
                    vec![]
                } else {
                    vec![add(self.a, mul(u, det(sub(b.a, self.a), v) / k))]
                }
            }
            (None, Some(c)) => {
                let u = self.dir(self.a);
                let p = add(self.a, mul(u, dot(sub(c, self.a), u)));
                roots(p, u, b.radius().powi(2) - dot(sub(c, p), sub(c, p)))
            }
            (Some(_), None) => b.hits(self),
            (Some(c), Some(d)) => {
                let v = sub(d, c);
                let l = norm(v);
                if l < EPS {
                    return vec![];
                }
                let (r, s) = (self.radius(), b.radius());
                if l > r + s + EPS || l < (r - s).abs() - EPS {
                    return vec![];
                }
                let t = (r * r - s * s + l * l) / (2. * l);
                roots(add(c, mul(v, t / l)), left(unit(v)), r * r - t * t)
            }
        }
    }
    pub fn split(self, points: &[P]) -> Loop {
        let mut cut = vec![0., 1.];
        cut.extend(points.iter().filter_map(|&p| self.param(p)));
        cut.sort_by(f64::total_cmp);
        cut.dedup_by(|a, b| near(self.at(*a), self.at(*b)));
        cut.windows(2)
            .map(|t| Self {
                a: self.at(t[0]),
                b: self.at(t[1]),
                ..self
            })
            .collect()
    }
    pub fn sample(self) -> Face {
        let n = (self.sweep().abs() / (PI / 48.) - 1e-10).ceil().max(1.) as usize;
        (0..n).map(|i| self.at(i as f64 / n as f64)).collect()
    }
}
pub(super) fn area(w: &Loop) -> f64 {
    w.iter()
        .map(|e| {
            let t = e.sweep();
            0.5 * (det(e.a, e.b) + e.radius().powi(2) * (t - t.sin()))
        })
        .sum()
}
pub(super) fn contains(r: &[Loop], p: P) -> bool {
    // Rotate the test ray away from vertices. Count only true arc crossings.
    let mut d = xy(1., 0.);
    for i in 0..32 {
        let a = i as f64 * 0.231;
        d = xy(a.cos(), a.sin());
        if r.iter().flatten().all(|e| det(d, sub(e.a, p)).abs() > EPS) {
            break;
        }
    }
    let mut inside = false;
    let ray = Edge::line(p, add(p, d));
    for &e in r.iter().flatten() {
        for x in ray.hits(e) {
            if dot(d, sub(x, p)) > 0. && e.param(x).is_some() && det(d, e.dir(x)).abs() > 1e-9 {
                inside = !inside
            }
        }
    }
    inside
}
pub(super) fn chain(mut pieces: Loop) -> R<Region> {
    let mut loops = vec![];
    while let Some(first) = pieces.pop() {
        let mut w = vec![first];
        let mut b = first.b;
        while !near(b, first.a) {
            let mut hits = pieces.iter().enumerate().filter(|(_, e)| near(e.a, b));
            let (i, _) = hits.next().ok_or("Open contour after intersection")?;
            if hits.next().is_some() {
                return Err("Ambiguous point contact. Separate the touching edges.".into());
            }
            let mut e = pieces.swap_remove(i);
            e.a = b;
            b = e.b;
            w.push(e)
        }
        w.last_mut().unwrap().b = first.a;
        if area(&w).abs() < EPS * EPS {
            return Err("Degenerate contour".into());
        }
        loops.push(w)
    }
    Ok(loops)
}
fn split_against(a: &Region, b: &Region) -> Loop {
    let mut pieces = vec![];
    for &e in a.iter().flatten() {
        let mut points = vec![];
        for &other in b.iter().flatten() {
            points.push(other.a);
            points.extend(
                e.hits(other)
                    .into_iter()
                    .filter(|&p| other.param(p).is_some()),
            )
        }
        pieces.extend(e.split(&points));
    }
    pieces
}
pub(super) fn combine(a: &Region, b: &Region, op: Mode) -> R<Region> {
    if a.is_empty() || b.is_empty() {
        return Ok(match op {
            Mode::Intersect => vec![],
            Mode::Union if a.is_empty() => b.clone(),
            _ => a.clone(),
        });
    }
    let keep = |x: bool, y: bool| match op {
        Mode::Union => x || y,
        Mode::Cut => x && !y,
        Mode::Intersect => x && y,
    };
    let mut boundary = vec![];
    for (r, s, swap) in [(a, b, false), (b, a, true)] {
        for e in split_against(r, s) {
            let p = e.at(0.5);
            let same = s
                .iter()
                .flatten()
                .find(|f| f.param(p).is_some() && det(e.dir(p), f.dir(p)).abs() < 1e-7);
            let (l, r) = if let Some(other) = same {
                if swap {
                    continue;
                }
                let aligned = dot(e.dir(p), other.dir(p)) > 0.;
                (keep(true, aligned), keep(false, !aligned))
            } else {
                let inside = contains(s, p);
                if swap {
                    (keep(inside, true), keep(inside, false))
                } else {
                    (keep(true, inside), keep(false, inside))
                }
            };
            if l != r {
                boundary.push(if l { e } else { e.reverse() })
            }
        }
    }
    chain(boundary)
}
pub(super) fn validate(r: &Region) -> R<()> {
    if r.is_empty() || r.iter().map(Vec::len).sum::<usize>() > 600 {
        return Err("Expected 1–600 profile edges".into());
    }
    for w in r {
        if w.len() < 2 {
            return Err("Incomplete loop".into());
        }
        for (i, &e) in w.iter().enumerate() {
            if !near(e.b, w[(i + 1) % w.len()].a)
                || near(e.a, e.b)
                || e.a[2] != 0.
                || e.center.is_some_and(|c| {
                    c[2] != 0.
                        || (norm(sub(e.b, c)) - e.radius()).abs() > EPS
                        || e.sweep().abs() > PI + EPS
                })
            {
                return Err("Invalid line or arc endpoints".into());
            }
        }
    }
    let all: Vec<_> = r.iter().flatten().copied().collect();
    for (i, &a) in all.iter().enumerate() {
        for &b in &all[..i] {
            if near(a.a, b.a) || a.param(b.at(0.5)).is_some() || b.param(a.at(0.5)).is_some() {
                return Err("Coincident or touching contours".into());
            }
            for p in a.hits(b) {
                if let (Some(t), Some(s)) = (a.param(p), b.param(p)) {
                    if (t != 0. && t != 1.) || (s != 0. && s != 1.) {
                        return Err("Crossing profile edges".into());
                    }
                }
            }
        }
    }
    if r.iter().map(area).sum::<f64>() <= EPS {
        return Err("Missing positive material area".into());
    }
    Ok(())
}
pub(super) fn fillet(r: &Region, radius: f64, corner: usize) -> R<Region> {
    fillet_set(r, radius, corner, None)
}
pub(in crate::workbench) fn fillet_set(
    r: &Region,
    radius: f64,
    corner: usize,
    radii: Option<&[f64]>,
) -> R<Region> {
    positive(radius)?;
    if radii.is_some_and(|v| v.len() != r.iter().map(Vec::len).sum::<usize>()) {
        return Err("Expected one axial radius per prism vertex".into());
    }
    let mut result = vec![];
    let mut number = 0;
    let mut changed = false;
    for w in r {
        let mut edges = w.clone();
        let mut blends = BTreeMap::new();
        for (i, b) in w.iter().copied().enumerate() {
            number += 1;
            if corner != 0 && number != corner {
                continue;
            }
            let j = (i + w.len() - 1) % w.len();
            let a = w[j];
            let v = b.a;
            let turn = angle(a.dir(v), b.dir(v));
            if turn.abs() < 1e-8 {
                continue;
            }
            let size = radii.map_or(radius, |v| v[number - 1]);
            positive(size)?;
            let d = size * turn.signum();
            let center = a
                .offset(d)?
                .hits(b.offset(d)?)
                .into_iter()
                .min_by(|&p, &q| norm(sub(p, v)).total_cmp(&norm(sub(q, v))))
                .ok_or("Offset curves do not meet")?;
            let foot = |e: Edge| {
                if let Some(c) = e.center {
                    add(c, mul(unit(sub(center, c)), e.radius()))
                } else {
                    sub(center, mul(left(e.dir(v)), d))
                }
            };
            let p = foot(a);
            let q = foot(b);
            if edges[j].param(p).is_none()
                || edges[i].param(q).is_none()
                || near(p, edges[j].a)
                || near(q, edges[i].b)
            {
                return Err("Fillet radius exceeds available edge".into());
            }
            edges[j].b = p;
            edges[i].a = q;
            blends.insert(i, Edge::arc(p, q, center, turn > 0.));
            changed = true;
        }
        let mut next = vec![];
        for (i, e) in edges.into_iter().enumerate() {
            if let Some(&arc) = blends.get(&i) {
                next.push(arc)
            }
            next.push(e)
        }
        result.push(next)
    }
    if !changed {
        return Err("Choose a non-tangent corner".into());
    }
    validate(&result)?;
    Ok(result)
}

pub(super) fn boundary_contact(a: &Region, b: &Region) -> bool {
    for &e in a.iter().flatten() {
        for &f in b.iter().flatten() {
            if e.param(f.a).is_some()
                || f.param(e.a).is_some()
                || e.hits(f)
                    .iter()
                    .any(|&p| e.param(p).is_some() && f.param(p).is_some())
            {
                return true;
            }
        }
    }
    false
}

pub(super) fn contact(a: &Region, b: &Region) -> bool {
    boundary_contact(a, b)
        || a.iter().any(|w| contains(b, w[0].a))
        || b.iter().any(|w| contains(a, w[0].a))
}
