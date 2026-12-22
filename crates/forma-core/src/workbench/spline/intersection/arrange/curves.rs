//! Trace a pair in one support's coordinates, split at every other
//! predicate, then classify the four incident sectors in the CSG tree.
use super::*;
use std::f64::consts::TAU;

fn correction(rows: [P; 3], rhs: P) -> R<P> {
    let [x, y, z] = rows;
    let d = dot(x, cross(y, z));
    if d.abs() < 1e-11 {
        return Err(BAD.into());
    }
    Ok(mul(
        add(
            add(mul(cross(y, z), rhs[0]), mul(cross(z, x), rhs[1])),
            mul(cross(x, y), rhs[2]),
        ),
        1. / d,
    ))
}

impl Scene<'_> {
    // Keep the normal section through the seed fixed during correction.
    // At a triple point the third support replaces that section.
    fn project(&self, i: usize, j: usize, k: Option<usize>, seed: P) -> R<P> {
        let mut p = seed;
        let mut section = None;
        for _ in 0..18 {
            let (u, a) = self.supports[i].field(p)?;
            let (v, b) = self.supports[j].field(p)?;
            let (w, c) = if let Some(k) = k {
                self.supports[k].field(p)?
            } else {
                let t = *section.get_or_insert_with(|| cross(a, b));
                (dot(sub(p, seed), t), t)
            };
            if u.abs().max(v.abs()).max(w.abs()) < 2e-11 {
                return Ok(p);
            }
            p = sub(p, correction([a, b, c], [u, v, w])?);
        }
        Err(BAD.into())
    }
    fn inside(&self, sign: &[bool]) -> bool {
        self.expr.test(&|index| {
            let (k, sense) = self.aliases[index];
            sign[k] == sense
        })
    }
    // The oriented edge goes forward on sides[0] and backward on sides[1].
    fn classify(&self, i: usize, j: usize, p: P) -> R<Option<([Side; 2], P)>> {
        let signs = self
            .supports
            .iter()
            .map(|s| s.value(p).map(|v| v < 0.))
            .collect::<R<Vec<_>>>()?;
        let side = |k: usize, up| Side {
            index: k,
            up,
            second: self.seam[k].is_some_and(|s| signs[s]),
        };
        let t = cross(self.supports[i].field(p)?.1, self.supports[j].field(p)?.1);
        let mut test = signs.clone();
        if j >= self.count {
            test[i] = true;
            let up = self.inside(&test);
            test[i] = false;
            if self.inside(&test) == up {
                return Ok(None);
            }
            let mut a = side(i, up);
            a.second = true;
            return Ok(Some((
                [a, Side { second: false, ..a }],
                if up { t } else { mul(t, -1.) },
            )));
        }
        let mut sectors = vec![];
        for a in [false, true] {
            for b in [false, true] {
                test[i] = a;
                test[j] = b;
                if self.inside(&test) {
                    sectors.push((a, b))
                }
            }
        }
        let (u, v, concave) = match sectors.as_slice() {
            [(a, b)] => (*a, *b, false),
            [(a, b), (x, y)] if a != x && b != y => return Err(BAD.into()),
            [_, _, _] => (
                sectors.iter().filter(|(a, _)| *a).count() == 2,
                sectors.iter().filter(|(_, b)| *b).count() == 2,
                true,
            ),
            _ => return Ok(None),
        };
        Ok(Some((
            [side(i, u), side(j, v)],
            if (u == v) ^ concave { t } else { mul(t, -1.) },
        )))
    }
    fn split(&self, i: usize, j: usize, a: P, b: P, out: &mut Vec<Span>) -> R<()> {
        let length = norm(sub(b, a));
        if length < 1e-10 {
            return Ok(());
        }
        let mut pts = vec![(0., a), (1., b)];
        for (k, s) in self.supports.iter().enumerate() {
            if k == i
                || k == j
                || k >= self.count
                    && self.seam[i] != Some(k)
                    && (j >= self.count || self.seam[j] != Some(k))
            {
                continue;
            }
            let (u, v) = (s.value(a)?, s.value(b)?);
            if (u > 0.) == (v > 0.) || u.abs().min(v.abs()) < 1e-10 {
                continue;
            }
            let seed = add(a, mul(sub(b, a), u / (u - v)));
            let q = self.project(i, j, Some(k), seed)?;
            let t = dot(sub(q, a), sub(b, a)) / (length * length);
            if !(-0.02..=1.02).contains(&t) || norm(sub(q, seed)) > length {
                return Err(BAD.into());
            }
            if norm(sub(q, a)).min(norm(sub(q, b))) > 1e-9 {
                pts.push((t.clamp(0., 1.), q))
            }
        }
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        for pair in pts.windows(2) {
            let (a, b) = (pair[0].1, pair[1].1);
            if norm(sub(a, b)) < 1e-9 {
                continue;
            }
            let mid = self.project(i, j, None, mul(add(a, b), 0.5))?;
            if let Some((mut sides, t)) = self.classify(i, j, mid)? {
                if norm(t) < 1e-8 {
                    return Err(BAD.into());
                }
                if dot(sub(b, a), t) < 0. {
                    sides.reverse()
                }
                out.push(Span { a, b, sides });
                if out.len() > 12000 {
                    return Err(LIMIT.into());
                }
            }
        }
        Ok(())
    }

    fn line(&self, i: usize, j: usize, origin: P, d: P, n: usize, out: &mut Vec<Span>) -> R<()> {
        let mid = add(origin, mul(d, dot(sub(self.center, origin), d)));
        if norm(sub(mid, self.center)) > self.radius {
            return Ok(());
        }
        let mut a = sub(mid, mul(d, self.radius));
        for k in 1..=n {
            let b = add(mid, mul(d, self.radius * (2. * k as f64 / n as f64 - 1.)));
            self.split(i, j, a, b, out)?;
            a = b
        }
        Ok(())
    }
    fn pair(&self, i: usize, j: usize, n: usize, out: &mut Vec<Span>) -> R<()> {
        let (a, b) = (&self.supports[i], &self.supports[j]);
        let (z, w) = (a.axes[2], b.axes[2]);
        if a.sheet.is_none() && b.sheet.is_none() && b.radius == 0. {
            let d = cross(z, w);
            if a.radius == 0. {
                if norm(d) < 1e-11 {
                    return Ok(());
                }
                let p = add(
                    a.origin,
                    mul(cross(d, z), dot(w, sub(b.origin, a.origin)) / dot(d, d)),
                );
                return self.line(i, j, p, unit(d), n * 3, out);
            }
            if dot(z, w).abs() < 1e-11 {
                let h = dot(sub(b.origin, a.origin), w);
                if h.abs() >= a.radius - 1e-11 {
                    return Ok(());
                }
                let r = (a.radius * a.radius - h * h).sqrt();
                for h2 in [r, -r] {
                    let p = add(a.origin, add(mul(w, h), mul(d, h2)));
                    self.line(i, j, p, z, n * 3, out)?
                }
                return Ok(());
            }
            let point = |k: usize| {
                let (s, c) = (TAU * (k % n) as f64 / n as f64).sin_cos();
                let p = a.world([a.radius * c, a.radius * s, 0.]);
                add(p, mul(z, dot(w, sub(b.origin, p)) / dot(z, w)))
            };
            for k in 0..n {
                self.split(i, j, point(k), point(k + 1), out)?
            }
            return Ok(());
        }

        // Use a padded local chart so intersections along a patch rim
        // are ordinary transverse crossings of its limiting plane.
        let point = |u: f64, v: f64| -> R<P> {
            if a.sheet.is_some() {
                let [lo, hi] = a.range();
                let mut q = [
                    lo[0] + (hi[0] - lo[0]) * (1.036 * u - 0.017),
                    lo[1] + (hi[1] - lo[1]) * (1.042 * v - 0.023),
                    0.,
                ];
                q[2] = a.height(q)?[2];
                Ok(a.world(q))
            } else {
                let (s, c) = (TAU * (u + 0.0031)).sin_cos();
                Ok(a.world([
                    a.radius * c,
                    a.radius * s,
                    a.local(self.center)[2] + (2. * v - 1.) * self.radius,
                ]))
            }
        };
        let mut xs = (0..=n).map(|i| i as f64 / n as f64).collect::<Vec<_>>();
        let mut ys = xs.clone();
        // Carry sign-definite witnesses for small closed components into
        // chained operations. Both resolutions use the original control nets.
        if let (Some(first), Some(second)) = (&a.sheet, &b.sheet) {
            if a.axes == b.axes && a.origin == b.origin && a.range() == b.range() {
                let [lo, hi] = a.range();
                for p in contact::seeds(first, second)? {
                    let u = ((p[0] - lo[0]) / (hi[0] - lo[0]) + 0.017) / 1.036;
                    let v = ((p[1] - lo[1]) / (hi[1] - lo[1]) + 0.023) / 1.042;
                    for (axis, t) in [(&mut xs, u), (&mut ys, v)] {
                        if axis.iter().all(|q| (*q - t).abs() > 1e-9) {
                            axis.push(t)
                        }
                        if axis.len() > n + 16 {
                            return Err(LIMIT.into());
                        }
                    }
                }
                xs.sort_by(f64::total_cmp);
                ys.sort_by(f64::total_cmp);
            }
        }
        let stride = ys.len();
        let mut grid = Vec::with_capacity(xs.len() * stride);
        for &x in &xs {
            for &y in &ys {
                let p = point(x, y)?;
                grid.push((p, b.value(p)?));
            }
        }
        let mut roots = BTreeMap::new();
        for x in 0..xs.len() - 1 {
            for y in 0..stride - 1 {
                let k = x * stride + y;
                for tri in [[k, k + stride, k + stride + 1], [k, k + stride + 1, k + 1]] {
                    let mut ends = vec![];
                    for h in 0..3 {
                        let (u, v) = (tri[h], tri[(h + 1) % 3]);
                        let ((p, s), (q, t)) = (grid[u], grid[v]);
                        if (s > 0.) == (t > 0.) {
                            continue;
                        }
                        let key = (u.min(v), u.max(v));
                        if let std::collections::btree_map::Entry::Vacant(e) = roots.entry(key) {
                            let seed = add(p, mul(sub(q, p), s / (s - t)));
                            let root = self.project(i, j, None, seed)?;
                            if norm(sub(root, seed)) > norm(sub(q, p)) {
                                return Err(BAD.into());
                            }
                            e.insert(root);
                        }
                        ends.push(roots[&key])
                    }
                    if let [p, q] = ends.as_slice() {
                        self.split(i, j, *p, *q, out)?
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn spans(&self, n: usize) -> R<Vec<Span>> {
        let mut out = vec![];
        let rank = |s: &Support| {
            // A small through bore may fit between all patch stations.
            // Its own angular chart still samples the whole circumference.
            if s.radius > 0. {
                2
            } else {
                usize::from(s.sheet.is_some())
            }
        };
        for i in 0..self.count {
            for j in 0..i {
                if rank(&self.supports[i]) >= rank(&self.supports[j]) {
                    self.pair(i, j, n, &mut out)?
                } else {
                    self.pair(j, i, n, &mut out)?
                }
            }
            if let Some(j) = self.seam[i] {
                self.pair(i, j, n, &mut out)?
            }
        }
        Ok(out)
    }
    pub(super) fn fit(
        &self,
        sides: [Side; 2],
        a: P,
        b: P,
        depth: usize,
        net: &mut Vec<P>,
    ) -> R<()> {
        if depth > 16 || net.len() > 12000 {
            return Err(LIMIT.into());
        }
        let [i, j] = sides.map(|s| s.index);
        let j = if i == j { self.seam[i].ok_or(BAD)? } else { j };
        let sample = |t| self.project(i, j, None, add(a, mul(sub(b, a), t)));
        let (u, v) = (sample(1. / 3.)?, sample(2. / 3.)?);
        let c = [a, trace::control(a, b, u, v), trace::control(b, a, v, u), b];
        for k in 1..12 {
            let t = k as f64 / 12.;
            let p = trace::cubic(&c, t).0;
            if self.supports[i]
                .value(p)?
                .abs()
                .max(self.supports[j].value(p)?.abs())
                > TOL * 0.025
            {
                let m = sample(0.5)?;
                self.fit(sides, a, m, depth + 1, net)?;
                return self.fit(sides, m, b, depth + 1, net);
            }
        }
        net.extend_from_slice(&c[1..]);
        Ok(())
    }
}
