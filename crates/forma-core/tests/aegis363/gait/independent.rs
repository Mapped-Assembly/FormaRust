//! Independent interval proof for #363. Keep endpoint projections separate so
//! a common translation cancels. Along any fixed unit direction, if all vertex
//! differences project to at least d at BOTH ends, their chords do so at every
//! common time. Convex combinations cover the entire triangles. Subtract the
//! two chord errors and material radii to cover the physical surfaces.

type Point = [f64; 3];
type Triangle = [Point; 3];
type Groups = [Vec<Triangle>; 18];

const REQUIRED: f64 = 2.;
// Refine loose bounds near the threshold for a more informative report.
// This early exit affects work only. A smaller proven clearance still counts.
const EARLY_EXIT: f64 = 12.;

// Endpoint -> axis -> [minimum, maximum]. Binary heap leaves retain source
// order, with no spatial sorting or assumptions about triangle connectivity.
type Bands = [[[f64; 2]; 3]; 2];

struct Tree<'a> {
    faces: [&'a [Triangle]; 2],
    nodes: Vec<Bands>,
}

impl<'a> Tree<'a> {
    fn new(start: &'a [Triangle], end: &'a [Triangle]) -> Self {
        let n = start.len();
        let mut nodes = vec![[[[0.; 2]; 3]; 2]; 2 * n];
        for (node, (a, b)) in nodes[n..].iter_mut().zip(start.iter().zip(end)) {
            *node = [a, b].map(|[p, q, r]| {
                [0, 1, 2].map(|i| [p[i].min(q[i]).min(r[i]), p[i].max(q[i]).max(r[i])])
            });
        }
        for k in (1..n).rev() {
            nodes[k] = [0, 1].map(|t| {
                [0, 1, 2].map(|i| {
                    let a = nodes[2 * k][t][i];
                    let b = nodes[2 * k + 1][t][i];
                    [a[0].min(b[0]), a[1].max(b[1])]
                })
            });
        }
        Self {
            faces: [start, end],
            nodes,
        }
    }

    fn gap(&self, i: usize, other: &Self, j: usize, pad: f64) -> Result<f64, String> {
        let a = &self.nodes[i];
        let b = &other.nodes[j];
        let mut best = 0.0_f64;
        for k in 0..3 {
            for (p, q) in [(a, b), (b, a)] {
                best = best.max((p[0][k][0] - q[0][k][1]).min(p[1][k][0] - q[1][k][1]));
            }
        }
        if best - pad > EARLY_EXIT {
            return Ok(best - pad);
        }
        let (m, n) = (self.faces[0].len(), other.faces[0].len());
        if i < m && (j >= n || i * n <= j * m) {
            return Ok(self
                .gap(2 * i, other, j, pad)?
                .min(self.gap(2 * i + 1, other, j, pad)?));
        }
        if j < n {
            return Ok(self
                .gap(i, other, 2 * j, pad)?
                .min(self.gap(i, other, 2 * j + 1, pad)?));
        }
        let (u, v) = (i - m, j - n);
        let differences = std::array::from_fn(|k| {
            let p = self.faces[k / 9][u][k / 3 % 3];
            let q = other.faces[k / 9][v][k % 3];
            [0, 1, 2].map(|x| p[x] - q[x])
        });
        let lower = oblique(&differences, pad, best - pad);
        if lower > REQUIRED {
            Ok(lower)
        } else {
            Err(format!("unresolved triangles {u} and {v}"))
        }
    }
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// Search the convex hull of the 2 × 3 × 3 synchronized differences for a
// direction pointing away from zero. Only a fresh support minimum over ALL
// differences can certify a gap. A stalled search leaves the pair unresolved.
fn oblique(points: &[Point; 18], pad: f64, mut lower: f64) -> f64 {
    let mut d = points[0];
    for _ in 0..64 {
        let length = dot(d, d).sqrt();
        if length <= pad + REQUIRED {
            break;
        }
        let mut p = points[0];
        for &q in &points[1..] {
            if dot(d, q) < dot(d, p) {
                p = q;
            }
        }
        lower = lower.max(dot(d, p) / length - pad);
        if lower > EARLY_EXIT {
            break;
        }
        let step = [0, 1, 2].map(|i| p[i] - d[i]);
        let norm2 = dot(step, step);
        if norm2 == 0. {
            break;
        }
        let t = (-dot(d, step) / norm2).clamp(0., 1.);
        d = [0, 1, 2].map(|i| d[i] + t * step[i]);
    }
    lower
}

/// Additional rigid pairs in the assembly cell, including the obstacle.
pub(super) fn rigid_gap(
    a: [&[Triangle]; 2],
    b: [&[Triangle]; 2],
    radii: f64,
) -> Result<f64, String> {
    for pair in [a, b] {
        if pair[0].is_empty()
            || pair[0].len() != pair[1].len()
            || pair
                .into_iter()
                .flatten()
                .flatten()
                .flatten()
                .any(|x| !(-1e6..=1e6).contains(x))
        {
            return Err("invalid rigid shell endpoints".into());
        }
    }
    Tree::new(a[0], a[1]).gap(1, &Tree::new(b[0], b[1]), 1, radii + 1e-7)
}

/// Reuse one independent projection tree per surface over the whole interval.
pub(super) fn verify(a: &Groups, b: &Groups, errors: &[f64; 18]) -> Result<Vec<f64>, String> {
    for k in 0..18 {
        if a[k].is_empty()
            || a[k].len() != b[k].len()
            || !(0.0..=1e6).contains(&errors[k])
            || a[k]
                .iter()
                .chain(&b[k])
                .flatten()
                .flatten()
                .any(|x| !(-1e6..=1e6).contains(x))
        {
            return Err(format!("invalid endpoints or chord error for body {k}"));
        }
    }
    let trees: [Tree; 18] = std::array::from_fn(|k| Tree::new(&a[k], &b[k]));
    super::neighbors::pairs()
        .map(|(u, v)| {
            // Each armor shell is 1 mm thick. Charge the full skin dilation.
            // At the validated 10^6 mm scale, 10^-7 mm covers rounding of the
            // differences, three-term dot products, normalization and padding.
            let radii = if v == 17 {
                0.5 + super::coverage::OUTER
            } else {
                1.
            };
            let pad = errors[u] + errors[v] + radii + 1e-7;
            trees[u]
                .gap(1, &trees[v], 1, pad)
                .map_err(|e| format!("pair {u}/{v}: {e}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planes(x: f64) -> Vec<Triangle> {
        vec![[[x, 0., 0.], [x, 10., 0.], [x, 0., 10.]]]
    }

    #[test]
    fn rejects_a_single_crossing_between_clear_endpoints() {
        let mut a = std::array::from_fn(|i| planes(20. * i as f64));
        a[17].push(planes(-8.)[0]);
        let mut b = a.clone();
        b[17][1] = planes(8.)[0];
        for pose in [&a, &b] {
            verify(pose, pose, &[0.; 18]).unwrap();
        }
        let err = verify(&a, &b, &[0.; 18]).unwrap_err();
        assert!(err.contains("pair 0/17") && err.contains("triangles 0 and 1"));
    }

    #[test]
    fn cancels_common_motion_but_charges_both_errors_and_radii() {
        let frame = |x| {
            std::array::from_fn(|i| {
                planes(
                    x + 5. * i as f64
                        + if i == 17 {
                            super::super::coverage::OUTER
                        } else {
                            0.
                        },
                )
            })
        };
        let (a, b) = (frame(0.), frame(100.));
        let gaps = verify(&a, &b, &[0.5; 18]).unwrap();
        assert!((2.99..=3.).contains(&gaps[0]));
        assert!((3.49..=3.5).contains(&gaps[152]));
        assert!(verify(&a, &b, &[1.; 18]).is_err());
    }
}
