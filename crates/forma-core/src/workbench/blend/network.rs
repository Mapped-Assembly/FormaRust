//! Round an entire convex edge graph as the Minkowski sum of the
//! inward-offset polytope and a ball. Incidences are recovered from
//! supporting planes, so triangulation diagonals are never picked.
use super::*;

#[derive(Clone)]
pub(super) struct Network {
    pub(super) planes: Vec<(P, f64)>,
    pub(super) edges: Vec<(P, P)>,
    pub(super) vertices: Vec<P>,
    pub(super) loft: Option<reflex::Loft>,
}
fn ordered(points: &mut [P], n: P) {
    let c = mul(
        points.iter().copied().fold([0.; 3], add),
        1. / points.len() as f64,
    );
    let x = unit(sub(points[0], c));
    let y = cross(n, x);
    let angle = |p: P| dot(y, sub(p, c)).atan2(dot(x, sub(p, c)));
    points.sort_by(|&p, &q| angle(p).total_cmp(&angle(q)));
}
impl Network {
    pub fn read(mesh: &Mesh) -> Option<Self> {
        if mesh.len() > 256 {
            return None;
        }
        let mut vertices = vec![];
        for &p in mesh.iter().flatten() {
            if !vertices.iter().any(|&q| norm(sub(p, q)) < EPS) {
                vertices.push(p)
            }
        }
        if vertices.len() < 4 || vertices.len() > 256 {
            return None;
        }
        let mut planes: Vec<(P, f64)> = vec![];
        for f in mesh {
            let mut n = normal(f);
            if !norm(n).is_finite() {
                return None;
            }
            let side = |n: P, p: P| dot(n, sub(p, f[0]));
            if vertices.iter().any(|&p| side(n, p) > EPS) {
                n = mul(n, -1.)
            }
            if vertices.iter().any(|&p| side(n, p) > EPS)
                || f.iter().any(|&p| side(n, p).abs() > EPS)
            {
                return None;
            }
            if !planes.iter().any(|&(m, _)| norm(sub(n, m)) < 1e-9) {
                planes.push((n, dot(n, f[0])))
            }
        }
        if !(4..=32).contains(&planes.len()) {
            return None;
        }
        // Boolean panels can split an edge into several collinear
        // segments. Only intersections of three or more supports are vertices.
        vertices.retain(|&p| {
            planes
                .iter()
                .filter(|&&(n, d)| (dot(n, p) - d).abs() < EPS)
                .count()
                >= 3
        });
        let mut edges = vec![];
        for (i, &(a, h)) in planes.iter().enumerate() {
            for &(b, k) in &planes[..i] {
                let on: Vec<_> = vertices
                    .iter()
                    .copied()
                    .filter(|&p| (dot(p, a) - h).abs() < EPS && (dot(p, b) - k).abs() < EPS)
                    .collect();
                if let [u, v] = on[..] {
                    edges.push((u, v))
                }
            }
        }
        if vertices.len() + planes.len() != edges.len() + 2 {
            return None;
        }
        Some(Self {
            planes,
            edges,
            vertices,
            loft: None,
        })
    }
    pub(super) fn mask(&self, p: P) -> u32 {
        if let Some(loft) = &self.loft {
            return loft.masks[self.vertices.iter().position(|&v| v == p).unwrap()];
        }
        self.planes
            .iter()
            .enumerate()
            .fold(0, |mask, (i, &(n, h))| {
                if (dot(n, p) - h).abs() < EPS {
                    mask | 1 << i
                } else {
                    mask
                }
            })
    }
    pub fn targets(&self, stock: &Solid, picks: &mut Picks) {
        let topology = self
            .vertices
            .iter()
            .map(|&v| format!("{:x}", self.mask(v)))
            .collect::<Vec<_>>()
            .join(".");
        let key = format!(
            "network/{}/{}/{}",
            self.planes.len(),
            self.edges.len(),
            topology
        );
        let key = if let Some(loft) = &self.loft {
            if loft.reflex.is_empty() {
                format!("{key}/inside/{:?}", loft.inside)
            } else {
                format!("{key}/reflex/{:?}", loft.reflex)
            }
        } else {
            key
        };
        for &(p, q) in &self.edges {
            picks.push(NETWORK, key.clone(), &[stock.world(p), stock.world(q)])
        }
    }
    fn owners(&self, p: P, q: P, offset: f64) -> Vec<usize> {
        self.planes
            .iter()
            .enumerate()
            .filter_map(|(i, &(n, d))| {
                [p, q]
                    .iter()
                    .all(|&v| (dot(v, n) - d + offset).abs() < EPS)
                    .then_some(i)
            })
            .collect()
    }
    pub fn individual(&self, s: &Solid, picks: &mut Picks) {
        for (i, &(p, q)) in self.edges.iter().enumerate() {
            let ends = [self.owners(p, p, 0.), self.owners(q, q, 0.)];
            picks.push(
                mixed::EDGE + i,
                format!("member/{}/{i}/{ends:?}", self.edges.len()),
                &[s.world(p), s.world(q)],
            )
        }
    }
    pub fn blend(&self, r: f64) -> R<Shell> {
        self.members(r, &Laws::new())
    }
    pub fn members(&self, r: f64, laws: &Laws) -> R<Shell> {
        if self.loft.is_some() {
            return self.mixed(&NetworkRadii {
                edges: vec![r; self.edges.len()],
                vertices: vec![r; self.vertices.len()],
            });
        }
        let planes = &self.planes;
        let bad = "Offset collapses a face or edge in the corner network";
        let mut centers = vec![];
        // Every vertex is incident on three or more offset planes.
        for (i, &(a, h)) in planes.iter().enumerate() {
            for (j, &(b, k)) in planes[..i].iter().enumerate() {
                for &(c, l) in &planes[..j] {
                    let det = dot(a, cross(b, c));
                    if det.abs() < 1e-9 {
                        continue;
                    }
                    let p = mul(
                        add(
                            add(mul(cross(b, c), h - r), mul(cross(c, a), k - r)),
                            mul(cross(a, b), l - r),
                        ),
                        1. / det,
                    );
                    if planes.iter().all(|&(n, d)| dot(n, p) <= d - r + EPS)
                        && !centers.iter().any(|&q| norm(sub(p, q)) < EPS)
                    {
                        centers.push(p)
                    }
                }
            }
        }
        let mut shell = Shell::default();
        if !laws.is_empty() {
            let mut rails = BTreeMap::new();
            for (index, &(start, end)) in self.edges.iter().enumerate() {
                let id = mixed::EDGE + index;
                let pair = self.owners(start, end, 0.);
                let &[i, j] = pair.as_slice() else {
                    return Err(bad.into());
                };
                let selected: Vec<_> = centers
                    .iter()
                    .copied()
                    .filter(|&p| {
                        let owners = self.owners(p, p, r);
                        owners.contains(&i) && owners.contains(&j)
                    })
                    .collect();
                let [mut p, mut q] = selected[..] else {
                    return Err(bad.into());
                };
                if dot(sub(q, p), sub(end, start)) < 0. {
                    std::mem::swap(&mut p, &mut q)
                }
                if self.owners(p, p, r) != self.owners(start, start, 0.)
                    || self.owners(q, q, r) != self.owners(end, end, 0.)
                {
                    return Err(format!("{bad} at edge {id}"));
                }
                let (a, b) = (planes[i].0, planes[j].0);
                let sides = if let Some(&law) = laws.get(&id) {
                    mixed::ribbon(&mut shell, [p, q], [a, b], r, law)
                } else {
                    shell.patch(
                        vec![corner::circle(p, r, a, b), corner::circle(q, r, a, b)],
                        add(a, b),
                    );
                    [a, b].map(|n| vec![line(add(p, mul(n, r)), add(q, mul(n, r)))])
                };
                for (k, side) in [i, j].into_iter().zip(sides) {
                    rails
                        .entry(k)
                        .or_insert_with(Vec::new)
                        .push((id, p, q, side))
                }
            }
            if centers.len() + planes.len() != self.edges.len() + 2 {
                return Err(bad.into());
            }
            for (i, &(n, _)) in planes.iter().enumerate() {
                let face = rails.remove(&i).ok_or(bad)?;
                let mut points: Vec<P> = vec![];
                for &(_, p, q, _) in &face {
                    for v in [p, q] {
                        if !points.contains(&v) {
                            points.push(v)
                        }
                    }
                }
                if points.len() != face.len() || points.len() < 3 {
                    return Err(bad.into());
                }
                ordered(&mut points, n);
                let mid = add(
                    mul(
                        points.iter().copied().fold([0.; 3], add),
                        1. / points.len() as f64,
                    ),
                    mul(n, r),
                );
                let mut boundary = vec![];
                for (&p, &q) in points.iter().zip(points.iter().cycle().skip(1)) {
                    let (id, start, _, side) = face
                        .iter()
                        .find(|(_, a, b, _)| (*a == p && *b == q) || (*a == q && *b == p))
                        .ok_or(bad)?;
                    let mut paths = side.clone();
                    if paths.len() > 1 {
                        mixed::clearance(&paths, n, mid, *id)?
                    }
                    if *start != p {
                        paths.reverse();
                        for e in &mut paths {
                            e.reverse()
                        }
                    }
                    boundary.extend(paths)
                }
                shell.plane(boundary, n)
            }
        } else {
            let mut edge_count = 0;
            for (i, &(a, h)) in planes.iter().enumerate() {
                let mut face: Vec<_> = centers
                    .iter()
                    .copied()
                    .filter(|&p| (dot(a, p) - h + r).abs() < EPS)
                    .collect();
                if face.len() < 3 {
                    return Err(bad.into());
                }
                ordered(&mut face, a);
                let pts: Vec<_> = face.iter().map(|&p| add(p, mul(a, r))).collect();
                shell.polygon(&pts, a);
                for &(b, k) in &planes[..i] {
                    let side: Vec<_> = face
                        .iter()
                        .copied()
                        .filter(|&p| (dot(b, p) - k + r).abs() < EPS)
                        .collect();
                    if let [p, q] = side[..] {
                        edge_count += 1;
                        shell.patch(
                            vec![corner::circle(p, r, a, b), corner::circle(q, r, a, b)],
                            add(a, b),
                        );
                    }
                }
            }
            if edge_count != self.edges.len() || centers.len() + planes.len() != edge_count + 2 {
                return Err(bad.into());
            }
        }
        for p in centers {
            let mut ns: Vec<_> = planes
                .iter()
                .filter(|&&(n, d)| (dot(n, p) - d + r).abs() < EPS)
                .map(|&(n, _)| n)
                .collect();
            if ns.len() < 3 {
                return Err(bad.into());
            }
            let mid = unit(ns.iter().copied().fold([0.; 3], add));
            ordered(&mut ns, mid);
            let mut edges = vec![];
            for (&a, &b) in ns.iter().zip(ns.iter().cycle().skip(1)) {
                if dot(cross(a, b), mid) <= EPS {
                    return Err(bad.into());
                }
                edges.push(corner::circle(p, r, a, b));
            }
            let axis = unit(cross(mid, ns[0]));
            shell.0.push(Piece {
                edges,
                support: Support::Sphere {
                    inward: false,
                    center: p,
                    radius: r,
                    axis,
                    reference: mul(mid, -1.),
                },
            });
        }
        Ok(shell)
    }
}

// Independent vertex balls and edge sections. Work in the local support
// frame, before applying any rigid placement of the source feature.
impl Network {
    /// Intersect the inward half-spaces incident at a vertex. The dual
    /// normal polygon may subdivide into multiple spherical patches. An
    /// interior diagonal contributes a short cylinder, never a new pick.
    fn junction(
        &self,
        v: P,
        radius: f64,
        inward: bool,
        shell: &mut Shell,
        faces: &mut [Vec<Rail>],
    ) -> R<BTreeMap<u32, P>> {
        // An all-reflex vertex is the complement of a convex fan.
        let sign = if inward { -1. } else { 1. };
        let normal = |i: usize| mul(self.planes[i].0, sign);
        let mask = self.mask(v);
        let ids: Vec<_> = (0..self.planes.len())
            .filter(|i| mask & (1 << i) != 0)
            .collect();
        let mut centers = BTreeMap::<u32, P>::new();
        for (i, &ai) in ids.iter().enumerate() {
            let a = normal(ai);
            for (j, &bi) in ids[..i].iter().enumerate() {
                let b = normal(bi);
                for &ci in &ids[..j] {
                    let c = normal(ci);
                    let det = dot(a, cross(b, c));
                    if det.abs() < 1e-9 {
                        continue;
                    }
                    let shift = mul(
                        add(cross(a, b), add(cross(b, c), cross(c, a))),
                        -radius / det,
                    );
                    let point = add(v, shift);
                    let mut active = 0u32;
                    for &id in &ids {
                        let gap = dot(normal(id), shift) + radius;
                        if gap > 1e-9 {
                            active = 0;
                            break;
                        }
                        if gap.abs() < 1e-9 {
                            active |= 1 << id
                        }
                    }
                    if active.count_ones() < 3 {
                        continue;
                    }
                    if self.loft.is_none()
                        && self.planes.iter().enumerate().any(|(k, &(n, h))| {
                            mask & (1 << k) == 0 && h - dot(n, point) - radius <= EPS
                        })
                    {
                        return Err("Junction ball collides with another face".into());
                    }
                    if centers
                        .get(&active)
                        .is_some_and(|&q| norm(sub(q, point)) > EPS)
                    {
                        return Err("Ill-conditioned corner supports".into());
                    }
                    centers.entry(active).or_insert(point);
                }
            }
        }
        let mut boundary = BTreeMap::new();
        let mut bridges = 0;
        for (active, center) in centers {
            let polar = unit(sub(v, center));
            let mut ns: Vec<_> = ids
                .iter()
                .filter(|&&i| active & (1 << i) != 0)
                .map(|&i| normal(i))
                .collect();
            // The polar axis orders normals on their small circle, but
            // can fall outside an obtuse spherical triangle. Use the
            // interior normal sum for winding and the STEP chart.
            ordered(&mut ns, polar);
            let mid = unit(ns.iter().copied().fold([0.; 3], add));
            let mut edges = vec![];
            for (&a, &b) in ns.iter().zip(ns.iter().cycle().skip(1)) {
                if dot(cross(a, b), mid) <= EPS {
                    return Err("Ambiguous corner cycle".into());
                }
                let id = |n| ids.iter().copied().find(|&i| normal(i) == n).unwrap();
                let (i, j) = (id(a), id(b));
                let pair = (1 << i) | (1 << j);
                let arc = corner::circle(center, radius, a, b);
                if let Some(other) = boundary.remove(&pair) {
                    if norm(sub(center, other)) <= EPS {
                        return Err("Collapsed junction bridge".into());
                    }
                    let prev = corner::circle(other, radius, a, b);
                    faces[i].push(line(xyz(prev[0]), xyz(arc[0])));
                    faces[j].push(line(xyz(prev[2]), xyz(arc[2])));
                    shell.patch(vec![prev, arc.clone()], mul(add(a, b), sign));
                    bridges += 1;
                } else {
                    boundary.insert(pair, center);
                }
                edges.push(arc);
            }
            if inward {
                edges.reverse();
                for arc in &mut edges {
                    arc.reverse();
                }
            }
            shell.0.push(Piece {
                edges,
                support: Support::Sphere {
                    inward,
                    center,
                    radius,
                    axis: unit(cross(mid, ns[0])),
                    reference: mul(mid, -1.),
                },
            });
        }
        if boundary.len() != ids.len() || bridges + 3 > ids.len() {
            return Err("Incomplete junction fan".into());
        }
        Ok(boundary)
    }
    pub fn mixed(&self, law: &NetworkRadii) -> R<Shell> {
        if self.edges.len() != law.edges.len() || self.vertices.len() != law.vertices.len() {
            return Err("Network radius count changed. Reselect the network".into());
        }
        let mut shell = Shell::default();
        let mut faces = vec![Vec::<Rail>::new(); self.planes.len()];
        let mut centers = vec![BTreeMap::new(); self.vertices.len()];
        for &r in law.edges.iter().chain(&law.vertices) {
            positive(r)?;
        }
        let shared = self.loft.as_ref().is_some_and(reflex::Loft::shared);
        let carriers = if shared {
            self.joined_corners(law, &mut shell, &mut faces, &mut centers)?
        } else {
            self.inside_edges(law, &mut shell, &mut faces, &mut centers)?;
            BTreeSet::new()
        };
        for (i, (&v, &r)) in self.vertices.iter().zip(&law.vertices).enumerate() {
            if !centers[i].is_empty() {
                continue;
            }
            let inward = self
                .loft
                .as_ref()
                .is_some_and(|g| g.inside.iter().any(|edge| edge.contains(&i)));
            centers[i] = self
                .junction(v, r, inward, &mut shell, &mut faces)
                .map_err(|e| format!("Vertex {}: {e}", i + 1))?;
            if let Some(loft) = &self.loft {
                if centers[i]
                    .values()
                    .any(|&q| norm(sub(q, v)) >= 0.5 * loft.clearance)
                {
                    return Err(format!("Vertex {}: Corner exceeds local clearance", i + 1));
                }
            }
        }
        let origin = mul(
            self.vertices.iter().copied().fold([0.; 3], add),
            1. / self.vertices.len() as f64,
        );

        let vertex = |p| self.vertices.iter().position(|&q| p == q).unwrap();
        for (k, &(p, q)) in self.edges.iter().enumerate() {
            let err = |msg: &str| format!("Network edge {}: {msg}", k + 1);
            let r = law.edges[k];
            positive(r).map_err(|e| err(&e))?;
            let pair = self.mask(p) & self.mask(q);
            let ids: Vec<_> = (0..faces.len()).filter(|i| pair & (1 << i) != 0).collect();
            let &[i, j] = ids.as_slice() else {
                return Err(err("Ambiguous support pair"));
            };
            let (a, b) = (self.planes[i].0, self.planes[j].0);
            let axis = unit(sub(q, p));
            let bis = mul(add(a, b), 1. / (1. + dot(a, b)));
            let (u, v) = (vertex(p), vertex(q));
            let inward = self
                .loft
                .as_ref()
                .is_some_and(|g| g.inside.contains(&[u, v]));
            if inward && !shared {
                continue;
            }
            let sign = if inward { -1. } else { 1. };
            let radius = |id: usize| {
                if carriers.contains(&(id, pair)) {
                    r
                } else {
                    law.vertices[id]
                }
            };
            let (ru, rv) = (radius(u), radius(v));
            let center = |idx: usize| {
                centers[idx]
                    .get(&pair)
                    .copied()
                    .ok_or_else(|| err("Missing junction contact"))
            };
            let start = add(center(u)?, mul(bis, sign * ru));
            let end = add(center(v)?, mul(bis, sign * rv));
            let length = dot(sub(end, start), axis);
            if length <= EPS || dot(sub(start, p), axis) < -EPS || dot(sub(q, end), axis) < -EPS {
                return Err(err("Corner setbacks overlap or leave the edge"));
            }
            // A circular strip at station s has outward normal proportional
            // to n + (n·bis-1) r'(s) axis. Bound its radial dot product
            // from below over the whole span, including both cubic ramps.
            let clearance = dot(sub(p, origin), a).min(dot(sub(p, origin), b));
            let reach = dot(sub(start, origin), axis)
                .abs()
                .max(dot(sub(end, origin), axis).abs());
            let slope = 4.5 * (r - ru).abs().max((r - rv).abs()) / length;
            if let Some(loft) = &self.loft {
                if (norm(bis) - 1.).max(norm(sub(bis, a))) * r.max(ru).max(rv)
                    >= 0.5 * loft.clearance
                {
                    return Err(err("Radius exceeds loft clearance"));
                }
            } else if clearance <= (norm(bis) - 1.) * (r.max(ru).max(rv) + slope * reach) + EPS {
                return Err(err("Radius transition may fold across a neighboring face"));
            }
            // A paired split cap has two circular seams at each end.
            // Carry the same normal partition down the full cylinder.
            let split = |id: usize| {
                carriers.contains(&(id, pair)) && self.mask(self.vertices[id]).count_ones() == 4
            };
            if split(u) || split(v) {
                if !carriers.contains(&(u, pair)) || !carriers.contains(&(v, pair)) {
                    return Err(err("Carrier requires matching split caps"));
                }
                let mid = unit(add(a, b));
                for (x, y, face, index) in [(a, mid, i, 0), (mid, b, j, 2)] {
                    let first = corner::circle(center(u)?, sign * r, x, y);
                    let last = corner::circle(center(v)?, sign * r, x, y);
                    faces[face].push(line(xyz(first[index]), xyz(last[index])));
                    shell.patch(vec![first, last], add(x, y));
                }
                continue;
            }
            // Exact cubic smoothstep shoulders have zero end slope. The
            // central third is an exact cylinder at the requested radius.
            let spans: [&[f64]; 3] = [&[ru, ru, r, r], &[r, r], &[r, r, rv, rv]];
            for (segment, values) in spans.iter().enumerate() {
                let mut net = vec![];
                for (m, &radius) in values.iter().enumerate() {
                    let t = (segment as f64 + m as f64 / (values.len() - 1) as f64) / 3.;
                    let apex = add(start, mul(sub(end, start), t));
                    let row = corner::circle(
                        sub(apex, mul(bis, sign * radius)),
                        radius,
                        mul(a, sign),
                        mul(b, sign),
                    );
                    if self.loft.is_none()
                        && row
                            .iter()
                            .any(|&pt| self.planes.iter().any(|&(n, h)| dot(n, xyz(pt)) > h + EPS))
                    {
                        return Err(err("Trim crosses another support"));
                    }
                    net.push(row);
                }
                faces[i].push(net.iter().map(|row| row[0]).collect());
                faces[j].push(net.iter().map(|row| row[2]).collect());
                shell.patch(net, add(a, b));
            }
        }
        for (mut rails, &(n, _)) in faces.into_iter().zip(&self.planes) {
            let mut cycle = vec![rails.pop().ok_or("Missing contact curve")?];
            while !rails.is_empty() {
                let end = xyz(*cycle.last().unwrap().last().unwrap());
                let close = |&p: &Pole| norm(sub(xyz(p), end)) < EPS;
                let i = rails
                    .iter()
                    .position(|e| close(&e[0]) || close(e.last().unwrap()))
                    .ok_or("Disconnected contact curves")?;
                let mut rail = rails.swap_remove(i);
                if !close(&rail[0]) {
                    rail.reverse()
                }
                cycle.push(rail);
            }
            shell.plane(cycle, n);
        }
        Ok(shell)
    }
}
