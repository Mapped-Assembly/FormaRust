//! Simultaneous rigid placement with six unknowns per moving part.
//! The starting pose chooses the local solution branch for free mechanisms.
use super::*;
pub(super) mod assembly;
mod motion;
mod reference;
use reference::Reference;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Relation {
    Coincident,
    Distance,
    Plane,
    Parallel,
    Perpendicular,
    Angle,
    Concentric,
    Revolute,
    Prismatic,
    Fixed,
}
fn z() -> P {
    BASIS[2]
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Constraint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    limits: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    drive: Option<f64>,
    kind: Relation,
    a: Id,
    b: Id,
    #[serde(default, skip_serializing_if = "Reference::is_center")]
    ref_a: Reference,
    #[serde(default, skip_serializing_if = "Reference::is_center")]
    ref_b: Reference,
    #[serde(default)]
    p: P,
    #[serde(default)]
    q: P,
    #[serde(default = "z")]
    u: P,
    #[serde(default = "z")]
    v: P,
    #[serde(default)]
    value: f64,
}
#[derive(Clone, Copy, Serialize)]
struct Frame {
    p: P,
    r: [P; 3],
}
impl Frame {
    fn advance(&mut self, d: &[f64]) {
        self.p = add(self.p, [d[0], d[1], d[2]]);
        let w = [d[3], d[4], d[5]];
        let a = norm(w);
        if a > 1e-15 {
            let k = unit(w);
            let (s, c) = a.sin_cos();
            self.r = self.r.map(|p| {
                add(
                    add(mul(p, c), mul(cross(k, p), s)),
                    mul(k, dot(k, p) * (1. - c)),
                )
            });
        }
    }
}
fn tangent(axis: P) -> P {
    let x = if axis[0].abs() < 0.9 {
        BASIS[0]
    } else {
        BASIS[1]
    };
    unit(sub(x, mul(axis, dot(x, axis))))
}
struct Row {
    id: usize,
    value: f64,
    angular: bool,
    unilateral: bool,
    parameter: Option<f64>,
}
// Signed shortest rotation in degrees. Keep the derivative continuous
// across the principal-angle seam when differentiating a driven joint.
fn wrap(angle: f64) -> f64 {
    (angle + 180.).rem_euclid(360.) - 180.
}
impl Constraint {
    fn coordinate(&self, frames: &BTreeMap<Id, Frame>) -> Option<f64> {
        let (a, b) = (frames[&self.a], frames[&self.b]);
        let axis = map(a.r, unit(self.u));
        match self.kind {
            Relation::Prismatic => Some(dot(
                axis,
                sub(add(b.p, map(b.r, self.q)), add(a.p, map(a.r, self.p))),
            )),
            Relation::Revolute => {
                let x = map(a.r, tangent(unit(self.u)));
                let y = map(b.r, tangent(unit(self.v)));
                Some(dot(axis, cross(x, y)).atan2(dot(x, y)).to_degrees())
            }
            _ => None,
        }
    }

    fn validate_joint(&self, index: usize) -> R<()> {
        let angular = matches!(self.kind, Relation::Revolute);
        let valid = |x: f64| !angular || x.abs() <= 180.;
        if (self.drive.is_some() || self.limits.is_some())
            && !matches!(self.kind, Relation::Revolute | Relation::Prismatic)
            || self.drive.is_some_and(|v| !valid(v))
            || self.limits.is_some_and(|[lo, hi]| {
                lo > hi || !valid(lo) || !valid(hi) || self.drive.is_some_and(|v| v < lo || v > hi)
            })
        {
            return Err(format!(
                "Invalid joint limits or drive in constraint {index} ({})",
                self.source.as_deref().unwrap_or("unnamed")
            ));
        }
        Ok(())
    }

    fn joint_row(&self, frames: &BTreeMap<Id, Frame>, id: usize) -> Option<Row> {
        let x = self.coordinate(frames)?;
        let twist = matches!(self.kind, Relation::Revolute);
        let error = |target| {
            if twist {
                wrap(x - target).to_radians()
            } else {
                x - target
            }
        };
        let (value, unilateral) = if let Some(target) = self.drive {
            (error(target), false)
        } else {
            let [lo, hi] = self.limits?;
            let value = if (lo..=hi).contains(&x) {
                0.
            } else if error(lo).abs() <= error(hi).abs() {
                error(lo)
            } else {
                error(hi)
            };
            (value, lo != hi)
        };
        Some(Row {
            id,
            value,
            angular: twist,
            unilateral,
            parameter: Some(x),
        })
    }

    fn residual(&self, frames: &BTreeMap<Id, Frame>, id: usize, out: &mut Vec<Row>) {
        let (a, b) = (frames[&self.a], frames[&self.b]);
        let d = sub(add(b.p, map(b.r, self.q)), add(a.p, map(a.r, self.p)));
        let (u, v) = (map(a.r, unit(self.u)), map(b.r, unit(self.v)));
        let mut push = |value, angular| {
            out.push(Row {
                id,
                value,
                angular,
                unilateral: false,
                parameter: None,
            })
        };
        use Relation::*;
        match self.kind {
            Distance if self.value > 0. => push(norm(d) - self.value, false),
            Coincident | Distance | Revolute | Fixed => {
                for x in d {
                    push(x, false)
                }
            }
            Plane => push(dot(u, d) - self.value, false),
            Concentric | Prismatic => {
                for x in cross(d, u) {
                    push(x, false)
                }
            }
            Perpendicular => push(dot(u, v), true),
            Angle => push(
                norm(cross(u, v)).atan2(dot(u, v)) - self.value.to_radians(),
                true,
            ),
            Parallel => (),
        }
        if matches!(
            self.kind,
            Parallel | Concentric | Revolute | Prismatic | Fixed | Plane
        ) {
            for x in sub(u, v) {
                push(x, true)
            }
        }
        if matches!(self.kind, Fixed | Prismatic) {
            let a = map(a.r, tangent(unit(self.u)));
            let b = map(b.r, tangent(unit(self.v)));
            for x in sub(a, b) {
                push(x, true)
            }
        }
    }
}
#[derive(Serialize)]
struct MateResidual {
    index: usize,
    redundant: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    coordinate: Option<f64>,
    source: Option<String>,
    max_mm: f64,
    max_angular_error: f64,
}
#[derive(Serialize)]
pub(super) struct Report {
    #[serde(skip)]
    resolved: Vec<Constraint>,
    frames: BTreeMap<Id, Frame>,
    mates: Vec<MateResidual>,
    dof: usize,
    rank: usize,
    iterations: usize,
    max_mm: f64,
    max_angular_error: f64,
}
fn linear(mut a: Vec<Vec<f64>>, mut b: Vec<f64>, tol: f64) -> (Vec<f64>, usize) {
    let n = b.len();
    let mut rank = 0;
    for j in 0..n {
        let Some(i) = (rank..n).max_by(|&i, &k| a[i][j].abs().total_cmp(&a[k][j].abs())) else {
            break;
        };
        if a[i][j].abs() <= tol {
            continue;
        }
        a.swap(rank, i);
        b.swap(rank, i);
        let f = a[rank][j];
        for v in &mut a[rank][j..] {
            *v /= f
        }
        b[rank] /= f;
        for i in 0..n {
            if i == rank {
                continue;
            }
            let f = a[i][j];
            for k in j..n {
                a[i][k] -= f * a[rank][k]
            }
            b[i] -= f * b[rank];
        }
        rank += 1;
    }
    (b, rank)
}
fn residuals(c: &[Constraint], f: &BTreeMap<Id, Frame>) -> Vec<Row> {
    let mut out = vec![];
    for (i, r) in c.iter().enumerate() {
        r.residual(f, i + 1, &mut out);
        if r.limits.is_some() || r.drive.is_some() {
            out.extend(r.joint_row(f, i + 1));
        }
    }
    out
}
fn cost(rows: &[Row]) -> f64 {
    rows.iter().map(|r| r.value * r.value).sum()
}
fn jacobian(c: &[Constraint], f: &BTreeMap<Id, Frame>, ids: &[Id], rows: &[Row]) -> Vec<Vec<f64>> {
    // Central differences in world translation (mm) and rotation (rad).
    let mut cols = vec![];
    let mut trial = f.clone();
    for &id in ids {
        for j in 0..6 {
            let mut d = [0.; 6];
            d[j] = 1e-6;
            let mut step = |d: &[f64]| {
                let a = trial.get_mut(&id).unwrap();
                *a = f[&id];
                a.advance(d);
                residuals(c, &trial)
            };
            let plus = step(&d);
            d[j] *= -1.;
            let minus = step(&d);
            cols.push(
                plus.iter()
                    .zip(minus)
                    .zip(rows)
                    .map(|((a, b), base)| {
                        // Hold the active stop fixed over both perturbations.
                        // Otherwise the nearest endpoint can change at the seam.
                        if base.unilateral && base.value == 0. {
                            return 0.;
                        }
                        let d = match (a.parameter, b.parameter) {
                            (Some(x), Some(y)) if a.angular => wrap(x - y).to_radians(),
                            (Some(x), Some(y)) => x - y,
                            _ => a.value - b.value,
                        };
                        d / 2e-6
                    })
                    .collect::<Vec<_>>(),
            );
        }
        trial.insert(id, f[&id]);
    }
    cols
}
// Pivoted modified Gram-Schmidt on the original Jacobian. Measuring rank
// after forming J^T J squares the conditioning and can hide a free joint.
fn mobility_basis(mut columns: Vec<Vec<f64>>, rows: &[Row]) -> Vec<Vec<f64>> {
    let magnitude = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    for c in &mut columns {
        // A stop still permits motion back into the interval. Only a
        // zero-width range or an explicit drive locks the joint.
        for (x, row) in c.iter_mut().zip(rows) {
            if row.unilateral {
                *x = 0.;
            }
        }
        let scale = magnitude(c).max(1.);
        for x in c {
            *x /= scale
        }
    }
    for i in 0..columns.len() {
        let (_, rest) = columns.split_at_mut(i);
        let pivot = (0..rest.len())
            .max_by(|&a, &b| magnitude(&rest[a]).total_cmp(&magnitude(&rest[b])))
            .unwrap();
        rest.swap(0, pivot);
        let (q, others) = rest.split_first_mut().unwrap();
        let scale = magnitude(q);
        if scale < 1e-7 {
            columns.truncate(i);
            break;
        }
        for x in q.iter_mut() {
            *x /= scale
        }
        for v in others {
            let proj: f64 = v.iter().zip(q.iter()).map(|(x, y)| x * y).sum();
            for (x, y) in v.iter_mut().zip(q.iter()) {
                *x -= proj * y
            }
        }
    }
    columns
}

// The orthonormal columns span the attainable residual changes. Project
// their rows in joint-first, source-key order to keep a deterministic set
// of independent mates. Never suppress a mate from the nonlinear solve.
fn redundant_mates(c: &[Constraint], rows: &[Row], basis: &[Vec<f64>]) -> Vec<bool> {
    let mut order: Vec<_> = (0..c.len()).collect();
    order.sort_by_key(|&i| {
        (
            !matches!(c[i].kind, Relation::Revolute | Relation::Prismatic),
            c[i].source.as_deref(),
            i,
        )
    });
    let mut redundant = vec![true; c.len()];
    let mut span: Vec<Vec<f64>> = vec![];
    for i in order {
        if span.len() == basis.len() {
            break;
        }
        for (j, _) in rows.iter().enumerate().filter(|(_, r)| r.id == i + 1) {
            let mut v: Vec<_> = basis.iter().map(|q| q[j]).collect();
            for _ in 0..2 {
                for q in &span {
                    let d: f64 = q.iter().zip(&v).map(|(a, b)| a * b).sum();
                    for (x, y) in v.iter_mut().zip(q) {
                        *x -= d * y;
                    }
                }
            }
            let size = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            if size > 1e-7 {
                redundant[i] = false;
                for x in &mut v {
                    *x /= size;
                }
                span.push(v);
            }
        }
    }
    redundant
}
fn normal_equations(cols: &[Vec<f64>], rows: &[Row]) -> (Vec<Vec<f64>>, Vec<f64>) {
    let a = cols
        .iter()
        .map(|x| {
            cols.iter()
                .map(|y| x.iter().zip(y).map(|(p, q)| p * q).sum())
                .collect()
        })
        .collect();
    let b = cols
        .iter()
        .map(|x| x.iter().zip(rows).map(|(p, q)| -p * q.value).sum())
        .collect();
    (a, b)
}
pub(super) fn solve(bodies: &mut [Body], grounded: &[Id], c: &[Constraint]) -> R<Report> {
    if c.is_empty() || c.len() > 96 || grounded.is_empty() {
        return Err("Ground an active body and define 1–96 constraints".into());
    }
    let resolved = reference::resolve(bodies, c)?;
    let c = resolved.as_slice();
    let seed: BTreeMap<_, _> = bodies
        .iter()
        .map(|b| {
            (
                b.id,
                Frame {
                    p: centre(b.bounds),
                    r: b.frame,
                },
            )
        })
        .collect();
    if grounded.iter().any(|i| !seed.contains_key(i)) {
        return Err("Missing grounded body".into());
    }
    let mut sources = BTreeSet::new();
    let mut linked = BTreeSet::new();
    for (i, r) in c.iter().enumerate() {
        if let Some(key) = &r.source {
            if key.is_empty()
                || key.len() > 64
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                || !sources.insert(key)
            {
                return Err(format!(
                    "Invalid or duplicate constraint source at {}",
                    i + 1
                ));
            }
        }
        r.validate_joint(i + 1)?;
        if r.a == r.b
            || !seed.contains_key(&r.a)
            || !seed.contains_key(&r.b)
            || norm(r.u) < EPS
            || norm(r.v) < EPS
            || matches!(r.kind, Relation::Distance) && r.value < 0.
            || matches!(r.kind, Relation::Angle) && !(0.0..=180.).contains(&r.value)
        {
            return Err(format!(
                "Invalid body, axis or value in constraint {}",
                i + 1
            ));
        }
        linked.extend([r.a, r.b]);
    }
    let ids: Vec<_> = linked
        .into_iter()
        .filter(|id| !grounded.contains(id))
        .collect();
    if ids.len() > 16 {
        return Err("Maximum 16 moving parts per solve".into());
    }
    let Fit {
        frames: f,
        rows,
        columns,
        iteration,
        mm,
        ang,
    } = fit(&seed, &ids, c).map_err(|failure| isolate(&seed, &ids, c, failure))?;
    let basis = mobility_basis(columns, &rows);
    let rank = basis.len();
    let redundant = redundant_mates(c, &rows, &basis);
    for body in bodies.iter_mut().filter(|b| ids.contains(&b.id)) {
        let dest = f[&body.id];
        let origin = centre(body.bounds);
        let rot = BASIS.map(|u| map(dest.r, body.frame.map(|axis| dot(u, axis))));
        let delta = sub(dest.p, map(rot, origin));
        let move_point = |p| add(map(rot, p), delta);
        for p in body.mesh.iter_mut().flatten() {
            *p = move_point(*p);
            if p.iter().any(|q| !q.is_finite() || q.abs() > 1e6) {
                return Err("Solved pose outside modeling range".into());
            }
        }
        body.bounds = bounds(&body.mesh);
        body.frame = dest.r;
        for (_, p, q) in &mut body.blend_edges {
            *p = move_point(*p);
            *q = move_point(*q)
        }
        if let Some(s) = &mut body.spatial {
            s.align(rot, delta)
        }
        if let Some(s) = &mut body.shape {
            s.align(rot, delta)
        }
        if let Some((_, s)) = &mut body.patch {
            s.align(rot, delta)
        }
    }
    let mut mates: Vec<_> = c
        .iter()
        .enumerate()
        .map(|(i, constraint)| MateResidual {
            index: i + 1,
            coordinate: constraint.coordinate(&f),
            redundant: redundant[i],
            source: constraint.source.clone(),
            max_mm: 0.,
            max_angular_error: 0.,
        })
        .collect();
    for row in rows {
        let mate = &mut mates[row.id - 1];
        let peak = if row.angular {
            &mut mate.max_angular_error
        } else {
            &mut mate.max_mm
        };
        *peak = peak.max(row.value.abs());
    }
    Ok(Report {
        resolved,
        frames: f,
        mates,
        rank,
        dof: ids.len() * 6 - rank,
        iterations: iteration,
        max_mm: mm,
        max_angular_error: ang,
    })
}

struct Fit {
    frames: BTreeMap<Id, Frame>,
    rows: Vec<Row>,
    columns: Vec<Vec<f64>>,
    iteration: usize,
    mm: f64,
    ang: f64,
}
struct Failure {
    residuals: BTreeSet<usize>,
    mm: f64,
    ang: f64,
}

fn fit(seed: &BTreeMap<Id, Frame>, ids: &[Id], c: &[Constraint]) -> Result<Fit, Failure> {
    let mut f = seed.clone();
    let mut damping = 1e-4;
    for iteration in 0..=80 {
        let rows = residuals(c, &f);
        let columns = jacobian(c, &f, ids, &rows);
        let maximum = |angular| {
            rows.iter()
                .filter(|r| r.angular == angular)
                .map(|r| r.value.abs())
                .fold(0., f64::max)
        };
        let (mm, ang) = (maximum(false), maximum(true));
        if mm <= 1e-6 && ang <= 1e-8 && cost(&rows).is_finite() {
            return Ok(Fit {
                frames: f,
                rows,
                columns,
                iteration,
                mm,
                ang,
            });
        }
        if iteration == 80 || damping > 1e10 || ids.is_empty() {
            let conflicts: BTreeSet<_> = rows
                .iter()
                .filter(|r| r.value.abs() > if r.angular { 1e-8 } else { 1e-6 })
                .map(|r| r.id)
                .collect();
            return Err(Failure {
                residuals: conflicts,
                mm,
                ang,
            });
        }
        let (mut a, b) = normal_equations(&columns, &rows);
        for (i, row) in a.iter_mut().enumerate() {
            row[i] += damping
        }
        let (delta, _) = linear(a, b, 1e-16);
        let mut next = f.clone();
        for (id, d) in ids.iter().zip(delta.chunks(6)) {
            next.get_mut(id).unwrap().advance(d);
        }
        if cost(&residuals(c, &next)) < cost(&rows) {
            f = next;
            damping = (damping * 0.25).max(1e-12)
        } else {
            damping *= 10.
        }
    }
    unreachable!()
}

// Replay only the numerical problem. No geometry build, document mutation,
// or recursive diagnostics. A local solve failure is not proof of infeasibility.
fn isolate(seed: &BTreeMap<Id, Frame>, ids: &[Id], c: &[Constraint], failure: Failure) -> String {
    let mut set: Vec<_> = (0..c.len()).collect();
    let mut budget = 24;
    let mut probe = |indices: &[usize]| -> Option<bool> {
        if indices.is_empty() {
            return Some(false);
        }
        if budget == 0 || indices.len() > 24 {
            return None;
        }
        let subset: Vec<_> = indices.iter().map(|&i| c[i].clone()).collect();
        let active: Vec<_> = ids
            .iter()
            .copied()
            .filter(|id| subset.iter().any(|r| r.a == *id || r.b == *id))
            .collect();
        if active.len() > 4 {
            return None;
        }
        budget -= 1;
        Some(fit(seed, &active, &subset).is_err())
    };
    let residuals: Vec<_> = failure.residuals.iter().map(|i| i - 1).collect();
    if residuals.len() < set.len() && probe(&residuals) == Some(true) {
        set = residuals.clone();
    }
    // Restart after each deletion so every single removal from the
    // reported core has actually converged, even on nonlinear branches.
    let mut index = 0;
    while index < set.len() {
        let mut trial = set.clone();
        trial.remove(index);
        match probe(&trial) {
            Some(true) => {
                set = trial;
                index = 0;
            }
            Some(false) => index += 1,
            None => break,
        }
    }
    let reason = if index != set.len() {
        set = residuals;
        "isolation budget reached, residual rows only"
    } else if set.len() == 1 {
        "single mate did not converge"
    } else {
        "isolated conflict from starting pose, each single removal converged"
    };
    let labels = set
        .iter()
        .map(|&i| match &c[i].source {
            Some(key) => format!("{} ({key})", i + 1),
            None => (i + 1).to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Unsolved constraints {{{labels}}} · {reason} · full residual {:.6} mm, {:.7} angular",
        failure.mm, failure.ang
    )
}

/// A grounded support frame at its offset anchor, and a local child face.
/// Stock face tangents use the same convention as the revolute coordinate.
pub(crate) struct FaceMate<'a> {
    pub support: &'a str,
    pub anchor: P,
    pub axes: [P; 3],
    pub normal: P,
    pub child_point: P,
    pub child_inward: P,
    pub roll_deg: Option<f64>,
}

/// Fit only the pending child. Accepted support frames remain immutable.
pub(crate) fn fit_faces(origin: P, axes: [P; 3], mates: &[FaceMate<'_>]) -> R<(P, [P; 3])> {
    let mut frames = BTreeMap::from([(0, Frame { p: origin, r: axes })]);
    let mut constraints = Vec::new();
    for (i, m) in mates.iter().enumerate() {
        let a = i as Id + 1;
        frames.insert(
            a,
            Frame {
                p: m.anchor,
                r: m.axes,
            },
        );
        constraints.push(Constraint {
            kind: Relation::Revolute,
            a,
            b: 0,
            p: [0.; 3],
            q: m.child_point,
            u: m.normal,
            v: m.child_inward,
            drive: m.roll_deg.map(wrap),
            limits: None,
            source: Some(m.support.into()),
            ref_a: Reference::Datum,
            ref_b: Reference::Datum,
            value: 0.,
        });
    }
    let solution = fit(&frames, &[0], &constraints).map_err(|e| {
        let ids = e
            .residuals
            .iter()
            .map(|i| mates[*i - 1].support)
            .collect::<Vec<_>>();
        format!(
            "Contradictory face mates on {ids:?} ({:.3e} mm, {:.3e} rad)",
            e.mm, e.ang
        )
    })?;
    let f = solution.frames[&0];
    Ok((f.p, f.r))
}
