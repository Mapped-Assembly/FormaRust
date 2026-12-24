//! Integrate the oriented flux of (p - center)/3 over the *supports*.
//! The display uses a separate even-odd decomposition of each chart.
use super::*;

impl Support {
    fn uv(&self, p: P, second: bool) -> P {
        let [x, y, _] = self.local(p);
        if self.radius > 0. {
            let z = self.local(p)[2];
            let a = if second {
                -y.abs().atan2(x)
            } else {
                y.abs().atan2(x)
            };
            [self.radius * a, z, 0.]
        } else {
            [x, y, 0.]
        }
    }
    fn lift(&self, x: f64, y: f64) -> R<P> {
        if self.radius > 0. {
            let (s, c) = (x / self.radius).sin_cos();
            Ok(self.world([self.radius * c, self.radius * s, y]))
        } else {
            let z = if self.sheet.is_some() {
                self.height([x, y, 0.])?[2]
            } else {
                0.
            };
            Ok(self.world([x, y, z]))
        }
    }
}
impl Boundary {
    pub(super) fn flux(&self, face: &Panel, center: P) -> R<f64> {
        let s = &self.supports[face.surface];
        let o = s.local(center);
        let mut area = 0.;
        let pivot = if s.sheet.is_some() {
            let [lo, hi] = s.range();
            mul(add(lo, hi), 0.5)
        } else {
            [o[0], o[1], 0.]
        };
        for &(edge, forward) in face.rings.iter().flatten() {
            let net = &self.edges[edge].net;
            let sign = if forward { 1. } else { -1. };
            let at = |p: P| sub(s.local(p), pivot);
            if net.len() == 2 {
                area -= sign * o[2] * cross(at(net[0]), at(net[1]))[2] * 0.5;
                continue;
            }
            for c in net.windows(4).step_by(3) {
                for (t, w) in trace::composite(1) {
                    let (p, v) = trace::cubic(c, t);
                    let q = s.local(p);
                    let d = s.axes.map(|a| dot(a, v));
                    if s.radius > 0. {
                        let r = s.radius;
                        let angular = cross(q, d)[2] / (q[0] * q[0] + q[1] * q[1]);
                        area -= sign
                            * w
                            * (q[2] - o[2])
                            * (r * r - o[0] * q[0] - o[1] * q[1])
                            * angular;
                    } else if s.sheet.is_some() {
                        let ray = sub(q, pivot);
                        let jac = cross(ray, d)[2];
                        if jac.abs() < 1e-14 {
                            continue;
                        }
                        for (r, wr) in trace::composite(2) {
                            let a = add(pivot, mul(ray, r));
                            let [dx, dy, z] = s.height(a)?;
                            area += sign
                                * w
                                * wr
                                * jac
                                * r
                                * (z - o[2] - (a[0] - o[0]) * dx - (a[1] - o[1]) * dy);
                        }
                    } else {
                        area -= sign * w * o[2] * cross(at(p), d)[2] * 0.5;
                    }
                }
            }
        }
        Ok(area / 3.)
    }
    pub(super) fn polygon(&self, side: Side, ring: &Ring, n: usize) -> Vec<P> {
        let mut poly = vec![];
        for &(k, forward) in ring {
            let net = &self.edges[k].net;
            let spans = (net.len() - 1) / 3;
            let count = spans.clamp(1, n);
            for i in 0..count {
                let j = if forward { i } else { count - i };
                let p = if j == count {
                    net[net.len() - 1]
                } else if spans == 0 {
                    net[0]
                } else {
                    let t = (j * spans) as f64 / count as f64;
                    trace::cubic(&net[3 * (t as usize)..], t.fract()).0
                };
                poly.push(self.supports[side.index].uv(p, side.second))
            }
        }
        poly
    }
    pub(in crate::workbench) fn mesh(&self, n: usize, frame: &kernel::Solid) -> R<Mesh> {
        let mut mesh = vec![];
        for f in &self.faces {
            let side = Side {
                index: f.surface,
                up: f.up,
                second: f.second,
            };
            let support = &self.supports[f.surface];
            let mut xs = vec![];
            let mut lines = vec![];
            let mut low = f64::INFINITY;
            let mut high = f64::NEG_INFINITY;
            for ring in &f.rings {
                let poly = self.polygon(side, ring, (n / 2).clamp(6, 24));
                for (&a, &b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
                    xs.push(a[0]);
                    low = low.min(a[1]);
                    high = high.max(a[1]);
                    if (a[0] - b[0]).abs() > 1e-10 {
                        lines.push((a, b))
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            let steps = (n / 3).clamp(4, 16);
            if support.sheet.is_some() || support.radius > 0. {
                let (l, h) = (xs[0], xs[xs.len() - 1]);
                for i in 1..steps {
                    xs.push(l + (h - l) * i as f64 / steps as f64)
                }
                xs.sort_by(f64::total_cmp);
            }
            xs.dedup_by(|a, b| (*a - *b).abs() < 1e-10);
            for w in xs.windows(2) {
                let (x, u) = (w[0], w[1]);
                let mid = (x + u) * 0.5;
                let mut hits = vec![];
                for &(a, b) in &lines {
                    if mid > a[0].min(b[0]) && mid < a[0].max(b[0]) {
                        let y = |t| a[1] + (b[1] - a[1]) * (t - a[0]) / (b[0] - a[0]);
                        hits.push((y(mid), y(x), y(u)));
                    }
                }
                hits.sort_by(|a, b| a.0.total_cmp(&b.0));
                if hits.len() % 2 != 0 {
                    return Err(BAD.into());
                }
                for &[a, b] in hits.as_chunks::<2>().0 {
                    let levels = if support.sheet.is_some() {
                        (((b.0 - a.0) / (high - low) * steps as f64).ceil() as usize)
                            .clamp(1, steps)
                    } else {
                        1
                    };
                    for j in 0..levels {
                        let point = |v, lo: f64, hi: f64, k: usize| -> R<P> {
                            let y = lo + (hi - lo) * k as f64 / levels as f64;
                            Ok(frame.world(support.lift(v, y)?))
                        };
                        let p = point(x, a.1, b.1, j)?;
                        let q = point(u, a.2, b.2, j)?;
                        let r = point(u, a.2, b.2, j + 1)?;
                        let t = point(x, a.1, b.1, j + 1)?;
                        for mut tri in [[p, q, r], [p, r, t]] {
                            if norm(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]))) < 1e-12 {
                                continue;
                            }
                            if !f.up {
                                tri.reverse()
                            }
                            mesh.push(tri.to_vec());
                            if mesh.len() > 20000 {
                                return Err(LIMIT.into());
                            }
                        }
                    }
                }
            }
        }
        Ok(mesh)
    }
}
