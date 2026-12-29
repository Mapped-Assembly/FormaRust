//! Static, unsigned triangle surface distance in a common millimetre frame.
//! Callers validate finite, nondegenerate triangles. Predicates use f64 and
//! assume well-conditioned faces and differences resolvable at scene scale.
//! Near coincidence, rounding can affect the selected feature and leave a tiny
//! residual gap. The caller owns tolerances, solid classification and policy.

type Vec3 = [f64; 3];
type Triangle = [Vec3; 3];

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn along(p: Vec3, direction: Vec3, fraction: f64) -> Vec3 {
    std::array::from_fn(|i| p[i] + direction[i] * fraction)
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross([a, b, c]: Vec3, [x, y, z]: Vec3) -> Vec3 {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}

fn edges([a, b, c]: Triangle) -> [(Vec3, Vec3); 3] {
    [(a, b), (b, c), (c, a)]
}

/// Return a point on each closed triangle in argument order. Input feature
/// order breaks ties between equivalent witnesses. A crossing has zero
/// distance even when every vertex and every pair of edges is separated.
pub(super) fn closest(a: Triangle, b: Triangle) -> (Vec3, Vec3) {
    let mut best = f64::INFINITY;
    let mut pair = (a[0], b[0]);
    let mut consider = |p, q| {
        let delta = sub(p, q);
        let squared = dot(delta, delta);
        if squared < best {
            best = squared;
            pair = (p, q);
        }
    };

    for (vertices, face, reversed) in [(a, b, false), (b, a, true)] {
        let n = cross(sub(face[1], face[0]), sub(face[2], face[0]));
        // Each inward half-plane is perpendicular to the face.
        let sides = edges(face).map(|(p, q)| (p, cross(n, sub(q, p))));
        let inside = |p| sides.iter().all(|&(o, d)| dot(d, sub(p, o)) >= 0.);
        let heights = vertices.map(|p| dot(n, sub(p, face[0])));
        for i in 0..3 {
            let j = (i + 1) % 3;
            let p = vertices[i];
            let (h, k) = (heights[i], heights[j]);
            if (h < 0. && k > 0.) || (h > 0. && k < 0.) {
                let hit = along(p, sub(vertices[j], p), h / (h - k));
                if inside(hit) {
                    return (hit, hit);
                }
            }

            // For a vertex outside the face prism, the closest point lies
            // on its boundary. Clamping includes all vertex-vertex pairs.
            let mut offer = |q| {
                if reversed {
                    consider(q, p)
                } else {
                    consider(p, q)
                }
            };
            let projected = along(p, n, -h / dot(n, n));
            if inside(projected) {
                offer(projected);
            } else {
                for (start, end) in edges(face) {
                    let d = sub(end, start);
                    let t = dot(sub(p, start), d) / dot(d, d);
                    offer(along(start, d, t.clamp(0., 1.)));
                }
            }
        }
    }

    // Remaining minima occur in the interiors of two nonparallel edges.
    // Use the squared cross product to avoid subtracting almost equal
    // squared dot products for nearly parallel lines. Parallel edges have
    // an endpoint minimizer already covered above.
    for (p, end_a) in edges(a) {
        let u = sub(end_a, p);
        for (q, end_b) in edges(b) {
            let v = sub(end_b, q);
            let axis = cross(u, v);
            let denominator = dot(axis, axis);
            if denominator == 0. {
                continue;
            }
            let w = sub(q, p);
            let s = dot(cross(w, v), axis) / denominator;
            let t = dot(cross(w, u), axis) / denominator;
            if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
                let x = along(p, u, s);
                if dot(axis, w) == 0. {
                    return (x, x);
                }
                consider(x, along(q, v, t));
            }
        }
    }
    pair
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Triangle = [[0., 0., 0.], [8., 0., 0.], [0., 8., 0.]];

    fn check_unique(a: Triangle, b: Triangle, x: Vec3, y: Vec3) {
        for (left, right, p, q) in [(a, b, x, y), (b, a, y, x)] {
            let (u, v) = closest(left, right);
            for i in 0..3 {
                assert!((u[i] - p[i]).abs() < 1e-12, "{u:?} vs {p:?}");
                assert!((v[i] - q[i]).abs() < 1e-12, "{v:?} vs {q:?}");
            }
        }
    }

    #[test]
    fn transverse_segment_pierces_a_face_without_any_edge_edge_contact() {
        let blade = [[1., 1., -2.], [1., 1., 2.], [3., 1., 2.]];
        // Its intersection segment lies wholly inside BASE. Try either
        // orientation and argument order. Either endpoint is a valid witness.
        for face in [BASE, [BASE[2], BASE[1], BASE[0]]] {
            for (a, b) in [(face, blade), (blade, face)] {
                let (p, q) = closest(a, b);
                assert_eq!(p, q);
                assert!((1.0..=2.0).contains(&p[0]));
                assert_eq!([p[1], p[2]], [1., 0.]);
            }
        }
    }

    #[test]
    fn coplanar_containment_and_overlap_without_a_contained_vertex() {
        let inner = [[1., 2., 0.], [2., 1., 0.], [1., 1., 0.]];
        let (p, q) = closest(BASE, inner);
        assert_eq!(p, q);
        assert!(inner.contains(&p));
        let up = [[-3., -1., 0.], [3., -1., 0.], [0., 2., 0.]];
        let down = up.map(|[x, y, z]| [x, -y, z]);
        for gap in [0., 1e-10, 2.] {
            let (p, q) = closest(up, down.map(|[x, y, _]| [x, y, gap]));
            assert_eq!(p[2], 0.);
            assert_eq!(q[2], gap);
            assert!((p[0] - q[0]).abs() < 1e-12 && (p[1] - q[1]).abs() < 1e-12);
            assert!(p[1].abs() <= 1. && p[0].abs() + p[1].abs() <= 2.);
        }
    }

    #[test]
    fn vertex_projects_to_face_edge_or_corner_and_touching_is_zero() {
        for h in [0., 2.] {
            for (tip, target) in [
                ([1., 1., h], [1., 1., 0.]),
                ([1., -3., h], [1., 0., 0.]),
                ([-2., -1., h], [0., 0., 0.]),
            ] {
                let other = [tip, [-3., -5., 4.], [-4., -5., 4.]];
                check_unique(BASE, other, target, tip);
            }
        }
        let shared_edge = [[1., 0., 0.], [5., 0., 0.], [2., -3., 0.]];
        let (p, q) = closest(BASE, shared_edge);
        assert_eq!(p, q);
        assert!((1.0..=5.0).contains(&p[0]));
        assert_eq!([p[1], p[2]], [0., 0.]);
    }

    #[test]
    fn tilted_face_rejects_a_plane_crossing_beyond_its_boundary() {
        // Unit normal (4, 0, 3) / 5. The lower face is bounded by y >= 0.
        let a = [[0., 0., 0.], [3., 0., -4.], [0., 5., 0.]];
        let b = [[5., 1., 0.], [8., -1., 3.], [9., 3., 1.]];
        check_unique(a, b, [1.8, 1., -2.4], b[0]);
        let blade = [[-1., -2., 0.], [1., -2., 0.], [0., -4., 1.]];
        check_unique(a, blade, [0.; 3], [0., -2., 0.]);
    }

    #[test]
    fn skew_and_nearly_parallel_edges_have_an_interior_minimum() {
        let a = [[-1., 0., 0.], [1., 0., 0.], [0., -1., -1.]];
        let h = 1e-5;
        for slope in [1., 1e-9] {
            let b = [[-1., slope, h], [1., -slope, h], [0., 1., 1.]];
            check_unique(a, b, [0.; 3], [0., 0., h]);
        }
    }
}
