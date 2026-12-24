//! Curve/sheet contact in the original curve parameter. Track the foot on
//! the untrimmed support first, then split common arcs at the actual trims.
use super::*;
const EPS_MM: f64 = 1e-9;

#[derive(Clone, Copy)]
struct Foot {
    t: f64,
    q: U,
    gap: f64,
    height: f64,
    slope: f64,
    speed: f64,
}
impl Foot {
    fn parallel(self) -> bool {
        self.slope.abs() <= 1e-8 * self.speed
    }
    fn common(self) -> bool {
        self.gap <= EPS_MM && self.parallel()
    }
}

struct Search<'a> {
    sheet: &'a Surface,
    p: &'a Patch,
    c: &'a Path,
    grid: Vec<(U, P)>,
    budget: usize,
}
impl Search<'_> {
    fn spend(&mut self) -> R<()> {
        self.budget = self
            .budget
            .checked_sub(1)
            .ok_or("Curve intersection search budget exceeded")?;
        Ok(())
    }
    fn foot(&mut self, t: f64, start: U) -> R<Foot> {
        let (x, v) = self.c.jet(t);
        let mut q = start;
        for _ in 0..24 {
            self.spend()?;
            let [y, a, b] = self.p.jet(q[0], q[1]);
            let r = sub(x, y);
            let n = cross(a, b);
            let d = dot(n, n);
            if d < 1e-26 {
                return Err("Singular surface in contact search".into());
            }
            let du = dot(cross(r, b), n) / d;
            let dv = dot(cross(a, r), n) / d;
            let next = self.sheet.wrap([q[0] + du, q[1] + dv]);
            if next == q {
                break;
            }
            q = next;
            if du.hypot(dv) < 1e-14 {
                break;
            }
        }
        let [y, a, b] = self.p.jet(q[0], q[1]);
        let n = unit(cross(a, b));
        let r = sub(x, y);
        Ok(Foot {
            t,
            q,
            gap: norm(r),
            height: dot(n, r),
            slope: dot(n, v),
            speed: norm(v),
        })
    }
    fn sample(&mut self, t: f64, start: U) -> R<Foot> {
        let x = self.c.jet(t).0;
        let nearest = self
            .grid
            .iter()
            .min_by(|(_, y), (_, z)| {
                let d = |p| dot(sub(x, p), sub(x, p));
                d(*y).total_cmp(&d(*z))
            })
            .unwrap()
            .0;
        let a = self.foot(t, start)?;
        if a.gap < EPS_MM || start == nearest {
            return Ok(a);
        }
        let b = self.foot(t, nearest)?;
        Ok(if b.gap < a.gap { b } else { a })
    }
    fn bisect(&mut self, mut a: Foot, mut b: Foot, value: fn(Foot) -> f64) -> R<Foot> {
        for _ in 0..54 {
            let t = (a.t + b.t) * 0.5;
            if t == a.t || t == b.t {
                break;
            }
            let mid = self.foot(t, a.q)?;
            if value(mid) == 0. {
                return Ok(mid);
            }
            if value(mid).is_sign_positive() == value(a).is_sign_positive() {
                a = mid
            } else {
                b = mid
            }
        }
        Ok(if value(a).abs() < value(b).abs() {
            a
        } else {
            b
        })
    }
    // Refine crossings of the projected path and each trim arc. This
    // catches holes narrower than a sample interval, including lifted UVs.
    fn trim_splits(&mut self, a: Foot, b: Foot) -> R<Vec<f64>> {
        let mut cuts = vec![a.t, b.t];
        let periodic = [self.sheet.u.periodic, self.sheet.v.periodic];
        let delta = |q: U, r: U| -> U {
            std::array::from_fn(|i| {
                let x = q[i] - r[i];
                if periodic[i] {
                    x - x.round()
                } else {
                    x
                }
            })
        };
        let [dx, dy] = delta(b.q, a.q);
        if dx.hypot(dy) < 1e-14 {
            return Ok(cuts);
        }
        for wire in &self.sheet.trims {
            for arc in wire.arcs() {
                let copies = |k: usize| if periodic[k] { -1..=1 } else { 0..=0 };
                for i in copies(0) {
                    for j in copies(1) {
                        let origin = [a.q[0] + i as f64, a.q[1] + j as f64];
                        let side = |u: f64, v: f64| dx * (v - origin[1]) - dy * (u - origin[0]);
                        let projected = Arc(
                            [side(arc.0[0], arc.0[1]), 0.],
                            arc.1.map(|[u, v, w]| [side(u, v), 0., w]),
                            [side(arc.2[0], arc.2[1]), 0.],
                        );
                        for mut s in projected.roots(0, 0.) {
                            if !(-1e-6..=1.000001).contains(&s) {
                                continue;
                            }
                            let uv = arc.eval(s);
                            let fraction = ((uv[0] - origin[0]) * dx + (uv[1] - origin[1]) * dy)
                                / (dx * dx + dy * dy);
                            if !(-0.1..=1.1).contains(&fraction) {
                                continue;
                            }
                            let mut t = a.t + (b.t - a.t) * fraction.clamp(0., 1.);
                            for _ in 0..14 {
                                self.spend()?;
                                let q = self.sheet.wrap(arc.eval(s));
                                let [x, u, v] = self.p.jet(q[0], q[1]);
                                let (y, d) = self.c.jet(t);
                                let r = sub(x, y);
                                if norm(r) < 1e-11 {
                                    cuts.push(t);
                                    break;
                                }
                                let l = arc.eval(s - 1e-6);
                                let h = arc.eval(s + 1e-6);
                                let e = mul(add(mul(u, h[0] - l[0]), mul(v, h[1] - l[1])), 5e5);
                                let n = cross(d, e);
                                let den = dot(n, n);
                                if den < 1e-25 {
                                    break;
                                }
                                t += dot(cross(r, e), n) / den;
                                s += dot(cross(r, d), n) / den;
                                if !(a.t..=b.t).contains(&t) || !(0.0..=1.).contains(&s) {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
        Ok(cuts)
    }
    fn covered(&mut self, a: Foot, b: Foot, intervals: &mut Vec<(Foot, Foot)>) -> R<()> {
        let cuts = self.trim_splits(a, b)?;
        for span in cuts.windows(2) {
            let (l, r) = (span[0], span[1]);
            let mid = self.foot((l + r) * 0.5, a.q)?;
            if !mid.common() || self.sheet.cut(mid.q) {
                continue;
            }
            let left = self.foot(l, mid.q)?;
            let right = self.foot(r, mid.q)?;
            if left.gap > EPS_MM || right.gap > EPS_MM {
                continue;
            }
            if let Some(last) = intervals.last_mut() {
                if last.1.t == l {
                    last.1 = right;
                    continue;
                }
            }
            intervals.push((left, right));
        }
        Ok(())
    }
    fn boundary(&mut self, mut inside: Foot, mut outside: Foot) -> R<Foot> {
        for _ in 0..52 {
            let t = (inside.t + outside.t) * 0.5;
            if t == inside.t || t == outside.t {
                break;
            }
            let f = self.foot(t, inside.q)?;
            if f.gap < 1e-11 && f.parallel() {
                inside = f
            } else {
                outside = f
            }
        }
        Ok(inside)
    }
}
impl Surface {
    pub(super) fn intersect(&self, p: &Patch, c: &Path) -> R<Value> {
        let grid = seeds(p)
            .into_iter()
            .map(|q| (q, p.jet(q[0], q[1])[0]))
            .collect::<Vec<_>>();
        let mut search = Search {
            sheet: self,
            p,
            c,
            grid,
            budget: 450_000,
        };
        let mut isolated = vec![];
        let mut intervals = vec![];
        let [lo, hi] = c.domain();
        let eps_t = (hi - lo) * 1e-8;
        for span in c.breaks().windows(2) {
            let (left, right) = (span[0], span[1]);
            let mut a = search.sample(left, [0.5, 0.5])?;
            let steps = 48;
            for i in 1..=steps {
                let t = if i == steps {
                    right
                } else {
                    left + (right - left) * i as f64 / steps as f64
                };
                let b = search.sample(t, a.q)?;
                if a.gap < EPS_MM {
                    isolated.push(a)
                }
                if i == steps && b.gap < EPS_MM {
                    isolated.push(b)
                }
                // A single parallel sample may be an isolated tangent.
                // Only search for a partial interval at a support boundary.
                let at_edge = |f: Foot| {
                    (!self.u.periodic && (f.q[0] == 0. || f.q[0] == 1.))
                        || (!self.v.periodic && (f.q[1] == 0. || f.q[1] == 1.))
                };
                if (a.common() && b.common())
                    || (a.common() && at_edge(b) && b.parallel())
                    || (b.common() && at_edge(a) && a.parallel())
                {
                    let first = if a.common() {
                        a
                    } else {
                        search.boundary(b, a)?
                    };
                    let last = if b.common() {
                        b
                    } else {
                        search.boundary(a, b)?
                    };
                    if last.t - first.t > eps_t
                        && search.foot((first.t + last.t) * 0.5, first.q)?.common()
                    {
                        search.covered(first, last, &mut intervals)?;
                    }
                }
                if a.slope * b.slope < 0. {
                    let stationary = search.bisect(a, b, |x| x.slope)?;
                    if stationary.gap < EPS_MM && stationary.parallel() {
                        isolated.push(stationary)
                    }
                    // Two close roots can bracket one extremum within a cell.
                    for (l, r) in [(a, stationary), (stationary, b)] {
                        if l.height * r.height < 0. {
                            isolated.push(search.bisect(l, r, |x| x.height)?)
                        }
                    }
                } else if a.height * b.height < 0. {
                    isolated.push(search.bisect(a, b, |x| x.height)?)
                }
                a = b;
            }
        }
        // Also solve in (u,v,t) from independent chart seeds so that
        // transverse hits on a second fold survive nearest-foot tracking.
        let mut starts = c.breaks();
        starts.extend((0..=8).map(|i| lo + (hi - lo) * i as f64 / 8.));
        for (q0, _) in search.grid.clone() {
            for &t0 in &starts {
                let (mut q, mut t) = (q0, t0);
                for _ in 0..32 {
                    search.spend()?;
                    let [x, a, b] = p.jet(q[0], q[1]);
                    let (y, v) = c.jet(t);
                    let r = sub(y, x);
                    let n = cross(a, b);
                    let det = dot(n, v);
                    let angle = det.abs() / (norm(n) * norm(v)).max(1e-30);
                    if angle < 1e-7 {
                        break;
                    }
                    if norm(r) < 1e-11 {
                        isolated.push(Foot {
                            t,
                            q,
                            gap: norm(r),
                            height: dot(unit(n), r),
                            slope: dot(unit(n), v),
                            speed: norm(v),
                        });
                        break;
                    }
                    let next = self.wrap([
                        q[0] + dot(cross(r, b), v) / det,
                        q[1] + dot(cross(a, r), v) / det,
                    ]);
                    let s = (t - dot(n, r) / det).clamp(lo, hi);
                    if next == q && t == s {
                        break;
                    }
                    q = next;
                    t = s;
                }
            }
        }
        isolated.retain(|x| {
            x.gap <= EPS_MM
                && !self.cut(x.q)
                && !intervals
                    .iter()
                    .any(|(a, b)| x.t >= a.t - eps_t && x.t <= b.t + eps_t)
        });
        isolated.sort_by(|a, b| a.t.total_cmp(&b.t));
        let mut events = vec![];
        // At a double root residual convergence precedes parameter
        // convergence. Prefer the stationary solution over Newton copies.
        let tangent: Vec<_> = isolated
            .iter()
            .filter(|f| f.parallel())
            .map(|f| f.t)
            .collect();
        let mut previous = None;
        for f in isolated {
            if !f.parallel() && tangent.iter().any(|t| (t - f.t).abs() < 1e-5 * (hi - lo)) {
                continue;
            }
            if previous.is_some_and(|x: f64| (x - f.t).abs() <= eps_t) {
                continue;
            }
            previous = Some(f.t);
            let mut v = frame(p, f.q);
            v["t"] = json!(f.t);
            v["kind"] = json!(if f.parallel() { "tangent" } else { "crossing" });
            events.push((f.t, v));
        }
        for (a, b) in intervals {
            events.push((a.t,json!({"kind":"coincident","range":[a.t,b.t],"start":frame(p,a.q),"end":frame(p,b.q)})));
        }
        if events.len() > 256 {
            return Err("Too many curve contacts".into());
        }
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(Value::Array(events.into_iter().map(|(_, v)| v).collect()))
    }
}
