//! Recover bounded support from indexed, oriented triangles. Planes are
//! authoritative by default. A smooth replacement requires an explicit budget.
use super::*;
use spatial::{Expr, Model, Surface};

pub(super) struct Recovery {
    pub mesh: Mesh,
    pub shape: Option<kernel::Solid>,
    pub planes: Option<Model>,
    pub report: Value,
}

fn validate(vertices: &[P], triangles: &[[usize; 3]]) -> R<Mesh> {
    if !(4..=4096).contains(&triangles.len())
        || !(4..=2048).contains(&vertices.len())
        || vertices
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > 1e6)
    {
        return Err("Expected a bounded indexed solid mesh".into());
    }
    let mut directed = BTreeMap::new();
    let mut mesh = Vec::with_capacity(triangles.len());
    let mut incident = vec![0; vertices.len()];
    for (i, &t) in triangles.iter().enumerate() {
        if t.iter().any(|&j| j >= vertices.len()) {
            return Err("Invalid mesh index".into());
        }
        let [a, b, c] = t.map(|j| vertices[j]);
        if norm(cross(sub(b, a), sub(c, a))) <= EPS * EPS {
            return Err("Degenerate mesh triangle".into());
        }
        for k in 0..3 {
            incident[t[k]] += 1;
            if directed.insert((t[k], t[(k + 1) % 3]), i).is_some() {
                return Err("Duplicate or reversed mesh incidence".into());
            }
        }
        mesh.push(vec![a, b, c]);
    }
    if incident.contains(&0)
        || directed
            .keys()
            .any(|&(a, b)| !directed.contains_key(&(b, a)))
    {
        return Err("Open mesh or unused vertex".into());
    }
    let mut todo = vec![0];
    let mut seen = BTreeSet::new();
    while let Some(i) = todo.pop() {
        if seen.insert(i) {
            let t = triangles[i];
            for k in 0..3 {
                todo.push(directed[&(t[(k + 1) % 3], t[k])]);
            }
        }
    }
    if seen.len() != mesh.len()
        || vertices.len() + triangles.len() != directed.len() / 2 + 2
        || volume(&mesh) <= EPS
    {
        return Err("Expected one outward closed shell without handles".into());
    }
    Ok(mesh)
}

// The two caps may have interior triangulation vertices. Each side triangle
// must cover one half of a vertical quad, with a matched diagonal.
fn prism(mesh: &Mesh) -> Option<(Face, f64, f64)> {
    let [lo, hi] = bounds(mesh);
    let mut next = BTreeMap::new();
    let mut sides = vec![];
    let key = |v: P| [v[0].to_bits(), v[1].to_bits()];
    let mut caps = [0.; 2];
    for f in mesh {
        if f.iter().any(|p| p[2] != lo[2] && p[2] != hi[2]) {
            return None;
        }
        if f.iter().all(|p| p[2] == f[0][2]) {
            let top = f[0][2] == hi[2];
            let area = cross(sub(f[1], f[0]), sub(f[2], f[0]))[2] * 0.5;
            if (area > 0.) != top {
                return None;
            }
            caps[usize::from(top)] += area.abs();
            continue;
        }
        let i = (0..3).find(|&i| f[i][2] == f[(i + 1) % 3][2])?;
        let (a, b, c) = (f[i], f[(i + 1) % 3], f[(i + 2) % 3]);
        if key(c) != key(a) && key(c) != key(b) {
            return None;
        }
        if a[2] == lo[2] {
            if next.insert(key(a), (a, b)).is_some() {
                return None;
            }
        } else {
            sides.push((key(b), key(a)))
        }
    }
    if next.len() < 3
        || next.len() != sides.len()
        || sides
            .iter()
            .any(|(a, b)| next.get(a).is_none_or(|(_, q)| key(*q) != *b))
    {
        return None;
    }
    let start = *next.keys().next()?;
    let mut at = start;
    let mut ring = vec![];
    while let Some(([x, y, _], b)) = next.remove(&at) {
        ring.push([x, y, 0.]);
        at = key(b);
    }
    if !next.is_empty() || at != start {
        return None;
    }
    let area = kernel::signed_area(&kernel::polygon(&ring));
    if caps.iter().any(|v| (v - area).abs() > EPS * area.max(1.)) {
        return None;
    }
    Some((ring, lo[2], hi[2]))
}

fn cylinder(ring: &Face, budget: f64) -> R<(kernel::Loop, f64)> {
    if !budget.is_finite() || budget <= 0. || ring.len() < 6 {
        return Err("Cylinder fitting needs a positive tolerance and at least six sides".into());
    }
    let center = mul(
        ring.iter().copied().fold([0.; 3], add),
        1. / ring.len() as f64,
    );
    let mut inner = f64::INFINITY;
    let mut outer: f64 = 0.;
    for e in kernel::polygon(ring) {
        let n = unit(cross(sub(e.b, e.a), BASIS[2]));
        if ring.iter().any(|&v| dot(sub(v, e.a), n) > EPS) {
            return Err("Cylinder fitting needs a convex ring".into());
        }
        inner = inner.min(dot(sub(e.a, center), n));
        outer = outer.max(norm(sub(e.a, center)));
    }
    // Every ray meets both boundaries between the inscribed and enclosing
    // circles. Include chord sagitta even when every vertex is on the circle.
    let error = outer - inner;
    if inner <= EPS || error > budget {
        return Err(format!(
            "Cylinder radial deviation {error:.9} mm exceeds tolerance"
        ));
    }
    let mut w = kernel::circle(outer, true);
    for e in &mut w {
        e.a = add(e.a, center);
        e.b = add(e.b, center);
        e.center = Some(center);
    }
    Ok((w, error))
}

// Every triangle is either a cap triangle or contains an axial edge.
// Test those four directions against the complete indexed shell. Weld
// projection roundoff only, charging the displacement to the fit budget.
struct Frame {
    ring: Face,
    lo: f64,
    hi: f64,
    axes: [P; 3],
    origin: P,
    error: f64,
}

fn framed(mesh: &Mesh) -> Option<Frame> {
    if let Some((ring, lo, hi)) = prism(mesh) {
        return Some(Frame {
            ring,
            lo,
            hi,
            axes: BASIS,
            origin: [0.; 3],
            error: 0.,
        });
    }
    let f = &mesh[0];
    let o = f[0];
    let trial = |z: P| -> Option<Frame> {
        let x = unit(cross(if z[0].abs() < 0.8 { BASIS[0] } else { BASIS[1] }, z));
        let axes = [x, cross(z, x), z];
        let local = |p| axes.map(|a| dot(sub(p, o), a));
        let mut points = BTreeMap::new();
        for &p in mesh.iter().flatten() {
            points.insert(p.map(f64::to_bits), local(p));
        }
        let (lo, hi) = points
            .values()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                (a.min(p[2]), b.max(p[2]))
            });
        let tol = 1e-9;
        if hi - lo <= EPS {
            return None;
        }
        let mut columns: Vec<P> = vec![];
        let mut error: f64 = 0.;
        for q in points.values_mut() {
            let mut v = *q;
            if (v[2] - lo).abs() < tol {
                v[2] = lo
            } else if (v[2] - hi).abs() < tol {
                v[2] = hi
            } else {
                return None;
            }
            if let Some(p) = columns
                .iter()
                .find(|p| (p[0] - v[0]).hypot(p[1] - v[1]) < tol)
            {
                v[0] = p[0];
                v[1] = p[1];
            } else {
                columns.push(v)
            }
            error = error.max(norm(sub(*q, v)));
            *q = v;
        }
        let projected = mesh
            .iter()
            .map(|tri| tri.iter().map(|p| points[&p.map(f64::to_bits)]).collect())
            .collect();
        let (ring, lo, hi) = prism(&projected)?;
        Some(Frame {
            ring,
            lo,
            hi,
            axes,
            origin: o,
            error,
        })
    };
    std::iter::once(normal(f))
        .chain((0..3).map(|i| unit(sub(f[i], f[(i + 1) % 3]))))
        .find_map(trial)
}

pub(super) fn recover(
    id: Id,
    vertices: &[P],
    triangles: &[[usize; 3]],
    budget: Option<f64>,
) -> R<Recovery> {
    let mesh = validate(vertices, triangles)?;
    if let Some(Frame {
        ring,
        lo,
        hi,
        axes,
        origin,
        error: snap,
    }) = framed(&mesh)
    {
        let contour = kernel::polygon(&ring);
        kernel::Solid::extrude(contour.clone(), hi - lo)?;
        let (w, error) = if let Some(t) = budget {
            cylinder(&ring, t - snap)?
        } else {
            (contour, 0.)
        };
        let mut shape = kernel::Solid::new(vec![kernel::Layer {
            lo,
            hi,
            loops: vec![w],
        }])?;
        shape.align(axes, origin);
        return Ok(Recovery {
            mesh: shape.mesh()?,
            shape: Some(shape),
            planes: None,
            report: json!({"support":if budget.is_some(){"cylinder"}else{"prism"},"max_error_mm":error+snap}),
        });
    }
    if budget.is_some() {
        return Err("Expected a pair of matching parallel rings".into());
    }
    let mut surfaces: Vec<Surface> = vec![];
    let mut expr = Expr::Constant(true);
    for f in &mesh {
        let axis = normal(f);
        if surfaces
            .iter()
            .any(|s| norm(sub(s.axis, axis)) < 1e-12 && dot(sub(s.origin, f[0]), axis).abs() < EPS)
        {
            continue;
        }
        if surfaces.len() >= 96 || vertices.iter().any(|&q| dot(sub(q, f[0]), axis) > EPS) {
            return Err("Expected a prism or convex mesh with at most 96 planes".into());
        }
        let index = surfaces.len();
        surfaces.push(Surface {
            origin: f[0],
            axis,
            radius: 0.,
            source: id,
            index,
        });
        expr = expr.join(Mode::Intersect, Expr::Half(index));
    }
    Ok(Recovery {
        mesh,
        shape: None,
        report: json!({"support":"planes","count":surfaces.len()}),
        planes: Some(Model { surfaces, expr }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tetrahedron_preserves_planes_and_rejects_bad_incidence() {
        let p = [[0.; 3], BASIS[0], BASIS[1], BASIS[2]];
        let mut faces = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
        let r = recover(3, &p, &faces, None).unwrap();
        assert_eq!(r.planes.unwrap().surfaces.len(), 4);
        assert!(recover(3, &p, &faces, Some(1.)).is_err());
        faces[0].swap(0, 1);
        assert!(recover(3, &p, &faces, None).is_err());
        faces[0][0] = 4;
        assert!(recover(3, &p, &faces, None).is_err());
    }

    #[test]
    fn cylinder_budget_includes_chords() {
        let ring = (0..16)
            .map(|i| {
                let (s, c) = (std::f64::consts::TAU * i as f64 / 16.).sin_cos();
                [6. * c, 6. * s, 0.]
            })
            .collect();
        assert!(cylinder(&ring, 0.01).is_err());
        let (_, error) = cylinder(&ring, 0.12).unwrap();
        assert!((error - 6. * (1. - (std::f64::consts::PI / 16.).cos())).abs() < 1e-10);
    }
}
