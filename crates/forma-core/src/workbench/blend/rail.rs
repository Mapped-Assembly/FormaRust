//! Blends across ruled spline faces. At a fixed station the flanks are
//! straight and their directions are constant along the rail. Consequently
//! trimming, intersection and an affine section radius are linear operations
//! on the common homogeneous basis, including at interior span boundaries.
use super::*;
use spline::Direction;

const SEAM: usize = RAIL + 4;

#[derive(Clone)]
struct Station {
    weight: f64,
    // Left to right, in increasing transverse coordinate.
    top: Vec<P>,
}
#[derive(Clone)]
pub(super) struct Profile {
    axis: usize,
    spans: Vec<Vec<Station>>,
    // Ordered by the face retained to the left and right of the trim.
    sources: Option<[Id; 2]>,
    // Only unrounded rails can supply the original roofs to a later grid.
    pub(super) grid_input: Option<Box<free::Pair>>,
}
impl Profile {
    fn read_axis(s: &Patch, axis: usize) -> Option<Self> {
        let mut chart = s.clone();
        let (knots, degree, dir) = if axis == 0 {
            (&s.u.knots, s.u.degree, Direction::U)
        } else {
            (&s.v.knots, s.v.degree, Direction::V)
        };
        let mut breaks = knots.clone();
        breaks.dedup();
        for &t in &breaks[1..breaks.len() - 1] {
            let mult = knots.iter().filter(|&&k| k == t).count();
            for _ in mult..degree {
                chart.insert_knot(dir, t).ok()?;
            }
        }
        let net = if axis == 0 {
            chart.net
        } else {
            (0..chart.net[0].len())
                .map(|j| chart.net.iter().map(|row| row[j]).collect())
                .collect()
        };
        let k = 1 - axis;
        let first = net[0][0];
        let last = *net[0].last()?;
        let slope = (last[2] - first[2]) / (last[k] - first[k]);
        let mut rows = vec![];
        for row in net {
            let a = row[0];
            if row.iter().any(|p| {
                p[axis] != a[axis]
                    || p[3] != a[3]
                    || (p[2] - a[2] - slope * (p[k] - a[k])).abs() > 1e-10
            }) {
                return None;
            }
            rows.push(Station {
                weight: a[3],
                top: vec![xyz(a), xyz(*row.last()?)],
            });
        }
        let spans: Vec<_> = rows
            .windows(degree + 1)
            .step_by(degree)
            .map(|r| r.to_vec())
            .collect();
        // A crease along the running direction is not a tangent chain.
        for pair in spans.windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            let u = unit(sub(a[degree].top[0], a[degree - 1].top[0]));
            let v = unit(sub(b[1].top[0], b[0].top[0]));
            if norm(sub(u, v)) > 1e-8 {
                return None;
            }
        }
        Some(Self {
            axis,
            spans,
            sources: None,
            grid_input: None,
        })
    }
    pub fn read(s: &Patch) -> Option<Self> {
        (0..2).find_map(|axis| Self::read_axis(s, axis))
    }
    pub fn cross(a: &Patch, b: &Patch, ia: Id, ib: Id, mode: Mode) -> Option<Self> {
        (0..2).find_map(|axis| {
            let (x, y) = if axis == 0 {
                (&a.u, &b.u)
            } else {
                (&a.v, &b.v)
            };
            if x.degree != y.degree || x.knots != y.knots {
                return None;
            }
            let mut first = Self::read_axis(a, axis)?;
            let second = Self::read_axis(b, axis)?;
            let k = 1 - axis;
            let mut sources = None;
            for (p, q) in first
                .spans
                .iter_mut()
                .flatten()
                .zip(second.spans.iter().flatten())
            {
                if p.weight != q.weight || p.top.iter().zip(&q.top).any(|(m, n)| m[..2] != n[..2]) {
                    return None;
                }
                let lo = p.top[0][2] - q.top[0][2];
                let hi = p.top[1][2] - q.top[1][2];
                if lo * hi >= 0. || lo.abs().min(hi.abs()) <= EPS {
                    return None;
                }
                let left = (lo > 0.) == (mode == Mode::Union);
                let ids = if left { [ia, ib] } else { [ib, ia] };
                if sources.replace(ids).is_some_and(|previous| previous != ids) {
                    return None;
                }
                let seam = add(p.top[0], mul(sub(p.top[1], p.top[0]), lo / (lo - hi)));
                if (seam[k] - p.top[0][k]).min(p.top[1][k] - seam[k]) <= EPS {
                    return None;
                }
                p.top = if left {
                    vec![p.top[0], seam, q.top[1]]
                } else {
                    vec![q.top[0], seam, p.top[1]]
                };
            }
            first.sources = sources;
            Some(first)
        })
    }
    fn index(&self, j: usize) -> usize {
        let n = if self.sources.is_some() { 3 } else { 2 };
        if j == 0 {
            RAIL + 2 * self.axis
        } else if j + 1 == n {
            RAIL + 2 * self.axis + 1
        } else {
            SEAM + self.axis
        }
    }
    pub fn targets(&self, stock: &Solid, picks: &mut Picks) {
        for j in 0..self.spans[0][0].top.len() {
            let id = self.index(j);
            let mut path = vec![];
            for rows in &self.spans {
                let edge = rows.iter().map(|p| pole(p.top[j], p.weight)).collect();
                let count = steps(rows.len());
                for t in usize::from(!path.is_empty())..=count {
                    path.push(stock.world(sample(&edge, t)))
                }
            }
            let key = match self.sources {
                Some([a, b]) if id >= SEAM => format!("seam/{}/{a}/{b}", self.axis),
                Some(ids) => format!("rail/{}/{}/{}", self.axis, id % 2, ids[id % 2]),
                None => format!("rail/{}/{}", self.axis, id % 2),
            };
            picks.push(id, key, &path)
        }
    }
    // One cross section per control station. The intersection of the
    // supporting lines is also the middle pole of the tangent arc.
    fn section(&self, p: &Station, laws: &Laws) -> R<Vec<Rail>> {
        let base = |[x, y, _]: P| [x, y, 0.];
        let mut vertices = vec![base(p.top[0]), base(*p.top.last().unwrap())];
        vertices.extend(p.top.iter().rev());
        let n = vertices.len();
        let (mut enter, mut leave) = (vertices.clone(), vertices.clone());
        let mut arcs = BTreeMap::new();
        let x0 = self.spans[0][0].top[0][self.axis];
        let x1 = self.spans.last().unwrap().last().unwrap().top[0][self.axis];
        let f = (p.top[0][self.axis] - x0) / (x1 - x0);
        for i in 2..n {
            let id = self.index(n - 1 - i);
            let Some(&[r, s]) = laws.get(&id) else {
                continue;
            };
            let at = vertices[i];
            let a = unit(sub(vertices[i - 1], at));
            let b = unit(sub(vertices[(i + 1) % n], at));
            let h = (1. - dot(a, b)) * 0.5;
            if !(1e-6..1. - 1e-12).contains(&h) {
                return Err(format!("Degenerate rail angle at edge {id}"));
            }
            let d = (r + f * (s - r)) * ((1. - h) / h).sqrt();
            enter[i] = add(at, mul(a, d));
            leave[i] = add(at, mul(b, d));
            arcs.insert(
                i,
                vec![pole(enter[i], 1.), pole(at, h.sqrt()), pole(leave[i], 1.)],
            );
        }
        let mut rails = vec![];
        for i in 0..n {
            let j = (i + 1) % n;
            let d = unit(sub(vertices[j], vertices[i]));
            if dot(d, sub(enter[j], leave[i])) <= EPS {
                return Err(format!(
                    "Overlapping trims or wall clearance exhausted at station {}",
                    p.top[0][self.axis]
                ));
            }
            if let Some(arc) = arcs.remove(&i) {
                rails.push(arc)
            }
            rails.push(line(leave[i], enter[j]))
        }
        for q in rails.iter_mut().flatten() {
            q[3] *= p.weight
        }
        Ok(rails)
    }
    pub fn blend(&self, laws: &Laws) -> R<Shell> {
        let mut shell = Shell::default();
        for (i, span) in self.spans.iter().enumerate() {
            let rows = span
                .iter()
                .map(|p| self.section(p, laws))
                .collect::<R<Vec<_>>>()?;
            for j in 0..rows[0].len() {
                let edge = &rows[0][j];
                let tangent = sub(xyz(*edge.last().unwrap()), xyz(edge[0]));
                let outward = mul(
                    cross(tangent, BASIS[self.axis]),
                    if self.axis == 0 { 1. } else { -1. },
                );
                shell.patch(rows.iter().map(|row| row[j].clone()).collect(), outward);
            }
            for (end, side) in [(0, -1.), (rows.len() - 1, 1.)] {
                if (end == 0 && i == 0) || (end > 0 && i + 1 == self.spans.len()) {
                    shell.plane(rows[end].clone(), mul(BASIS[self.axis], side))
                }
            }
        }
        Ok(shell)
    }
}
