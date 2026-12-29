//! Deterministic broad phase for one motion interval. A leaf encloses the
//! entire moving triangle. Only a strict separating axis can prune a pair.

use crate::non_penetration::Triangle;

#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds {
    lo: [f64; 3],
    hi: [f64; 3],
}

impl Bounds {
    /// Every point of the linearly interpolated triangle lies in the convex
    /// hull of the six endpoints. The caller bounds departures from those
    /// chords over the entire interval, including any geometric uncertainty.
    pub(super) fn swept(start: Triangle, end: Triangle, padding_mm: f64) -> Self {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        if !padding_mm.is_finite()
            || padding_mm < 0.
            || start.iter().chain(&end).flatten().any(|v| !v.is_finite())
        {
            // Propagate invalid bounds to the root. Min and max would
            // silently discard a NaN and could certify separation.
            return Self {
                lo: [f64::NEG_INFINITY; 3],
                hi: [f64::INFINITY; 3],
            };
        }
        for point in start.into_iter().chain(end) {
            for i in 0..3 {
                lo[i] = lo[i].min(point[i]);
                hi[i] = hi[i].max(point[i]);
            }
        }
        Self {
            lo: lo.map(|x| (x - padding_mm).next_down()),
            hi: hi.map(|x| (x + padding_mm).next_up()),
        }
    }

    pub(super) fn union(self, other: Self) -> Self {
        Self {
            lo: [0, 1, 2].map(|i| self.lo[i].min(other.lo[i])),
            hi: [0, 1, 2].map(|i| self.hi[i].max(other.hi[i])),
        }
    }

    fn finite(self) -> bool {
        self.lo.into_iter().chain(self.hi).all(f64::is_finite)
    }

    fn separated(self, other: Self, margin: f64) -> bool {
        (0..3).any(|i| self.lo[i] - other.hi[i] > margin || other.lo[i] - self.hi[i] > margin)
    }
}

#[derive(Debug)]
enum Kind {
    Face(usize),
    Children(usize, usize),
}

#[derive(Debug)]
struct Node {
    bounds: Bounds,
    kind: Kind,
}

/// Flat postorder tree. Each leaf retains the input face index.
#[derive(Debug)]
pub(super) struct Bvh {
    nodes: Vec<Node>,
}

impl Bvh {
    /// Build a balanced tree by splitting the longest extent at the median.
    pub(super) fn build(bounds: Vec<Bounds>) -> Self {
        assert!(!bounds.is_empty());
        let mut nodes = Vec::with_capacity(2 * bounds.len() - 1);
        let mut ids: Vec<_> = (0..bounds.len()).collect();
        Self::insert(&mut nodes, &bounds, &mut ids);
        Self { nodes }
    }

    fn insert(nodes: &mut Vec<Node>, faces: &[Bounds], ids: &mut [usize]) -> usize {
        let bounds = ids.iter().map(|&i| faces[i]).reduce(Bounds::union).unwrap();
        let kind = if ids.len() == 1 {
            Kind::Face(ids[0])
        } else {
            let span = |axis: usize| bounds.hi[axis] - bounds.lo[axis];
            let axis = (0..3).max_by(|&i, &j| span(i).total_cmp(&span(j))).unwrap();
            let key = |id: usize| faces[id].lo[axis] + faces[id].hi[axis];
            let mid = ids.len() / 2;
            // A total key also fixes membership when many centroids coincide.
            ids.select_nth_unstable_by(mid, |&i, &j| key(i).total_cmp(&key(j)).then(i.cmp(&j)));
            let (left, right) = ids.split_at_mut(mid);
            Kind::Children(
                Self::insert(nodes, faces, left),
                Self::insert(nodes, faces, right),
            )
        };
        nodes.push(Node { bounds, kind });
        nodes.len() - 1
    }

    /// Return all possible face pairs in input order. Charge each visited node
    /// pair and emitted candidate to shared budgets. Never return a partial list.
    pub(super) fn candidates(
        &self,
        other: &Self,
        margin: f64,
        remaining_visits: &mut usize,
        remaining_pairs: &mut usize,
    ) -> Option<Vec<(usize, usize)>> {
        let roots = (self.nodes.len() - 1, other.nodes.len() - 1);
        if !self.nodes[roots.0].bounds.finite()
            || !other.nodes[roots.1].bounds.finite()
            || !margin.is_finite()
            || margin < 0.
        {
            return None;
        }
        let margin = margin.next_up();
        let mut stack = vec![roots];
        let mut pairs = Vec::new();
        while let Some((i, j)) = stack.pop() {
            *remaining_visits = remaining_visits.checked_sub(1)?;
            let a = &self.nodes[i];
            let b = &other.nodes[j];
            if a.bounds.separated(b.bounds, margin) {
                continue;
            }
            use Kind::{Children, Face};
            match (&a.kind, &b.kind) {
                (Face(x), Face(y)) => {
                    *remaining_pairs = remaining_pairs.checked_sub(1)?;
                    pairs.push((*x, *y));
                }
                (Children(l, r), Face(_)) => stack.extend([(*r, j), (*l, j)]),
                (Face(_), Children(l, r)) => stack.extend([(i, *r), (i, *l)]),
                (Children(l, r), Children(s, t)) => {
                    stack.extend([(*r, *t), (*r, *s), (*l, *t), (*l, *s)]);
                }
            }
        }
        pairs.sort_unstable();
        Some(pairs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(x: f64, y: f64, z: f64) -> Triangle {
        [[x, y, z], [x + 1., y, z], [x, y + 1., z]]
    }

    #[test]
    fn swept_hull_keeps_between_sample_crossings_and_boundary_contacts() {
        let sweep = Bounds::swept(face(-20., 0., 0.), face(20., 0., 0.), 0.5);
        let fixed = |z| {
            let tri = face(0., 0., z);
            Bounds::swept(tri, tri, 0.25)
        };
        let a = Bvh::build(vec![sweep]);
        let b = Bvh::build(vec![fixed(0.), fixed(0.75), fixed(2.75), fixed(2.875)]);
        assert_eq!(
            a.candidates(&b, 0., &mut 20, &mut 4),
            Some(vec![(0, 0), (0, 1)])
        );
        assert_eq!(
            b.candidates(&a, 2., &mut 20, &mut 4),
            Some(vec![(0, 0), (1, 0), (2, 0)])
        );
    }

    #[test]
    fn tree_matches_all_pairs_on_independently_moving_faces() {
        let generate = |n: usize| {
            (0..n)
                .map(|i| {
                    let x = (i * 13 % 47) as f64;
                    let y = (i * 7 % 23) as f64;
                    let z = (i * 5 % 11) as f64;
                    [
                        face(x, y, z),
                        face(x - (i % 5) as f64, y + (i % 4) as f64, z + 1.),
                    ]
                })
                .collect::<Vec<_>>()
        };
        let mut a = generate(73);
        let b = generate(89);
        a.reverse();
        let build = |data: &[[Triangle; 2]], pad| {
            Bvh::build(
                data.iter()
                    .map(|&[p, q]| Bounds::swept(p, q, pad))
                    .collect(),
            )
        };
        let mut expected = Vec::new();
        for (i, p) in a.iter().enumerate() {
            for (j, q) in b.iter().enumerate() {
                // Brute force with dyadic data. The total allowance is
                // 0.5 mm padding on A, 0.25 on B and a 1.25 mm pair gap.
                let overlap = (0..3).all(|axis| {
                    let range = |t: &[Triangle; 2]| {
                        t.iter()
                            .flatten()
                            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                                (lo.min(v[axis]), hi.max(v[axis]))
                            })
                    };
                    let (lo_a, hi_a) = range(p);
                    let (lo_b, hi_b) = range(q);
                    lo_a <= hi_b + 2. && lo_b <= hi_a + 2.
                });
                if overlap {
                    expected.push((i, j));
                }
            }
        }
        assert!(!expected.is_empty());
        let actual = build(&a, 0.5).candidates(&build(&b, 0.25), 1.25, &mut 30_000, &mut 10_000);
        assert_eq!(actual.unwrap(), expected);
    }

    #[test]
    fn distant_grids_cost_one_visit_and_aligned_grids_scale_with_faces() {
        let grid = |z| {
            Bvh::build(
                (0..4096)
                    .map(|i| {
                        let tri = face((i % 64) as f64 * 5., (i / 64) as f64 * 5., z);
                        Bounds::swept(tri, tri, 0.)
                    })
                    .collect(),
            )
        };
        let a = grid(0.);
        let mut visits = 1;
        assert_eq!(
            a.candidates(&grid(5.), 2., &mut visits, &mut 0),
            Some(vec![])
        );
        assert_eq!(visits, 0);
        // The balanced hierarchy visits the root plus four child pairs
        // per non-leaf along the matching paths.
        let mut pairs = 4096;
        let mut visits = 1 + 4 * (pairs - 1);
        let actual = a
            .candidates(&grid(2.), 2., &mut visits, &mut pairs)
            .unwrap();
        assert_eq!(visits, 0);
        assert_eq!(actual, (0..4096).map(|i| (i, i)).collect::<Vec<_>>());
        assert_eq!(pairs, 0);
    }

    #[test]
    fn tied_centres_exhaustion_and_invalid_bounds_never_yield_partial_evidence() {
        let t = face(0., 0., 0.);
        let a = Bvh::build(vec![Bounds::swept(t, t, 0.); 2]);
        let mut pairs = 3;
        assert_eq!(a.candidates(&a, 0., &mut 5, &mut pairs), None);
        assert_eq!(pairs, 0);
        let mut visits = 4;
        assert_eq!(a.candidates(&a, 0., &mut visits, &mut 4), None);
        assert_eq!(visits, 0);
        assert_eq!(
            a.candidates(&a, 0., &mut 5, &mut 4),
            Some(vec![(0, 0), (0, 1), (1, 0), (1, 1)])
        );
        let invalid = Bvh::build(vec![Bounds::swept(t, t, f64::NAN)]);
        assert_eq!(a.candidates(&invalid, 0., &mut 50, &mut 4), None);
    }
}
