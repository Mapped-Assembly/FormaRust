//! Round an entire convex edge graph as the Minkowski sum of the
//! inward-offset polytope and a ball. Incidences are recovered from
//! supporting planes, so triangulation diagonals are never picked.
use super::*;

#[derive(Clone)]
pub(super) struct Network {
    planes: Vec<(P, f64)>,
    edges: Vec<(P, P)>,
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
        Some(Self { planes, edges })
    }
    pub fn targets(&self, stock: &Solid, picks: &mut Picks) {
        let key = format!("network/{}/{}", self.planes.len(), self.edges.len());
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
    #[cfg(test)]
    pub fn blend(&self, r: f64) -> R<Shell> {
        self.mixed(r, &Laws::new())
    }
    pub fn mixed(&self, r: f64, laws: &Laws) -> R<Shell> {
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
