//! Round an entire convex edge graph as the Minkowski sum of the
//! inward-offset polytope and a ball. Incidences are recovered from
//! supporting planes, so triangulation diagonals are never picked.
use super::*;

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
    pub fn blend(&self, r: f64) -> R<Shell> {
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
