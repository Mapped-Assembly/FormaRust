//! Return folds in a rational extrusion. Work in section coordinates,
//! where an overhang has a single parameter even at a vertical tangent.
use super::*;

const BAD: &str = "Fold contacts overlap or leave their spans";

pub(super) struct Fold {
    spans: Vec<Rail>,
    width: f64,
    turns: Vec<i8>,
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
        if p.v.degree != 1
            || p.net.len() < 3
            || p.net.iter().any(|r| r.len() != 2)
            || !p.net.windows(2).any(|r| r[0][0][0] > r[1][0][0])
            || p.net.first() == p.net.last()
        {
            return Ok(None);
        }
        p.u.validate(p.net.len())?;
        p.v.validate(2)?;
        let first = p.net[0][0];
        let last = p.net.last().unwrap()[0];
        let width = p.net[0][1][1] - first[1];
        positive(width)?;
        if !(4..=56).contains(&p.steps)
            || last[0] <= first[0]
            || p.net.iter().any(|row| {
                let [x, y, z, w] = row[0];
                row[1] != [x, p.net[0][1][1], z, w]
                    || y != first[1]
                    || z < 0.001
                    || !(0.001..=1000.).contains(&w)
                    || x < first[0]
                    || x > last[0]
            })
            || p.net.windows(2).any(|r| r[0][0][2] >= r[1][0][2])
        {
            return Err("Expected a height-ordered extruded return fold".into());
        }
        let d = p.u.degree;
        if !(p.net.len() - 1).is_multiple_of(d)
            || p.u.knots[d + 1..p.net.len()]
                .chunks(d)
                .any(|c| c.iter().any(|&k| k != c[0]))
        {
            return Err("Use full-multiplicity span breaks on return folds".into());
        }
        let spans: Vec<Rail> = p
            .net
            .windows(d + 1)
            .step_by(d)
            .map(|rows| rows.iter().map(|r| r[0]).collect())
            .collect();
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
        Ok(Some(Self {
            spans,
            width,
            turns,
        }))
    }

    pub(super) fn targets(&self, s: &Solid, picks: &mut Picks) {
        for (i, &turn) in self.turns.iter().enumerate() {
            if turn != 0 {
                let a = xyz(self.spans[i + 1][0]);
                let b = add(a, mul(BASIS[1], self.width));
                picks.push(
                    NETWORK,
                    format!("fold/{:?}", self.turns),
                    &[s.world(a), s.world(b)],
                );
            }
        }
    }

    pub(super) fn build(&self, radius: f64, law: Option<&NetworkRadii>) -> R<Shell> {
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
                p[3] *= ratio.powf(j as f64 / degree as f64) / w;
            }
            profile.push(trimmed);
            if !arc.is_empty() {
                profile.push(arc);
            }
            start = next;
        }
        let a = xyz(profile[0][0]);
        let b = xyz(*profile.last().unwrap().last().unwrap());
        if profile.iter().any(|e| {
            e.windows(2).any(|w| w[0][2] >= w[1][2])
                || e.iter().any(|q| q[0] < a[0] - EPS || q[0] > b[0] + EPS)
        }) {
            return Err(BAD.into());
        }
        let lo = [a[0], a[1], 0.];
        let hi = [b[0], b[1], 0.];
        profile.extend([line(b, hi), line(hi, lo), line(lo, a)]);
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
