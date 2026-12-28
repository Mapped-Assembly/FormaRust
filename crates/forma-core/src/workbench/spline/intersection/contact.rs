//! Decide containment without turning a double root into a tiny trim.
//! For identical projected nets and weights the sign is the sign of
//! the difference of homogeneous height numerators. A level surface
//! needs no shared parameterization.
use super::*;
type Grid = Vec<Vec<f64>>;

fn halves(values: &[f64]) -> [Vec<f64>; 2] {
    let mut row = values.to_vec();
    let (mut left, mut right) = (vec![], vec![]);
    while !row.is_empty() {
        left.push(row[0]);
        right.push(row[row.len() - 1]);
        for i in 1..row.len() {
            row[i - 1] = (row[i - 1] + row[i]) * 0.5
        }
        row.pop();
    }
    right.reverse();
    [left, right]
}
pub(super) fn split(grid: &Grid) -> [Grid; 2] {
    let mut halves_out = [vec![], vec![]];
    for j in 0..grid[0].len() {
        let column = grid.iter().map(|row| row[j]).collect::<Vec<_>>();
        for (out, part) in halves_out.iter_mut().zip(halves(&column)) {
            out.push(part)
        }
    }
    halves_out
}
// A certificate is allowed to fail. Never accept a sampled maximum as
// proof of tangency. The split transposes, so alternate u and v.
fn below(g: &Grid, sign: f64, depth: usize) -> bool {
    if g.iter().flatten().all(|v| v * sign <= 0.) {
        return true;
    }
    if depth == 0
        || [0, g.len() - 1]
            .iter()
            .any(|&i| [0, g[0].len() - 1].iter().any(|&j| g[i][j] * sign > 0.))
    {
        return false;
    }
    split(g).iter().all(|p| below(p, sign, depth - 1))
}
fn coefficients<'a>(a: &'a Patch, b: &'a Patch) -> Option<(&'a Patch, Grid, usize)> {
    let level = |p: &Patch| {
        let h = p.net[0][0][2];
        p.net.iter().flatten().all(|q| q[2] == h).then_some(h)
    };
    let aligned = a.u.knots == b.u.knots
        && a.u.degree == b.u.degree
        && a.v.knots == b.v.knots
        && a.v.degree == b.v.degree
        && a.net
            .iter()
            .flatten()
            .zip(b.net.iter().flatten())
            .all(|(p, q)| p[0] == q[0] && p[1] == q[1] && p[3] == q[3]);
    let (net, constant, sign) = if let Some(h) = level(b) {
        (a, Some(h), 1.)
    } else if let Some(h) = level(a) {
        (b, Some(h), -1.)
    } else if aligned {
        (a, None, 1.)
    } else {
        return None;
    };
    let g: Grid = net
        .net
        .iter()
        .enumerate()
        .map(|(i, r)| {
            r.iter()
                .enumerate()
                .map(|(j, p)| {
                    let h = constant.unwrap_or_else(|| b.net[i][j][2]);
                    sign * (p[2] - h) * p[3]
                })
                .collect()
        })
        .collect();
    let depth = if net.net.len() == net.u.degree + 1 && net.net[0].len() == net.v.degree + 1 {
        12
    } else {
        0
    };
    Some((net, g, depth))
}
pub(super) fn order(a: &Patch, b: &Patch) -> Option<std::cmp::Ordering> {
    let (_, g, depth) = coefficients(a, b)?;
    if g.iter().flatten().all(|v| *v == 0.) {
        Some(std::cmp::Ordering::Equal)
    } else if below(&g, 1., depth) {
        Some(std::cmp::Ordering::Less)
    } else if below(&g, -1., depth) {
        Some(std::cmp::Ordering::Greater)
    } else {
        None
    }
}

// A closed island of opposite sign contains an interior extremum of the
// signed homogeneous numerator, even for nonuniform positive weights.
// Its partial derivatives are Bernstein polynomials whose coefficients
// are scaled first differences. Exclude boxes with a strictly monotone
// direction. Subdivide the remaining boxes until their sign is known.
fn monotone(mut deltas: impl Iterator<Item = f64> + Clone) -> bool {
    deltas.clone().all(|d| d > 0.) || deltas.all(|d| d < 0.)
}

struct Search<'a> {
    patch: &'a Patch,
    budget: usize,
    seeds: Vec<P>,
}
impl Search<'_> {
    fn visit(&mut self, g: &Grid, u: f64, v: f64, size: f64) -> R<()> {
        self.budget = self.budget.checked_sub(1).ok_or(AMBIGUOUS)?;
        if g.iter().flatten().all(|&h| h <= 0.)
            || monotone(
                g.windows(2)
                    .flat_map(|r| r[1].iter().zip(&r[0]).map(|(b, a)| b - a)),
            )
            || monotone(g.iter().flat_map(|r| r.windows(2).map(|p| p[1] - p[0])))
        {
            return Ok(());
        }
        let half = size * 0.5;
        if g.iter().flatten().all(|&h| h > 0.) {
            // Use the interior of a sign-definite box. Never put the
            // station directly on a control point or dyadic split.
            self.seeds
                .push(self.patch.at(u + 0.487 * size, v + 0.513 * size));
            return Ok(());
        }
        if size <= 1. / 65536. {
            return Err(AMBIGUOUS.into());
        }
        for (i, strip) in split(g).iter().enumerate() {
            for (j, cell) in split(strip).iter().enumerate() {
                self.visit(cell, u + i as f64 * half, v + j as f64 * half, half)?;
            }
        }
        Ok(())
    }
}

pub(in crate::workbench) fn seeds(a: &Patch, b: &Patch) -> R<Vec<P>> {
    let Some((patch, mut g, depth)) = coefficients(a, b) else {
        return Ok(vec![]);
    };
    if depth == 0 {
        return Ok(vec![]);
    }
    if g[0][0] > 0. {
        for h in g.iter_mut().flatten() {
            *h = -*h;
        }
    }
    let mut search = Search {
        patch,
        budget: 4096,
        seeds: vec![],
    };
    search.visit(&g, 0., 0., 1.)?;
    Ok(search.seeds)
}
