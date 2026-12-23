//! Planar-sided lofts. At a reflex upright the two cap edges are convex,
//! so a single vertex ball cannot mate all three cylinders.
use super::*;

pub(super) struct Loft {
    pub inside: Vec<[usize; 2]>,
    pub masks: Vec<u32>,
    pub reflex: Vec<usize>,
    pub clearance: f64,
}

impl Loft {
    pub fn read([lo, hi]: &[Face; 2]) -> Option<network::Network> {
        let n = lo.len();
        if !(4..=30).contains(&n) || hi.len() != n {
            return None;
        }
        let mut planes = vec![(mul(BASIS[2], -1.), -lo[0][2]), (BASIS[2], hi[0][2])];
        let mut reflex = vec![];
        let mut clearance = hi[0][2] - lo[0][2];
        let mut masks = vec![];
        for i in 0..n {
            let prev = (i + n - 1) % n;
            let j = (i + 1) % n;
            let along = unit(sub(lo[j], lo[i]));
            let up = unit(sub(hi[i], lo[i]));
            if norm(sub(along, unit(sub(hi[j], hi[i])))) > 1e-10 || up[2] < 0.5 {
                return None;
            }
            let a = unit(cross(along, up));
            planes.push((a, dot(a, lo[i])));
            let turn = cross(unit(sub(lo[i], lo[prev])), along)[2];
            if turn.abs() < EPS {
                return None;
            }
            if turn < 0. {
                reflex.push(i);
            }
            masks.push((1u32 << (i + 2)) | (1u32 << (prev + 2)));
            // Bound non-local contacts by the minimum distance between
            // a moving vertex and a nonincident moving segment.
            for k in 0..n {
                if k == i || k == j {
                    continue;
                }
                let x0 = sub(lo[k], lo[i]);
                let x1 = sub(hi[k], hi[i]);
                let len0 = norm(sub(lo[j], lo[i]));
                let len1 = norm(sub(hi[j], hi[i]));
                let d0 = dot(x0, along);
                let d1 = dot(x1, along);
                let mut times = vec![0., 1.];
                for (p, q) in [(d0, d1), (d0 - len0, d1 - len1)] {
                    if p * q < 0. {
                        times.push(p / (p - q))
                    }
                }
                for (p, q) in [
                    (x0, x1),
                    (sub(lo[k], lo[j]), sub(hi[k], hi[j])),
                    (sub(x0, mul(along, d0)), sub(x1, mul(along, d1))),
                ] {
                    let diff = sub(q, p);
                    if dot(diff, diff) > 1e-20 {
                        times.push((-dot(p, diff) / dot(diff, diff)).clamp(0., 1.))
                    }
                }
                for t in times {
                    let delta = add(mul(x0, 1. - t), mul(x1, t));
                    let u = dot(delta, along).clamp(0., len0 * (1. - t) + len1 * t);
                    clearance = clearance.min(norm(sub(delta, mul(along, u))) * up[2]);
                }
            }
        }
        if reflex.is_empty() || clearance < EPS {
            return None;
        }
        let vertices: Vec<_> = lo.iter().chain(hi).copied().collect();
        let masks: Vec<_> = [1, 2]
            .into_iter()
            .flat_map(|bit| masks.iter().map(move |m| m | bit))
            .collect();
        let mut edges = vec![];
        for i in 0..planes.len() {
            for j in 0..i {
                let pair = 1 << i | 1 << j;
                let on: Vec<_> = vertices
                    .iter()
                    .zip(&masks)
                    .filter(|(_, m)| **m & pair == pair)
                    .map(|(&p, _)| p)
                    .collect();
                if let [p, q] = on[..] {
                    edges.push((p, q))
                }
            }
        }
        Some(network::Network {
            planes,
            edges,
            vertices,
            loft: Some(Self {
                masks,
                inside: reflex.iter().map(|&i| [i, i + n]).collect(),
                reflex,
                clearance,
            }),
        })
    }
}

// Intersect the radius-offset end plane and the offset concave cylinder.
// At every normal n the rolling center lies on this ellipse. A rational
// arc from n to cap sweeps an exact canal surface. Multiplying through by
// the circle denominator squared and a linear parameter scale squared
// gives degree <=6 in homogeneous coordinates. The two sides then have
// the same normalized weights as the ordinary circular edge strips.
fn saddle(p: P, axis: P, [a, b, c]: [P; 3], big: f64, r: f64) -> R<([Rail; 3], [P; 2])> {
    let base = add(p, mul(add(a, b), big / (1. + dot(a, b))));
    let normals = corner::circle([0.; 3], 1., a, b);
    let scale = |x| 1. / (1. + dot(x, c)).sqrt();
    let center = |n| {
        let q = sub(base, mul(n, big + r));
        add(q, mul(axis, (dot(sub(p, q), c) - r) / dot(axis, c)))
    };
    let mut data = [[[0.; 4]; 7]; 3];
    for i in 0..7 {
        let t = i as f64 / 6.;
        let normal = fit::eval(&normals, t);
        let n = xyz(normal);
        let q = center(n);
        let m = scale(a) * (1. - t) + scale(b) * t;
        let d = 1. + dot(n, c);
        let w = normal[3] * normal[3];
        data[0][i] = pole(add(q, mul(n, r)), w * d * m * m);
        data[1][i] = pole(add(q, mul(add(n, c), r / d)), w * d * m * W);
        data[2][i] = pole(add(q, mul(c, r)), w);
    }
    let [x, y, z] = data;
    Ok((
        [
            fit::interpolate(x)?,
            fit::interpolate(y)?,
            fit::interpolate(z)?,
        ],
        [center(a), center(b)],
    ))
}

impl network::Network {
    pub(super) fn inside_edges(
        &self,
        law: &NetworkRadii,
        shell: &mut Shell,
        faces: &mut [Vec<Rail>],
        centers: &mut [BTreeMap<u32, P>],
    ) -> R<()> {
        let Some(loft) = &self.loft else {
            return Ok(());
        };
        for &[i, j] in &loft.inside {
            let pair = loft.masks[i] & loft.masks[j];
            let mut a = pair.trailing_zeros() as usize;
            let mut b = 31 - pair.leading_zeros() as usize;
            // Preserve the original rim parameterization for the closing wall.
            if i == 0 && !loft.reflex.is_empty() {
                std::mem::swap(&mut a, &mut b)
            }
            let k = self
                .edges
                .iter()
                .position(|&(u, v)| self.mask(u) & self.mask(v) == pair)
                .ok_or("Missing reflex edge")?;
            let radius = law.edges[k];
            let axis = unit(sub(self.vertices[j], self.vertices[i]));
            let (x, y) = (self.planes[a].0, self.planes[b].0);
            let mut wall = vec![];
            for id in [i, j] {
                let end = (loft.masks[id] & !pair).trailing_zeros() as usize;
                let p = self.vertices[id];
                let c = self.planes[end].0;
                let (rows, [left, right]) = saddle(p, axis, [x, y, c], radius, law.vertices[id])?;
                for q in rows.iter().flatten() {
                    if norm(sub(xyz(*q), p)) >= loft.clearance * 0.5 {
                        return Err(format!(
                            "Network edge {}: Reflex blend exceeds local clearance",
                            k + 1
                        ));
                    }
                }
                centers[id].insert(1 << a | 1 << end, left);
                centers[id].insert(1 << b | 1 << end, right);
                wall.push(rows[0].clone());
                faces[end].push(rows[2].clone());
                shell.patch(rows.into(), add(unit(add(x, y)), c));
            }
            for (u, v) in wall[0].iter().zip(&wall[1]) {
                if dot(sub(xyz(*v), xyz(*u)), axis) <= EPS {
                    return Err("Reflex trims overlap".into());
                }
            }
            for (side, j) in [(a, 0), (b, 6)] {
                faces[side].push(line(xyz(wall[0][j]), xyz(wall[1][j])));
            }
            shell.patch(wall, add(x, y));
        }
        Ok(())
    }
}
// Recover a closed planar network from outward-wound panels. Track actual
// incidence rather than extending the planes through unrelated corners.
impl Loft {
    pub(super) fn panels(mesh: &Mesh) -> Option<network::Network> {
        if mesh.len() > 256 {
            return None;
        }
        let mut planes: Vec<(P, f64)> = vec![];
        let mut points: Vec<(P, u32)> = vec![];
        for face in mesh {
            let n = normal(face);
            if !norm(n).is_finite() {
                return None;
            }
            let h = dot(face[0], n);
            let i = planes
                .iter()
                .position(|&(a, b)| norm(sub(a, n)) < 1e-9 && (h - b).abs() < EPS)
                .unwrap_or_else(|| {
                    planes.push((n, h));
                    planes.len() - 1
                });
            if i >= 32 {
                return None;
            }
            for &p in face {
                if (dot(p, n) - h).abs() > EPS {
                    return None;
                }
                if let Some((_, mask)) = points.iter_mut().find(|(q, _)| norm(sub(p, *q)) < EPS) {
                    *mask |= 1 << i
                } else {
                    points.push((p, 1 << i))
                }
            }
        }
        points.retain(|(_, m)| m.count_ones() >= 3);
        if points.len() < 4 || points.len() > 128 {
            return None;
        }
        let mut clearance = f64::INFINITY;
        for &(p, m) in &points {
            for (i, &(n, h)) in planes.iter().enumerate() {
                if m & (1 << i) == 0 {
                    clearance = clearance.min((dot(n, p) - h).abs())
                }
            }
        }
        if clearance < EPS {
            return None;
        }
        let mut links = vec![];
        for i in 0..planes.len() {
            for j in 0..i {
                let pair = 1 << i | 1 << j;
                let ends: Vec<_> = points
                    .iter()
                    .enumerate()
                    .filter_map(|(k, (_, mask))| (*mask & pair == pair).then_some(k))
                    .collect();
                match ends.as_slice() {
                    [] | [_] => continue,
                    &[u, v] => links.push([u, v]),
                    _ => return None,
                }
            }
        }
        if points.len() + planes.len() != links.len() + 2 {
            return None;
        }
        let mut inside = vec![];
        let mut occupied = BTreeSet::new();
        for (u, &(p, mask)) in points.iter().enumerate() {
            let neighbors: Vec<_> = links
                .iter()
                .filter(|e| e.contains(&u))
                .map(|&[a, b]| if u == a { b } else { a })
                .collect();
            if neighbors.len() != mask.count_ones() as usize {
                return None;
            }
            for &v in &neighbors {
                if v < u {
                    continue;
                }
                let pair = mask & points[v].1;
                if pair.count_ones() != 2 {
                    return None;
                }
                // On a concave cap a neighbor may lie beyond the opposite
                // plane even for a convex edge. Classify by the directed
                // half-edge winding of the incident faces instead.
                let a = pair.trailing_zeros() as usize;
                let b = 31 - pair.leading_zeros() as usize;
                let axis = unit(sub(points[v].0, p));
                let mut turns = vec![];
                for (i, j) in [(a, b), (b, a)] {
                    let (n, h) = planes[i];
                    let tangent = cross(n, planes[j].0);
                    let mut covered = 0.;
                    for face in mesh {
                        if norm(sub(normal(face), n)) > 1e-9 || (dot(face[0], n) - h).abs() > EPS {
                            continue;
                        }
                        for (&r, &s) in face.iter().zip(face.iter().cycle().skip(1)) {
                            if norm(cross(axis, sub(r, p))) > EPS
                                || norm(cross(axis, sub(s, p))) > EPS
                            {
                                continue;
                            }
                            let (lo, hi) = (dot(sub(r, p), axis), dot(sub(s, p), axis));
                            let length =
                                lo.max(hi).min(norm(sub(points[v].0, p))) - lo.min(hi).max(0.);
                            if length > EPS {
                                turns.push(dot(sub(s, r), tangent) < 0.);
                                covered += length;
                            }
                        }
                    }
                    if (covered - norm(sub(points[v].0, p))).abs() > EPS {
                        return None;
                    }
                }
                if turns.is_empty() || turns.iter().any(|&s| s != turns[0]) {
                    return None;
                }
                if turns[0] {
                    let dir = unit(sub(points[v].0, p));
                    for at in [u, v] {
                        let cap = points[at].1 & !pair;
                        if cap.count_ones() != 1
                            || !occupied.insert(at)
                            || dot(dir, planes[cap.trailing_zeros() as usize].0).abs() < 0.5
                        {
                            return None;
                        }
                    }
                    inside.push([u, v]);
                }
            }
        }
        if inside.is_empty() {
            return None;
        }
        let edges = links
            .into_iter()
            .map(|[a, b]| (points[a].0, points[b].0))
            .collect();
        let (vertices, masks) = points.into_iter().unzip();
        Some(network::Network {
            planes,
            vertices,
            edges,
            loft: Some(Self {
                masks,
                clearance,
                reflex: vec![],
                inside,
            }),
        })
    }
}
