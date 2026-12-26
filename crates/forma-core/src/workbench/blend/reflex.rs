//! Planar-sided lofts. At a reflex upright the two cap edges are convex,
//! so a single vertex ball cannot mate all three cylinders.
use super::*;

#[derive(Clone)]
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
        let mut bounds = Vec::new();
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
            // A support plane extends beyond its panel. Bound distance to
            // each finite panel by both its plane and its enclosing box.
            let mut lo = face[0];
            let mut hi = face[0];
            for q in face {
                for k in 0..3 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
            bounds.push((i, lo, hi));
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
            for &(i, lo, hi) in &bounds {
                if m & (1 << i) == 0 {
                    let (n, h) = planes[i];
                    let closest = std::array::from_fn(|k| p[k].clamp(lo[k], hi[k]));
                    let distance = (dot(n, p) - h).abs().max(norm(sub(p, closest)));
                    clearance = clearance.min(distance)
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
                        if cap.count_ones() == 1
                            && dot(dir, planes[cap.trailing_zeros() as usize].0).abs() < 0.5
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

// Treat the two majority-sign edges as rims and the remaining edge as
// their carrier. Reversing all three signs gives the complementary saddle.
// In a normal end plane both seams are circular, so a shoulder can meet
// another saddle or an inward ball at the far end without a degree change.
impl Loft {
    pub(super) fn shared(&self) -> bool {
        self.inside.iter().enumerate().any(|(i, e)| {
            e.iter().any(|&v| self.masks[v].count_ones() > 3)
                || self.inside[..i]
                    .iter()
                    .any(|f| e.iter().any(|v| f.contains(v)))
        })
    }
}
impl network::Network {
    pub(super) fn joined_corners(
        &self,
        law: &NetworkRadii,
        shell: &mut Shell,
        faces: &mut [Vec<Rail>],
        centers: &mut [BTreeMap<u32, P>],
    ) -> R<BTreeSet<(usize, u32)>> {
        let Some(graph) = self.loft.as_ref() else {
            return Ok(BTreeSet::new());
        };
        let mut carriers = BTreeSet::new();
        for (id, &mask) in graph.masks.iter().enumerate() {
            let inner: Vec<_> = graph
                .inside
                .iter()
                .filter(|e| e.contains(&id))
                .map(|&[a, b]| graph.masks[a] & graph.masks[b])
                .collect();
            if inner.is_empty() || (inner.len() > 3 && inner.len() == mask.count_ones() as usize) {
                continue;
            }
            let error = |why: &str| format!("Junction {}: {why}", id + 1);
            let p = self.vertices[id];
            let r = law.vertices[id];
            let ids: Vec<_> = (0..self.planes.len())
                .filter(|i| mask & (1 << i) != 0)
                .collect();
            // A minority ridge between inward caps is the material
            // complement of a valley between outward caps. The two
            // circular seams must also continue to a trivalent far end.
            let carrier = match (ids.len(), inner.len()) {
                (3 | 4, 1) => Some(inner[0]),
                (3, 2) | (4, 3) => Some(inner.iter().fold(0, |bits, pair| bits ^ pair)),
                _ => None,
            };
            if let Some(pair) = carrier {
                // Panel recovery checks that each pair of planes has
                // exactly two endpoints whenever it defines an edge.
                let split = ids.len() == 4
                    || graph.masks.iter().enumerate().any(|(v, &far)| {
                        v != id
                            && far & mask == pair
                            && far.count_ones() == 4
                            && graph.inside.iter().filter(|e| e.contains(&v)).count()
                                == if inner.len() == 1 { 1 } else { 3 }
                    });
                if split {
                    self.split_cap(id, pair, law, shell, faces, &mut centers[id])
                        .map_err(|e| error(&e))?;
                    carriers.insert((id, pair));
                    continue;
                }
            }
            if ids.len() == 4 && inner.len() == 2 && inner[0] & inner[1] == 0 {
                self.cross_saddle(id, r, [inner[0], inner[1]], shell, faces, &mut centers[id])
                    .map_err(|e| error(&e))?;
                continue;
            }
            let &[a, b, c] = ids.as_slice() else {
                return Err(error("Expected three supports"));
            };
            if inner.len() == 3 {
                let normals = [a, b, c].map(|i| self.planes[i].0);
                let [x, y, z] = normals;
                let det = dot(x, cross(y, z));
                if det.abs() < EPS {
                    return Err(error("Singular inward corner"));
                }
                let shift = mul(add(add(cross(x, y), cross(y, z)), cross(z, x)), r / det);
                if norm(shift) >= graph.clearance * 0.5 {
                    return Err(error("Inward ball exceeds clearance"));
                }
                let center = add(p, shift);
                for edge in inner {
                    centers[id].insert(edge, center);
                }
                shell.inward_corner(center, r, normals);
                continue;
            }
            let sign = if inner.len() == 1 { 1. } else { -1. };
            let pair = if inner.len() == 1 {
                inner[0]
            } else {
                inner[0] ^ inner[1]
            };
            let (a, b, c) = (
                pair.trailing_zeros() as usize,
                31 - pair.leading_zeros() as usize,
                (mask & !pair).trailing_zeros() as usize,
            );
            let [x, y, z] = [a, b, c].map(|i| self.planes[i].0);
            let k = self
                .edges
                .iter()
                .position(|&(u, v)| self.mask(u) & self.mask(v) == pair)
                .ok_or_else(|| error("Missing carrier"))?;
            let big = law.edges[k];
            let origin = add(p, mul(add(x, y), sign * big / (1. + dot(x, y))));
            if dot(x, z).abs() > 1e-10 || dot(y, z).abs() > 1e-10 {
                // Solve a rolling rim on the material or its complement.
                // Join its oblique trim to a normal station on the carrier
                // before beginning either variable-radius shoulder.
                let ns = [x, y, z].map(|n| mul(n, sign));
                let mut axis = unit(cross(x, y));
                if dot(axis, ns[2]) > 0. {
                    axis = mul(axis, -1.);
                }
                if dot(axis, ns[2]) > -0.5 {
                    return Err(error("Carrier grazes its end plane"));
                }
                let (rim, [left, right]) = saddle(p, axis, ns, big, r)?;
                let depth = rim[0]
                    .iter()
                    .map(|&q| dot(sub(xyz(q), origin), axis))
                    .fold(0_f64, f64::max)
                    + 0.25 * r;
                let center = add(origin, mul(axis, depth));
                let arc = corner::circle(center, -big, ns[0], ns[1]);
                let bound = graph.clearance * 0.5;
                let outside = |&q: &Pole| norm(sub(xyz(q), p)) >= bound;
                if rim.iter().flatten().chain(&arc).any(outside) {
                    return Err(error("Oblique saddle exceeds local clearance"));
                }
                faces[a].push(line(xyz(rim[0][0]), xyz(arc[0])));
                faces[b].push(line(xyz(rim[0][6]), xyz(arc[2])));
                faces[c].push(rim[2].clone());
                shell.collar(rim[0].clone(), arc, add(x, y))?;
                shell.patch(rim.into(), add(unit(add(x, y)), z));
                centers[id].insert(pair, center);
                centers[id].insert(1 << a | 1 << c, left);
                centers[id].insert(1 << b | 1 << c, right);
                carriers.insert((id, pair));
                continue;
            }
            let center = sub(origin, mul(z, sign * r));
            let ring = |q, r| corner::circle(q, r, mul(x, -sign), mul(y, -sign));
            let mut middle = ring(origin, big);
            for q in &mut middle {
                q[3] *= W
            }
            let cap = ring(origin, big + r);
            let net = vec![ring(center, big), middle, cap.clone()];
            if net
                .iter()
                .flatten()
                .any(|&q| norm(sub(xyz(q), p)) >= graph.clearance * 0.5)
            {
                return Err(error("Saddle exceeds local clearance"));
            }
            shell.patch(net, add(unit(add(x, y)), z));
            faces[c].push(cap);
            centers[id].insert(pair, center);
            carriers.insert((id, pair));
            for j in [a, b] {
                centers[id].insert(
                    1 << j | 1 << c,
                    sub(center, mul(self.planes[j].0, sign * (big + r))),
                );
            }
        }
        Ok(carriers)
    }
}

// Two opposing valleys and two ridges. Project one section of each
// cylinder along its generator. Their tensor sum gives the central
// saddle. Accept it only when all four boundaries lie on their actual
// cylinders and the transverse tangents follow the generators.
impl network::Network {
    fn cross_saddle(
        &self,
        id: usize,
        r: f64,
        valleys: [u32; 2],
        shell: &mut Shell,
        faces: &mut [Vec<Rail>],
        centers: &mut BTreeMap<u32, P>,
    ) -> R<()> {
        let p = self.vertices[id];
        let bound = self.loft.as_ref().unwrap().clearance * 0.5;
        let bad = "Incompatible crossing cylinders";
        let mut arms = vec![];
        for &(a, b) in &self.edges {
            let q = if a == p {
                b
            } else if b == p {
                a
            } else {
                continue;
            };
            let pair = self.mask(p) & self.mask(q);
            arms.push((pair, unit(sub(q, p))));
        }
        arms.sort_by_key(|&(pair, _)| (!valleys.contains(&pair), pair));
        if arms.len() != 4 || arms[2].0 & arms[3].0 != 0 {
            return Err(bad.into());
        }
        let mut sections = vec![];
        for (k, &(pair, axis)) in arms.iter().enumerate() {
            let other = if k < 2 { 2 } else { 0 };
            let ids = [other, other + 1].map(|j| (pair & arms[j].0).trailing_zeros() as usize);
            if ids.iter().any(|&i| i >= self.planes.len()) {
                return Err(bad.into());
            }
            let [a, b] = ids.map(|i| self.planes[i].0);
            let sign = if k < 2 { -1. } else { 1. };
            let offset = mul(add(a, b), -sign * r / (1. + dot(a, b)));
            let arc = corner::circle(offset, sign * r, a, b);
            let transverse = sub(arms[k & !1].1, arms[k | 1].1);
            let d = dot(axis, transverse);
            if d.abs() < EPS {
                return Err(bad.into());
            }
            let projected: Rail = arc
                .iter()
                .map(|&q| {
                    let v = xyz(q);
                    pole(sub(v, mul(axis, dot(v, transverse) / d)), q[3])
                })
                .collect();
            sections.push((ids, offset, arc, projected));
        }
        let mut net = vec![];
        for &u in &sections[2].3 {
            let mut row = vec![];
            for &v in &sections[0].3 {
                row.push(pole(add(p, add(xyz(u), xyz(v))), u[3] * v[3]));
            }
            net.push(row);
        }
        for (k, &(pair, axis)) in arms.iter().enumerate() {
            let (ids, offset, arc, _) = &sections[k];
            let at = |i: usize, j: usize| if k < 2 { net[i][j] } else { net[j][i] };
            let mut trim = vec![];
            let mut depth = 0_f64;
            for (j, &control) in arc.iter().enumerate() {
                let q = at(2 * (k % 2), j);
                let v = sub(sub(xyz(q), p), xyz(control));
                let tangent = sub(xyz(q), xyz(at(1, j)));
                if norm(cross(axis, v)) > 1e-10
                    || (q[3] - control[3]).abs() > 1e-10
                    || norm(cross(axis, tangent)) > 1e-10
                    || dot(axis, tangent) <= EPS
                {
                    return Err(bad.into());
                }
                depth = depth.max(dot(v, axis));
                trim.push(q);
            }
            let shift = mul(axis, depth + 0.25 * r);
            let end: Rail = arc
                .iter()
                .map(|&q| pole(add(p, add(xyz(q), shift)), q[3]))
                .collect();
            if trim
                .iter()
                .chain(&end)
                .any(|&q| norm(sub(xyz(q), p)) >= bound)
            {
                return Err("Cross saddle exceeds local clearance".into());
            }
            for (i, &face) in ids.iter().enumerate() {
                faces[face].push(line(xyz(trim[2 * i]), xyz(end[2 * i])));
            }
            let [a, b] = ids.map(|i| self.planes[i].0);
            shell.patch(vec![trim, end], add(a, b));
            centers.insert(pair, add(p, add(*offset, shift)));
        }
        let out = valleys
            .iter()
            .flat_map(|&mask| (0..self.planes.len()).filter(move |i| mask & (1 << i) != 0))
            .fold([0.; 3], |n, i| add(n, self.planes[i].0));
        shell.patch(net, out);
        Ok(())
    }
}

// A single valley terminates against two convex end planes. Roll each
// half of the valley rim on its own plane. At the switch both centers
// must coincide to support a common spherical triangle.
impl network::Network {
    fn split_cap(
        &self,
        id: usize,
        pair: u32,
        law: &NetworkRadii,
        shell: &mut Shell,
        faces: &mut [Vec<Rail>],
        centers: &mut BTreeMap<u32, P>,
    ) -> R<()> {
        let p = self.vertices[id];
        let r = law.vertices[id];
        let bound = self.loft.as_ref().unwrap().clearance * 0.5;
        let bad = "Expected matching bisecting caps";
        let mut incident = BTreeMap::new();
        for (k, &(u, v)) in self.edges.iter().enumerate() {
            let q = if u == p {
                v
            } else if v == p {
                u
            } else {
                continue;
            };
            incident.insert(self.mask(p) & self.mask(q), (k, q));
        }
        let &(k, q) = incident.get(&pair).ok_or(bad)?;
        let axis = unit(sub(q, p));
        let big = law.edges[k];
        let [a, b] = [
            pair.trailing_zeros() as usize,
            31 - pair.leading_zeros() as usize,
        ];
        let cap = |i: usize| -> R<usize> {
            let side = incident
                .keys()
                .copied()
                .find(|&m| m != pair && m & (1 << i) != 0)
                .ok_or(bad)?;
            Ok((side & !pair).trailing_zeros() as usize)
        };
        let (c, d) = (cap(a)?, cap(b)?);
        let ridge = 1 << c | 1 << d;
        if (c == d && incident.len() != 3) || (c != d && !incident.contains_key(&ridge)) {
            return Err(bad.into());
        }
        let inward = self.loft.as_ref().unwrap().inside.iter().any(|&[i, j]| {
            (self.vertices[i] == p && self.vertices[j] == q)
                || (self.vertices[i] == q && self.vertices[j] == p)
        });
        // Solve the complementary cap in its own outward frame, then
        // orient each trimmed surface back toward the actual exterior.
        let sign = if inward { 1. } else { -1. };
        let [x, y, z, w] = [a, b, c, d].map(|i| mul(self.planes[i].0, sign));
        if dot(z, axis) > -0.5 || dot(w, axis) > -0.5 {
            return Err(bad.into());
        }
        let mid = unit(add(x, y));
        let origin = add(p, mul(add(x, y), big / (1. + dot(x, y))));
        // saddle() places its base at the bisector of its input normals.
        // Shift the virtual apex onto the actual carrier axis, keeping
        // the original end plane unchanged.
        let section = |u: P, v: P, n: P| {
            let delta = sub(
                mul(add(x, y), big / (1. + dot(x, y))),
                mul(add(u, v), big / (1. + dot(u, v))),
            );
            let virtual_p = add(p, sub(delta, mul(axis, dot(delta, n) / dot(axis, n))));
            saddle(virtual_p, axis, [u, v, n], big, r)
        };
        let (left, [start, ball]) = section(x, mid, z)?;
        let (right, [other, end]) = section(mid, y, w)?;
        if norm(sub(ball, other)) > 1e-10
            || dot(sub(start, p), w) + r > EPS
            || dot(sub(end, p), z) + r > EPS
        {
            return Err(bad.into());
        }
        let depth = left[0]
            .iter()
            .chain(&right[0])
            .map(|&q| dot(sub(xyz(q), origin), axis))
            .fold(0_f64, f64::max)
            + 0.25 * r;
        let center = add(origin, mul(axis, depth));
        for (rim, u, v, n, side, top, index) in
            [(left, x, mid, z, a, c, 0), (right, mid, y, w, b, d, 1)]
        {
            let arc = corner::circle(center, -big, u, v);
            if rim
                .iter()
                .flatten()
                .chain(&arc)
                .any(|&q| norm(sub(xyz(q), p)) >= bound)
            {
                return Err("Split cap exceeds local clearance".into());
            }
            faces[side].push(line(xyz(rim[0][6 * index]), xyz(arc[2 * index])));
            faces[top].push(rim[2].clone());
            shell.collar(rim[0].clone(), arc, mul(add(u, v), sign))?;
            shell.patch(rim.into(), mul(add(unit(add(u, v)), n), sign));
        }
        if c != d {
            if inward {
                shell.spherical_corner(ball, [mid, z, w], r);
            } else {
                shell.inward_corner(ball, r, [mid, z, w].map(|v| mul(v, -1.)));
            }
            centers.insert(ridge, ball);
        }
        centers.insert(pair, center);
        centers.insert(1 << a | 1 << c, start);
        centers.insert(1 << b | 1 << d, end);
        Ok(())
    }
}
