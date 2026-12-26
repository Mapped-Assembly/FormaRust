//! Dual cells for an envelope of affine offsets of one curved graph.
//! In XY each owner occupies a convex region. A pair of owners meets
//! on one straight segment, with either two junctions or one exterior exit.
use super::*;

type Site = (P, [usize; 3]);

// On the same rational basis, an affine difference at *every* control
// point gives the same affine difference everywhere after projection.
// The shared graph itself need not be planar, polynomial or single-span.
fn affine_offsets(p: &Pair) -> Option<Vec<P>> {
    let base = &p.faces[0];
    let origin = mix(p.lo, p.hi, 0.5);
    let g = base.height(origin).ok()?;
    p.faces
        .iter()
        .map(|f| {
            if f.u.degree != base.u.degree
                || f.v.degree != base.v.degree
                || f.u.knots != base.u.knots
                || f.v.knots != base.v.knots
            {
                return None;
            }
            let mut d = sub(f.height(origin).ok()?, g);
            d[2] -= dot(d, origin);
            for (a, b) in base.net.iter().flatten().zip(f.net.iter().flatten()) {
                if a[0] != b[0]
                    || a[1] != b[1]
                    || a[3] != b[3]
                    || (b[2] - a[2] - dot(d, [a[0], a[1], 1.])).abs() > 1e-8
                {
                    return None;
                }
            }
            Some(mul(d, p.sign))
        })
        .collect()
}

fn xy([x, y, _]: P) -> P {
    [x, y, 0.]
}

// Walk each stock side counterclockwise. Only equality points on the
// exposed envelope split the perimeter, not crossings below a third face.
fn boundary(
    p: &Pair,
    planes: &[P],
    nodes: &[Site],
    cells: &mut [Vec<P>],
) -> Option<Vec<Option<P>>> {
    let corners = [p.lo, [p.hi[0], p.lo[1], 0.], p.hi, [p.lo[0], p.hi[1], 0.]];
    let at = |t: f64| {
        let i = t.floor() as usize % 4;
        mix(corners[i], corners[(i + 1) % 4], t.fract())
    };
    let height = |i: usize, q: P| dot(planes[i], [q[0], q[1], 1.]);
    // A trim through a stock corner has no unique termination wall.
    for q in corners {
        let top = (0..planes.len())
            .map(|i| height(i, q))
            .fold(f64::NEG_INFINITY, f64::max);
        if (0..planes.len())
            .filter(|&i| height(i, q) + EPS >= top)
            .count()
            != 1
        {
            return None;
        }
    }
    let mut exits = vec![];
    for side in 0..4 {
        let t = side as f64;
        for i in 1..planes.len() {
            for j in 0..i {
                let diff = |q| height(i, q) - height(j, q);
                let (a, b) = (diff(at(t)), diff(at(t + 1.)));
                if a * b >= 0. {
                    continue;
                }
                let u = t + a / (a - b);
                let q = at(u);
                if (0..planes.len()).any(|k| k != i && k != j && height(k, q) > height(i, q) + EPS)
                {
                    continue;
                }
                let mut incident = nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, ids))| ids.contains(&i) && ids.contains(&j));
                let cell = incident.next()?.0;
                if incident.next().is_some() {
                    return None;
                }
                exits.push((u, cell, if a > b { j } else { i }));
            }
        }
    }
    if exits.len() < 3 {
        return None;
    }
    exits.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut anchors = vec![None; planes.len()];
    for (i, &(t, left, owner)) in exits.iter().enumerate() {
        let (mut next, right, _) = exits[(i + 1) % exits.len()];
        if i + 1 == exits.len() {
            next += 4.;
        }
        if next - t < EPS || anchors[owner].is_some() || !nodes[right].1.contains(&owner) {
            return None;
        }
        // Split a boundary roof between its two incident junctions.
        // Prefer an existing stock corner over adding a collinear vertex.
        let mid = 0.5 * (t + next);
        let cut = if mid.round() > t && mid.round() < next {
            mid.round()
        } else {
            mid
        };
        anchors[owner] = Some(at(cut));
        for corner in (t.floor() as usize + 1)..next.ceil() as usize {
            let u = corner as f64;
            if u != cut {
                cells[if u < cut { left } else { right }].push(at(u));
            }
        }
    }
    Some(anchors)
}

pub(super) fn polygons(p: &Pair, nodes: &[Site]) -> Option<Vec<Vec<P>>> {
    let planes = affine_offsets(p)?;
    let mut cells = vec![vec![]; nodes.len()];
    let mut anchors = boundary(p, &planes, nodes, &mut cells)?;
    // A bounded roof contains the mean of its incident junctions.
    for (owner, anchor) in anchors.iter_mut().enumerate() {
        let incident: Vec<_> = nodes
            .iter()
            .enumerate()
            .filter_map(|(i, (_, ids))| ids.contains(&owner).then_some(i))
            .collect();
        if incident.is_empty() {
            continue;
        }
        if anchor.is_none() {
            if incident.len() < 3 {
                return None;
            }
            let sum = incident
                .iter()
                .fold([0.; 3], |q, &i| add(q, xy(nodes[i].0)));
            *anchor = Some(mul(sum, 1. / incident.len() as f64));
        }
        let q = (*anchor)?;
        let h = |k: usize| dot(planes[k], [q[0], q[1], 1.]);
        if (0..planes.len()).any(|k| k != owner && h(k) + EPS >= h(owner)) {
            return None;
        }
        for i in incident {
            cells[i].push(q);
        }
    }

    // Across each shared trim JK, insert a perpendicular section at M.
    // For either owner A, keep its endpoint strictly inside triangle JKA.
    // The two connectors to the anchors then stay visible from J and K,
    // even when a third junction is closer to M than either endpoint.
    for (i, &(a, ids)) in nodes.iter().enumerate() {
        for (j, &(b, other)) in nodes[..i].iter().enumerate() {
            let common: Vec<_> = ids.iter().filter(|k| other.contains(k)).collect();
            if common.len() != 2 {
                continue;
            }
            let bridge = xy(sub(a, b));
            let mid = xy(mix(a, b, 0.5));
            if norm(bridge) < EPS {
                return None;
            }
            for &k in common {
                let d = sub(anchors[k]?, mid);
                let t = dot(d, bridge) / dot(bridge, bridge);
                let normal = sub(d, mul(bridge, t));
                // At fraction f of the altitude, the triangle extends
                // (1-f)/2 bridge lengths on either side of f*t.
                // Stop at 3/4 of the first intersection with its sides.
                let end = add(mid, mul(normal, 0.75 / (1. + 2. * t.abs())));
                cells[i].push(end);
                cells[j].push(end);
            }
        }
    }

    for (cell, &(site, ids)) in cells.iter_mut().zip(nodes) {
        // Start at a particular owner's anchor so crossing the -X axis
        // cannot renumber the arms after an upstream edit.
        let start = anchors[ids[0]]?;
        let first = sub(start, site);
        let angle = |q| {
            let v = xy(sub(q, site));
            cross(first, v)[2]
                .atan2(dot(first, v))
                .rem_euclid(std::f64::consts::TAU)
        };
        cell.sort_by(|&a, &b| angle(a).total_cmp(&angle(b)));
        for (&a, &b) in cell.iter().zip(cell.iter().cycle().skip(1)) {
            if cross(sub(a, site), sub(b, site))[2] <= EPS {
                return None;
            }
        }
    }
    Some(cells)
}
