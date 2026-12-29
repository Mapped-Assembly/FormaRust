//! Static predicates for validated convex solids. All tests concern the supplied
//! f64 coordinates in mm. No welding radius, convex hull repair or contact slop.
//! In particular, no negative gap can be rounded up to a permitted touch.

use std::cmp::Ordering::{self, Equal, Greater, Less};
use std::collections::BTreeMap;

type Point = [f64; 3];
type Edge = [Point; 2];
type Face = [Point; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Relation {
    Separated,
    Touching,
    Overlapping,
}

fn delta([a, b]: Edge) -> Point {
    std::array::from_fn(|i| b[i] - a[i])
}

use super::two_sum;

fn product(a: f64, b: f64) -> [f64; 2] {
    let r = a * b;
    [r, a.mul_add(b, -r)]
}

// Grow a non-overlapping expansion, least significant term first.
fn add(expansion: &mut Vec<f64>, mut x: f64) {
    let mut n = 0;
    for i in 0..expansion.len() {
        let [s, error] = two_sum(x, expansion[i]);
        if error != 0.0 {
            expansion[n] = error;
            n += 1;
        }
        x = s;
    }
    expansion.truncate(n);
    if x != 0.0 {
        expansion.push(x);
    }
}

/// Resolve cancellation in the scalar triple product, including subtraction
/// error in the three input edges. The coordinate bounds below keep every
/// product of three coordinate bits within the normal f64 exponent range.
fn exact_sign(edges: [Edge; 3]) -> Ordering {
    let scale = |terms: [f64; 2], factor: f64| {
        terms
            .into_iter()
            .flat_map(move |x| product(x, factor))
            .filter(|&x| x != 0.)
    };
    let [a, b, c] = edges.map(|[p, q]| [0, 1, 2].map(|i| two_sum(q[i], -p[i])));
    let mut expansion = Vec::new();
    for [i, j, k] in [[0, 1, 2], [1, 2, 0], [2, 0, 1]] {
        for (u, v, sign) in [(j, k, 1.), (k, j, -1.)] {
            for x in a[i].into_iter().filter(|&x| x != 0.) {
                for xy in scale(b[u], sign * x) {
                    for term in scale(c[v], xy) {
                        add(&mut expansion, term);
                    }
                }
            }
        }
    }
    expansion.last().map_or(Equal, |x| x.total_cmp(&0.))
}

struct Axis {
    edges: [Edge; 2],
    normal: Point,
    error: Point,
}

impl Axis {
    fn new(a: Edge, b: Edge) -> Self {
        let [x, y, z] = delta(a);
        let [u, v, w] = delta(b);
        let terms = [[y * w, z * v], [z * u, x * w], [x * v, y * u]];
        Self {
            edges: [a, b],
            normal: terms.map(|[p, q]| p - q),
            // Bound the absolute roundoff of the triple product by the sum
            // of its six unsigned terms (each path uses < 12 roundings).
            error: terms.map(|[p, q]| 32. * f64::EPSILON * (p.abs() + q.abs())),
        }
    }

    fn face([p, q, r]: Face) -> Self {
        Self::new([p, q], [p, r])
    }

    fn compare(&self, p: Point, q: Point) -> Ordering {
        let d = delta([q, p]);
        let dot = |x: Point, y: Point| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
        let value = dot(self.normal, d);
        let bound = dot(self.error, d.map(f64::abs));
        if value.abs() > bound {
            value.total_cmp(&0.)
        } else if bound == 0. || p == q {
            Equal
        } else {
            exact_sign([self.edges[0], self.edges[1], [q, p]])
        }
    }

    fn zero(&self) -> bool {
        [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
            .into_iter()
            .all(|e| self.compare(e, [0.; 3]) == Equal)
    }

    // Any two strictly interleaving projection bounds disprove separation.
    // Estimate support points cheaply, then check both inequalities exactly.
    // A bad estimate only triggers the full search.
    fn spans_overlap(&self, a: &[Point], b: &[Point]) -> bool {
        let estimate = |v: &[Point]| {
            let mut lo = (f64::INFINITY, v[0]);
            let mut hi = (f64::NEG_INFINITY, v[0]);
            let [x, y, z] = self.normal;
            for &p in v {
                let t = x * p[0] + y * p[1] + z * p[2];
                if t < lo.0 {
                    lo = (t, p);
                }
                if t > hi.0 {
                    hi = (t, p);
                }
            }
            (lo.1, hi.1)
        };
        let (amin, amax) = estimate(a);
        let (bmin, bmax) = estimate(b);
        self.compare(amin, bmax) == Less && self.compare(bmin, amax) == Less
    }

    fn extrema(&self, vertices: &[Point]) -> [Point; 2] {
        let mut lo = vertices[0];
        let mut hi = lo;
        for &p in &vertices[1..] {
            if self.compare(p, lo) == Less {
                lo = p;
            } else if self.compare(p, hi) == Greater {
                hi = p;
            }
        }
        [lo, hi]
    }
}

fn indexed(faces: &[Face]) -> (Vec<Point>, Vec<[usize; 3]>) {
    let mut points = Vec::new();
    let indices = faces
        .iter()
        .map(|face| {
            face.map(|p| {
                points.iter().position(|&q| q == p).unwrap_or_else(|| {
                    points.push(p);
                    points.len() - 1
                })
            })
        })
        .collect();
    (points, indices)
}

fn edges([a, b, c]: [usize; 3]) -> [(usize, usize); 3] {
    [(a, b), (b, c), (c, a)]
}

/// Both global winding directions are legal. Each vertex must lie in the same
/// closed half-space of each face, with one common sign across the shell.
pub(super) fn validate(faces: &[Face]) -> Result<(), &'static str> {
    if faces.len() < 4
        || faces
            .iter()
            .flatten()
            .flatten()
            .any(|x| *x != 0. && !(1e-80..=1e6).contains(&x.abs()))
    {
        return Err("invalid or unsupported solid coordinates or face count");
    }
    let (vertices, indices) = indexed(faces);
    let mut owner = BTreeMap::new();
    let mut orientation = Equal;
    for (i, &face) in faces.iter().enumerate() {
        let axis = Axis::face(face);
        if axis.zero() {
            return Err("degenerate solid face");
        }
        for edge in edges(indices[i]) {
            if owner.insert(edge, i).is_some() {
                return Err("inconsistent winding or nonmanifold solid edge");
            }
        }
        for &p in &vertices {
            let side = axis.compare(p, face[0]);
            if side != Equal {
                if orientation != Equal && side != orientation {
                    return Err("nonconvex or inconsistently wound solid");
                }
                orientation = side;
            }
        }
    }
    // At least one nonzero tetrahedron, with no opposite signed contributions.
    if orientation == Equal {
        return Err("zero volume solid");
    }
    let mut seen = vec![false; faces.len()];
    let mut stack = vec![0];
    while let Some(i) = stack.pop() {
        if seen[i] {
            continue;
        }
        seen[i] = true;
        for (a, b) in edges(indices[i]) {
            stack.push(*owner.get(&(b, a)).ok_or("open solid boundary")?);
        }
    }
    // With paired edges and connected dual, splitting any pinched vertex into
    // separate fans would increase Euler characteristic above the sphere's 2.
    if seen.contains(&false) || vertices.len() + faces.len() != owner.len() / 2 + 2 {
        return Err("disconnected or nonspherical solid topology");
    }
    Ok(())
}

/// Strict containment. A point on any supporting plane fails this test.
pub(super) fn inside(solid: &[Face], point: Point) -> bool {
    let mut side = Equal;
    for &face in solid {
        let sign = Axis::face(face).compare(point, face[0]);
        if sign == Equal || (side != Equal && side != sign) {
            return false;
        }
        side = sign;
    }
    side != Equal
}

/// Complete convex SAT, including edge-edge axes and nested solids.
/// Requires validated, nonempty solids in a common frame.
pub(super) fn relation(a: &[Face], b: &[Face]) -> Relation {
    let mesh = |faces: &[Face]| {
        let (v, t) = indexed(faces);
        let e: Vec<_> = t
            .into_iter()
            .flat_map(edges)
            .filter(|(i, j)| i < j)
            .map(|(i, j)| [v[i], v[j]])
            .collect();
        (v, e)
    };
    let (va, ea) = mesh(a);
    let (vb, eb) = mesh(b);
    let normals = a.iter().chain(b).copied().map(Axis::face);
    let crosses = ea
        .iter()
        .flat_map(|&x| eb.iter().map(move |&y| Axis::new(x, y)))
        .filter(|n| !n.zero());
    let mut result = Relation::Overlapping;
    for axis in normals.chain(crosses) {
        if axis.spans_overlap(&va, &vb) {
            continue;
        }
        let [amin, amax] = axis.extrema(&va);
        let [bmin, bmax] = axis.extrema(&vb);
        match axis.compare(amin, bmax).max(axis.compare(bmin, amax)) {
            Greater => return Relation::Separated,
            Equal => result = Relation::Touching,
            Less => (),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tetra([a, b, c, d]: [Point; 4]) -> [Face; 4] {
        [[a, c, b], [a, b, d], [a, d, c], [b, c, d]]
    }

    const BASE: [Point; 4] = [[0.; 3], [4., 0., 0.], [0., 4., 0.], [0., 0., 4.]];

    #[test]
    fn rejects_bad_winding_holes_pinches_and_dents() {
        let mut t = tetra(BASE);
        t[2].swap(0, 1);
        assert!(validate(&t).is_err());
        let mut t = tetra(BASE).to_vec();
        let [a, b, c] = t.pop().unwrap();
        // A fifth vertex subdivides the sloping face.
        for (d, ok) in [([2., 1., 1.], true), ([1.; 3], false)] {
            let mut faces = t.clone();
            faces.extend([[a, b, d], [b, c, d], [c, a, d]]);
            assert_eq!(validate(&faces).is_ok(), ok);
            faces.pop();
            assert!(validate(&faces).is_err());
        }
        let mut pinched = tetra(BASE).to_vec();
        pinched.extend(tetra(BASE.map(|v| v.map(|x| -x))));
        assert!(validate(&pinched).is_err());
        let mut flat = BASE;
        flat[3] = [1., 1., 0.];
        assert!(validate(&tetra(flat)).is_err());
        for x in [0., f64::NAN, f64::INFINITY] {
            let mut bad = BASE;
            bad[3][2] = x;
            assert!(validate(&tetra(bad)).is_err());
        }
    }

    #[test]
    fn containment_and_boundary_ignore_global_winding() {
        let outer = tetra(BASE);
        let inner = tetra(BASE.map(|v| v.map(|x| 0.5 + x * 0.125)));
        for shell in [outer, outer.map(|[a, b, c]| [a, c, b])] {
            validate(&shell).unwrap();
            assert!(inside(&shell, [1.; 3]));
            assert!(!inside(&shell, [2., 1., 1.]));
            assert!(!inside(&shell, [2.; 3]));
            assert_eq!(relation(&shell, &inner), Relation::Overlapping);
            assert_eq!(relation(&inner, &shell), Relation::Overlapping);
        }
    }

    #[test]
    fn one_ulp_either_side_of_an_oblique_contact() {
        let a = tetra(BASE);
        // Shared plane x+y+z=4. Move one vertex by one representable step.
        for (z, want) in [
            (1.0_f64.next_down(), Relation::Overlapping),
            (1., Relation::Touching),
            (1.0_f64.next_up(), Relation::Separated),
        ] {
            let b = tetra([[1., 2., z], [1., 3., 1.], [2., 2., 1.], [1., 2., 2.]]);
            validate(&b).unwrap();
            assert_eq!(relation(&a, &b), want);
            assert_eq!(relation(&b, &a), want);
        }
        let b = tetra([BASE[1], BASE[2], BASE[3], [4.; 3]]);
        assert_eq!(relation(&a, &b), Relation::Touching);
    }

    #[test]
    fn skew_edges_separate_despite_overlap_on_every_face_normal() {
        let a = tetra(BASE);
        let b = tetra([[-1., -1., 4.], [1., -2., 0.], [-2., 3., 2.], [0., -2., 1.]]);
        validate(&b).unwrap();
        // A has 5x+3y >= 0 while B has 5x+3y <= -1.
        assert_eq!(relation(&a, &b), Relation::Separated);
        assert_eq!(relation(&b, &a), Relation::Separated);
    }
}
