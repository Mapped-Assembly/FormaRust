//! Dual cells for an exposed roof envelope.
//! Use exact projected lines for affine offsets. Otherwise follow the
//! physical intersection in planes transverse to the junction chord.
use super::*;
mod repeated;
pub(super) use repeated::repeated;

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

type Exit = (f64, usize, usize); // perimeter coordinate, cell, next owner

fn incident(nodes: &[Site], i: usize, j: usize) -> Option<usize> {
    let mut cells = nodes
        .iter()
        .enumerate()
        .filter(|(_, (_, ids))| ids.contains(&i) && ids.contains(&j));
    let cell = cells.next()?.0;
    cells.next().is_none().then_some(cell)
}

fn affine_exits(planes: &[P], nodes: &[Site], at: impl Fn(f64) -> P) -> Option<Vec<Exit>> {
    let height = |i: usize, q: P| dot(planes[i], [q[0], q[1], 1.]);
    // A trim through a stock corner has no unique termination wall.
    for q in (0..4).map(|i| at(i as f64)) {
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
                exits.push((u, incident(nodes, i, j)?, if a > b { j } else { i }));
            }
        }
    }
    Some(exits)
}

fn exposed(p: &Pair, owner: usize, q: P) -> Option<()> {
    let z = p.faces[owner].height(q).ok()?[2];
    for (i, f) in p.faces.iter().enumerate() {
        if i != owner && p.sign * (z - f.height(q).ok()?[2]) <= EPS {
            return None;
        }
    }
    Some(())
}

fn curved_exits(
    p: &Pair,
    mut choose: impl FnMut(usize, usize, P) -> Option<usize>,
) -> Option<Vec<Exit>> {
    let at = |t| perimeter(p, t);
    let mut exits = vec![];
    for side in 0..4 {
        let t = side as f64;
        let start = at(t);
        let d = sub(at(t + 1.), start);
        let ray = Ray {
            pair: p,
            first_pick: FREE,
            start,
            dir: unit(d),
            len: norm(d),
        };
        let (owners, cuts) = ray.envelope(128, 2 * p.faces.len()).ok()?;
        exposed(p, owners[0], start)?;
        for (k, cut) in cuts.into_iter().enumerate() {
            let next = owners[k + 1];
            let u = t + cut / ray.len;
            exits.push((u, choose(owners[k], next, at(u))?, next));
        }
    }
    Some(exits)
}

fn perimeter(p: &Pair, t: f64) -> P {
    let corners = [p.lo, [p.hi[0], p.lo[1], 0.], p.hi, [p.lo[0], p.hi[1], 0.]];
    let i = t.floor() as usize % 4;
    mix(corners[i], corners[(i + 1) % 4], t.fract())
}

// Walk each stock side counterclockwise. Associate the anchor with
// both incident cells so a roof can have several disjoint intervals.
fn boundary(
    p: &Pair,
    nodes: &[Site],
    mut exits: Vec<Exit>,
    cells: &mut [Vec<P>],
    mut assign: impl FnMut(usize, usize, usize, P) -> Option<()>,
) -> Option<()> {
    let at = |t| perimeter(p, t);
    if exits.len() < 3 {
        return None;
    }
    exits.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (i, &(t, left, owner)) in exits.iter().enumerate() {
        let (mut next, right, _) = exits[(i + 1) % exits.len()];
        if i + 1 == exits.len() {
            next += 4.;
        }
        if next - t < EPS || !nodes[right].1.contains(&owner) {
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
        assign(left, right, owner, at(cut))?;
        for corner in (t.floor() as usize + 1)..next.ceil() as usize {
            let u = corner as f64;
            if u != cut {
                cells[if u < cut { left } else { right }].push(at(u));
            }
        }
    }
    Some(())
}

// Continue h_i - h_j = 0 from one junction to the other. The height
// queries invert each roof's own chart at the same physical XY point.
// Require a transverse, exposed branch that reaches the intended site.
fn section(p: &Pair, i: usize, j: usize, a: P, b: P) -> Option<(P, P)> {
    let across = unit(cross(BASIS[2], sub(b, a)));
    let mut offset = 0.;
    let mut orientation = 0.;
    let mut frame = None;
    for step in 0..=32 {
        let base = xy(mix(a, b, step as f64 / 32.));
        let mut root = None;
        for _ in 0..16 {
            let q = add(base, mul(across, offset));
            if step != 0 && (0..2).any(|k| q[k] <= p.lo[k] || q[k] >= p.hi[k]) {
                return None;
            }
            let h = p.faces[i].height(q).ok()?;
            let d = sub(h, p.faces[j].height(q).ok()?);
            let slope = dot(across, d);
            if slope.abs() < 1e-5 || orientation * slope < 0. {
                return None;
            }
            orientation = slope.signum();
            if d[2].abs() < 1e-10 {
                root = Some((q, h[2], d));
                break;
            }
            offset -= d[2] / slope;
        }
        let (q, z, d) = root?;
        if step == 0 || step == 32 {
            if offset.abs() > EPS {
                return None;
            }
            continue;
        }
        for (k, face) in p.faces.iter().enumerate() {
            if k != i && k != j && (z - face.height(q).ok()?[2]) * p.sign <= EPS {
                return None;
            }
        }
        if step == 16 {
            frame = Some((q, mul(unit(xy(d)), p.sign)));
        }
    }
    frame
}

// Stop inside both side lines of the junction-anchor triangle. The
// section origin can lie off the chord, and its direction follows the
// gradient difference at the actual trim, not the chord normal.
fn endpoint(a: P, b: P, anchor: P, mid: P, dir: P) -> Option<P> {
    let mut length = dot(sub(anchor, mid), dir);
    for (site, other) in [(a, b), (b, a)] {
        let side = sub(anchor, site);
        let margin = cross(side, sub(mid, site))[2];
        if margin * cross(side, sub(other, site))[2] <= 0. {
            return None;
        }
        let rate = cross(side, dir)[2];
        if rate * margin < 0. {
            length = length.min(-margin / rate);
        }
    }
    (length > EPS).then(|| add(mid, mul(dir, 0.75 * length)))
}

pub(super) fn polygons(p: &Pair, nodes: &[Site]) -> Option<(Vec<Vec<P>>, bool)> {
    let planes = affine_offsets(p);
    let mut cells = vec![vec![]; nodes.len()];
    let exits = match &planes {
        Some(planes) => affine_exits(planes, nodes, |t| perimeter(p, t))?,
        None => curved_exits(p, |i, j, _| incident(nodes, i, j))?,
    };
    let mut anchors = vec![None; p.faces.len()];
    boundary(p, nodes, exits, &mut cells, |_, _, owner, q| {
        anchors[owner].replace(q).is_none().then_some(())
    })?;
    // Try the mean of the incident junctions for an interior roof.
    // Check its exposure explicitly since a curved region may be concave.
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
        if let Some(planes) = &planes {
            let h = |k: usize| dot(planes[k], [q[0], q[1], 1.]);
            if (0..planes.len()).any(|k| k != owner && h(k) + EPS >= h(owner)) {
                return None;
            }
        } else {
            exposed(p, owner, q)?;
        }
        for i in incident {
            cells[i].push(q);
        }
    }

    // Construct each section once and reuse its endpoints on both sides.
    // Straight trims admit a direct construction inside the triangles
    // between the junctions and each anchor.
    for (i, &(a, ref ids)) in nodes.iter().enumerate() {
        for (j, &(b, ref other)) in nodes[..i].iter().enumerate() {
            let common: Vec<_> = ids.iter().filter(|k| other.contains(k)).collect();
            if common.len() != 2 {
                continue;
            }
            let bridge = xy(sub(a, b));
            let mid = xy(mix(a, b, 0.5));
            if norm(bridge) < EPS {
                return None;
            }
            if planes.is_none() {
                let (left, right) = (*common[0], *common[1]);
                let (q, normal) = section(p, left, right, a, b)?;
                for (k, dir) in [(left, normal), (right, mul(normal, -1.))] {
                    let end = endpoint(a, b, anchors[k]?, q, dir)?;
                    exposed(p, k, end)?;
                    cells[i].push(end);
                    cells[j].push(end);
                }
                continue;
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

    for (cell, &(site, ref ids)) in cells.iter_mut().zip(nodes) {
        order(cell, site, anchors[ids[0]]?)?;
    }
    Some((cells, planes.is_none()))
}

// Start at a particular owner's anchor so crossing the -X axis
// cannot renumber the arms after an upstream edit.
fn order(cell: &mut [P], site: P, start: P) -> Option<()> {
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
    Some(())
}
