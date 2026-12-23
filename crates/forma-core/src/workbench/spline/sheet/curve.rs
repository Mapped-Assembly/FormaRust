//! Positive rational quadratic trim arcs, in the lifted parameter plane.
use super::*;
pub(super) type U = [f64; 2];
#[derive(Clone, Copy)]
pub(super) struct Arc(pub U, pub Option<P>, pub U);
impl Arc {
    pub fn eval(self, t: f64) -> U {
        let Self(a, h, b) = self;
        let s = 1. - t;
        if let Some([x, y, w]) = h {
            let q = 2. * s * t * w;
            std::array::from_fn(|i| {
                (s * s * a[i] + q * [x, y][i] + t * t * b[i]) / (s * s + q + t * t)
            })
        } else {
            std::array::from_fn(|i| s * a[i] + t * b[i])
        }
    }
    // Solve one coordinate of a rational arc against a knot or ray.
    pub fn roots(self, k: usize, c: f64) -> Vec<f64> {
        let Self(a, h, b) = self;
        let x = a[k] - c;
        let z = b[k] - c;
        let y = h.map_or((x + z) * 0.5, |p| (p[k] - c) * p[2]);
        let aa = x - 2. * y + z;
        let bb = y - x;
        if aa.abs() < 1e-14 {
            return if bb.abs() < 1e-14 {
                vec![]
            } else {
                vec![-x / (2. * bb)]
            };
        }
        let d = bb * bb - aa * x;
        if d < 0. {
            return vec![];
        }
        let q = -bb - d.sqrt().copysign(bb);
        if q == 0. {
            return vec![0.];
        }
        vec![q / aa, x / q]
    }
}
impl Trim {
    pub(super) fn arcs(&self) -> impl Iterator<Item = Arc> + '_ {
        self.points.iter().enumerate().map(|(i, &a)| {
            Arc(
                a,
                self.handles.get(i).copied().flatten(),
                self.points[(i + 1) % self.points.len()],
            )
        })
    }
    // Count transverse ray crossings. At shared endpoints use the open
    // side of each incident segment to count an extremum zero or twice.
    fn contains(&self, q: U) -> bool {
        let mut odd = false;
        for arc in self.arcs() {
            // A point on the rim belongs to the trimmed face.
            for k in 0..2 {
                if arc.roots(k, q[k]).into_iter().any(|t| {
                    let [u, v] = arc.eval(t);
                    (-1e-12..=1. + 1e-12).contains(&t) && (q[0] - u).hypot(q[1] - v) < 1e-10
                }) {
                    return false;
                }
            }
            let mut cuts = vec![0., 1.];
            cuts.extend(
                arc.roots(1, q[1])
                    .into_iter()
                    .filter(|t| *t > 0. && *t < 1.),
            );
            cuts.sort_by(f64::total_cmp);
            for pair in cuts.windows(2) {
                if arc.eval((pair[0] + pair[1]) * 0.5)[1] <= q[1] {
                    continue;
                }
                for &t in pair {
                    let [x, y] = arc.eval(t);
                    if (y - q[1]).abs() < 1e-11 && x > q[0] {
                        odd = !odd;
                    }
                }
            }
        }
        odd
    }
}
impl Surface {
    pub(in crate::workbench) fn wrap(&self, mut q: U) -> U {
        for (x, axis) in q.iter_mut().zip([&self.u, &self.v]) {
            *x = if axis.periodic {
                x.rem_euclid(1.)
            } else {
                x.clamp(0., 1.)
            };
        }
        q
    }
    pub(in crate::workbench) fn cut(&self, q: U) -> bool {
        let copies = |closed| if closed { -1..=1 } else { 0..=0 };
        self.trims.iter().any(|w| {
            copies(self.u.periodic).any(|i| {
                copies(self.v.periodic).any(|j| w.contains([q[0] + i as f64, q[1] + j as f64]))
            })
        })
    }
    pub(in crate::workbench) fn flatten(&self, p: &Patch) -> R<Vec<Trim>> {
        if self.trims.len() > 12 || self.trims.iter().map(|t| t.points.len()).sum::<usize>() > 128 {
            return Err(BUDGET.into());
        }
        let mut count = 0;
        self.trims
            .iter()
            .map(|wire| {
                if wire.points.len() < 3
                    || (!wire.handles.is_empty() && wire.handles.len() != wire.points.len())
                {
                    return Err("Use one optional handle per trim edge".into());
                }
                let mut points = vec![];
                for arc in wire.arcs() {
                    if let Some([u, v, w]) = arc.1 {
                        if !(0.001..=1000.).contains(&w)
                            || [u, v].into_iter().zip([&self.u, &self.v]).any(|(x, axis)| {
                                if axis.periodic {
                                    !(-1.0..2.).contains(&x)
                                } else {
                                    !(0.0..=1.).contains(&x)
                                }
                            })
                        {
                            return Err("Invalid trim control or weight".into());
                        }
                        let [a, b] = arc.0;
                        let [c, d] = arc.2;
                        if (a - c).hypot(b - d) < 1e-10
                            || ((u - a) * (d - b) - (v - b) * (c - a)).abs() < 1e-14
                                && (u - a) * (u - c) + (v - b) * (v - d) > 0.
                        {
                            return Err("Degenerate or reversing trim curve".into());
                        }
                    }
                    let mut work = vec![(0., 1., 0)];
                    while let Some((l, r, depth)) = work.pop() {
                        let a = arc.eval(l);
                        let b = arc.eval(r);
                        if arc.1.is_some() {
                            let pos = |q| {
                                let [u, v] = self.wrap(q);
                                p.jet(u, v)[0]
                            };
                            let chord = Arc(a, None, b);
                            if [0.25, 0.5, 0.75].iter().any(|&f| {
                                let q = arc.eval(l + f * (r - l));
                                let s = chord.eval(f);
                                (s[0] - q[0]).hypot(s[1] - q[1]) > 0.002
                                    || norm(sub(pos(q), pos(s))) > self.tolerance_mm * 0.25
                            }) {
                                if depth >= 14 {
                                    return Err(BUDGET.into());
                                }
                                let mid = (l + r) * 0.5;
                                work.extend([(mid, r, depth + 1), (l, mid, depth + 1)]);
                                continue;
                            }
                        }
                        count += 1;
                        if count > 512 {
                            return Err(BUDGET.into());
                        }
                        points.push(a);
                    }
                }
                Ok(Trim {
                    id: wire.id,
                    points,
                    handles: vec![],
                })
            })
            .collect()
    }
}
