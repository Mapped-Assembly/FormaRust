//! A section can change only when a wall appears, two parallel lines
//! coincide, or three lines meet. Isolate every candidate analytically,
//! then reject roots introduced by eliminating the square roots.
use super::*;
pub(super) type Poly = Vec<f64>;
pub(super) fn product(a: &[f64], b: &[f64]) -> Poly {
    let mut c = vec![0.; a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            c[i + j] += x * y
        }
    }
    c
}
pub(super) fn accumulate(a: &mut Poly, b: &[f64], k: f64) {
    a.resize(a.len().max(b.len()), 0.);
    for (x, y) in a.iter_mut().zip(b) {
        *x += k * y
    }
}
fn eval(p: &Poly, x: f64) -> f64 {
    p.iter().rev().fold(0., |v, a| v * x + a)
}
// Derivative roots partition [-1,1] into monotone intervals, including
// even-multiplicity contacts that a sign-change search alone misses.
fn roots(p: Poly) -> Vec<f64> {
    isolate(p, false)
}
pub(super) fn isolate(mut p: Poly, merge_stationary: bool) -> Vec<f64> {
    let scale = p.iter().map(|a| a.abs()).fold(0., f64::max);
    while p.last().is_some_and(|v| v.abs() <= 1e-14 * scale) {
        p.pop();
    }
    if p.len() < 2 {
        return vec![];
    }
    if p.len() == 2 {
        let x = -p[0] / p[1];
        return if x.abs() <= 1. { vec![x] } else { vec![] };
    }
    let mut breaks = vec![-1.];
    breaks.extend(isolate(
        (1..p.len()).map(|i| i as f64 * p[i]).collect(),
        merge_stationary,
    ));
    breaks.push(1.);
    let mut out = vec![];
    for span in breaks.windows(2) {
        let (mut a, mut b) = (span[0], span[1]);
        let va = eval(&p, a);
        // A rounded repeated root can appear to have a pair of sign changes
        // either side of its stationary point. Keep one event for that point.
        let zero = if merge_stationary {
            128. * f64::EPSILON * scale
        } else {
            scale * 1e-11
        };
        if va.abs() < zero {
            out.push(a)
        }
        let vb = eval(&p, b);
        if merge_stationary && (va.abs() < zero || vb.abs() < zero) {
            continue;
        }
        if va * vb < 0. {
            for _ in 0..58 {
                let mid = (a + b) * 0.5;
                if eval(&p, mid) * va > 0. {
                    a = mid
                } else {
                    b = mid
                }
            }
            out.push((a + b) * 0.5)
        }
    }
    out
}
fn crossings(terms: &[(Line, f64)], extent: f64, out: &mut Vec<f64>) {
    let (mut lo, mut hi) = (-extent, extent);
    let (mut a, mut b) = (0., 0.);
    let mut radicals: Vec<(Root, f64)> = vec![];
    for &(l, k) in terms {
        a += l.base * k;
        b += l.slope * k;
        if let Some(r) = l.root {
            lo = lo.max(r.mid - r.r);
            hi = hi.min(r.mid + r.r);
            if let Some((_, v)) = radicals.iter_mut().find(|(root, _)| *root == r) {
                *v += k
            } else {
                radicals.push((r, k))
            }
        }
    }
    if hi - lo < EPS {
        return;
    }
    radicals.retain(|(_, v)| v.abs() > 1e-13);
    if radicals.is_empty() {
        let t = -a / b;
        if t > lo && t < hi {
            out.push(t)
        }
        return;
    }
    let c = (hi + lo) / 2.;
    let h = (hi - lo) / 2.;
    let linear = vec![a + b * c, b * h];
    let mut p = product(&linear, &linear);
    let squares: Vec<_> = radicals
        .iter()
        .map(|(r, k)| {
            let d = c - r.mid;
            vec![
                k * k * (r.r * r.r - d * d),
                -2. * k * k * h * d,
                -k * k * h * h,
            ]
        })
        .collect();
    // Write L + A + B + C = 0. Square L+A = -(B+C) and
    // eliminate the two remaining products by squaring twice more.
    if squares.len() == 1 {
        accumulate(&mut p, &squares[0], -1.)
    } else if squares.len() == 2 {
        for q in &squares {
            accumulate(&mut p, q, -1.)
        }
        p = product(&p, &p);
        accumulate(&mut p, &product(&squares[0], &squares[1]), -4.);
    } else {
        let u = product(&p, &squares[0]);
        let v = product(&squares[1], &squares[2]);
        accumulate(&mut p, &squares[0], 1.);
        for q in &squares[1..] {
            accumulate(&mut p, q, -1.)
        }
        p = product(&p, &p);
        accumulate(&mut p, &u, -4.);
        accumulate(&mut p, &v, -4.);
        if u.iter().any(|x| x.abs() > 1e-24) {
            p = product(&p, &p);
            accumulate(&mut p, &product(&u, &v), -64.);
        }
    }
    for x in roots(p) {
        let mut t = c + h * x;
        for _ in 0..6 {
            let (mut f, mut df) = (a + b * t, b);
            for &(r, k) in &radicals {
                let w = r.at(t);
                f += k * w;
                df -= k * (t - r.mid) / w;
            }
            if f.abs() < 1e-10 {
                out.push(t);
                break;
            }
            let next = t - f / df;
            if !(lo..hi).contains(&next) || (next - t).abs() > 1e-4 * h {
                break;
            }
            t = next
        }
    }
}
impl Sweep<'_> {
    pub(super) fn events(&self) -> R<Vec<f64>> {
        let mut out = vec![-self.extent, self.extent];
        let det = |a: Line, b: Line| dot(self.y, cross(a.n, b.n));
        for (i, &a) in self.lines.iter().enumerate() {
            if let Some(r) = a.root {
                out.extend([r.mid - r.r, r.mid, r.mid + r.r])
            }
            for (j, &b) in self.lines[..i].iter().enumerate() {
                if det(a, b).abs() < 1e-10 {
                    crossings(&[(a, 1.), (b, -dot(a.n, b.n))], self.extent, &mut out);
                } else {
                    for &c in &self.lines[..j] {
                        if det(b, c).abs().min(det(c, a).abs()) > 1e-10 {
                            crossings(
                                &[(a, det(b, c)), (b, det(c, a)), (c, det(a, b))],
                                self.extent,
                                &mut out,
                            )
                        }
                    }
                }
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < EPS);
        if out.len() > 256 {
            return Err("Spatial Boolean exceeds the station budget".into());
        }
        Ok(out)
    }
}
