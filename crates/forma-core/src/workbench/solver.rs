//! Simultaneous rigid placement with six unknowns per moving part.
//! The starting pose chooses the local solution branch for free mechanisms.
use super::*;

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
    kind: Relation,
    a: Id,
    b: Id,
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
#[derive(Clone, Copy)]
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
}
impl Constraint {
    fn residual(&self, frames: &BTreeMap<Id, Frame>, id: usize, out: &mut Vec<Row>) {
        let (a, b) = (frames[&self.a], frames[&self.b]);
        let d = sub(add(b.p, map(b.r, self.q)), add(a.p, map(a.r, self.p)));
        let (u, v) = (map(a.r, unit(self.u)), map(b.r, unit(self.v)));
        let mut push = |value, angular| out.push(Row { id, value, angular });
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
    source: Option<String>,
    max_mm: f64,
    max_angular_error: f64,
}
#[derive(Serialize)]
pub(super) struct Report {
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
        r.residual(f, i + 1, &mut out)
    }
    out
}
fn cost(rows: &[Row]) -> f64 {
    rows.iter().map(|r| r.value * r.value).sum()
}
fn jacobian(c: &[Constraint], f: &BTreeMap<Id, Frame>, ids: &[Id]) -> Vec<Vec<f64>> {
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
                    .map(|(a, b)| (a.value - b.value) / 2e-6)
                    .collect::<Vec<_>>(),
            );
        }
        trial.insert(id, f[&id]);
    }
    cols
}
// Pivoted modified Gram-Schmidt on the original Jacobian. Measuring rank
// after forming J^T J squares the conditioning and can hide a free joint.
fn mobility_rank(mut columns: Vec<Vec<f64>>) -> usize {
    let magnitude = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    for c in &mut columns {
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
            return i;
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
    columns.len()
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
    let mut f: BTreeMap<_, _> = bodies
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
    if grounded.iter().any(|i| !f.contains_key(i)) {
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
        if r.a == r.b
            || !f.contains_key(&r.a)
            || !f.contains_key(&r.b)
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
    let mut damping = 1e-4;
    for iteration in 0..=80 {
        let rows = residuals(c, &f);
        let columns = jacobian(c, &f, &ids);
        let maximum = |angular| {
            rows.iter()
                .filter(|r| r.angular == angular)
                .map(|r| r.value.abs())
                .fold(0., f64::max)
        };
        let (mm, ang) = (maximum(false), maximum(true));
        if mm <= 1e-6 && ang <= 1e-8 && cost(&rows).is_finite() {
            let rank = mobility_rank(columns);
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
            return Ok(Report {
                mates,
                rank,
                dof: ids.len() * 6 - rank,
                iterations: iteration,
                max_mm: mm,
                max_angular_error: ang,
            });
        }
        if iteration == 80 || damping > 1e10 || ids.is_empty() {
            let conflicts: BTreeSet<_> = rows
                .iter()
                .filter(|r| r.value.abs() > if r.angular { 1e-8 } else { 1e-6 })
                .map(|r| r.id)
                .collect();
            let labels = conflicts
                .iter()
                .map(|&i| match &c[i - 1].source {
                    Some(key) => format!("{i} ({key})"),
                    None => i.to_string(),
                })
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!(
                "Unsolved constraints {{{labels}}} · residual {mm:.6} mm, {ang:.7} angular"
            ));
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
