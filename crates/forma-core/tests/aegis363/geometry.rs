//! Independent, one-sided evidence. A transverse edge/face hit disproves
//! separation. Coplanarity, grazing and an empty hit list never certify it.
use serde::Serialize;

pub type V = [f64; 3];
pub type Tri = [V; 3];
pub fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn mix(a: V, b: V, t: f64) -> V {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross([a, b, c]: V, [x, y, z]: V) -> V {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}
fn normal([a, b, c]: Tri) -> V {
    cross(sub(b, a), sub(c, a))
}
pub fn area(t: Tri) -> f64 {
    let n = normal(t);
    dot(n, n).sqrt() * 0.5
}
#[derive(Debug, Serialize)]
pub struct Hit {
    pub side: usize,
    pub edge: usize,
    pub fraction: f64,
    pub bary: V,
    pub point: V,
}

// Intersect the open segment with the plane, then compare signed subareas.
// Reject endpoints, triangle boundaries and near-parallel ambiguity.
pub fn crossing(a: Tri, b: Tri) -> Option<Hit> {
    const EPS: f64 = 1e-9;
    for (side, (edge, face)) in [(a, b), (b, a)].into_iter().enumerate() {
        let n = normal(face);
        let n2 = dot(n, n);
        if n2 <= 1e-24 || area(edge) <= 1e-12 {
            continue;
        }
        let d = edge.map(|p| dot(sub(p, face[0]), n));
        for i in 0..3 {
            let j = (i + 1) % 3;
            if d[i] * d[j] >= 0. || (d[i] - d[j]).abs() <= 1e-12 * n2.sqrt() {
                continue;
            }
            let t = d[i] / (d[i] - d[j]);
            let p = mix(edge[i], edge[j], t);
            let bary: V = std::array::from_fn(|k| {
                let [u, v] = [1, 2].map(|s| sub(face[(k + s) % 3], p));
                dot(cross(u, v), n) / n2
            });
            if t > EPS && t < 1. - EPS && bary.iter().all(|&w| w > EPS) {
                return Some(Hit {
                    side,
                    edge: i,
                    fraction: t,
                    bary,
                    point: p,
                });
            }
        }
    }
    None
}

/// Cut the physical surface in its child frame, before installation or posing.
/// No artificial cap on a triangle soup. A coplanar triangle belongs to front.
pub fn half(tri: Tri, plane: [f64; 4], front: bool) -> Vec<Tri> {
    let sign = if front { 1. } else { -1. };
    let d = tri.map(|p| sign * (dot(p, [plane[0], plane[1], plane[2]]) + plane[3]));
    if !front && d == [0.; 3] {
        return vec![];
    }
    let mut poly = Vec::with_capacity(4);
    for i in 0..3 {
        let j = (i + 1) % 3;
        if d[i] >= 0. {
            poly.push(tri[i]);
        }
        if d[i] * d[j] < 0. {
            poly.push(mix(tri[i], tri[j], d[i] / (d[i] - d[j])));
        }
    }
    (2..poly.len())
        .map(|i| [poly[0], poly[i - 1], poly[i]])
        .collect()
}

#[derive(Clone)]
pub struct Face {
    pub id: [usize; 3], // unit, child, face within stream
    pub tri: Tri,
    lo: V,
    hi: V,
}
impl Face {
    pub fn new(id: [usize; 3], tri: Tri) -> Self {
        let [a, b, c] = tri;
        let lo = std::array::from_fn(|i| a[i].min(b[i]).min(c[i]));
        let hi = std::array::from_fn(|i| a[i].max(b[i]).max(c[i]));
        Self { id, tri, lo, hi }
    }
}

/// B is sorted by minimum Y. Bounds only discard disjoint triangle pairs.
pub fn first(a: &[Face], b: &[Face]) -> Option<([[usize; 3]; 2], Hit)> {
    for left in a {
        for right in b {
            if right.lo[1] > left.hi[1] {
                break;
            }
            if right.hi[1] < left.lo[1]
                || right.hi[0] < left.lo[0]
                || right.lo[0] > left.hi[0]
                || right.hi[2] < left.lo[2]
                || right.lo[2] > left.hi[2]
            {
                continue;
            }
            if let Some(hit) = crossing(left.tri, right.tri) {
                return Some(([left.id, right.id], hit));
            }
        }
    }
    None
}
pub fn order(faces: &mut [Face]) {
    faces.sort_by(|a, b| a.lo[1].total_cmp(&b.lo[1]));
}

#[test]
fn edge_interiors_cross_with_all_vertices_outside_opposite_bounds() {
    let plate = [[-2., -1., 0.], [2., -1., 0.], [0., 2., 0.]];
    let needle = [[0., 0., -2.], [0., 0., 2.], [0.5, 0., 2.]];
    let hit = crossing(needle, plate).unwrap();
    assert_eq!(hit.fraction, 0.5);
    assert_eq!(hit.point, [0.; 3]);
    assert!(crossing(plate, needle).is_some());
    assert!(crossing(plate, plate).is_none());
    let clear = needle.map(|p| sub(p, [0., 0., -3.]));
    assert!(crossing(clear, plate).is_none());
    // A shortened proxy omits the actual protrusion.
    assert!(crossing([[0., 0., 0.1], needle[1], needle[2]], plate).is_none());
}
