//! Isolate trim loops on a grid independent of display resolution. Each
//! crossed edge has one solved point shared by the adjacent triangles.
//! Project interior samples back onto both surfaces before fitting STEP.
use super::*;
pub(super) type Contour = Vec<P>;
type Key = (usize, usize);

impl Trimmed {
    fn root(&self, a: Sample, b: Sample) -> R<Sample> {
        let d = sub(b.p, a.p);
        let (mut lo, mut hi) = (0., 1.);
        let mut t = a.gap() / (a.gap() - b.gap());
        for _ in 0..44 {
            let mut q = self.eval(add(a.p, mul(d, t)))?;
            if q.gap().abs() < 1e-10 {
                if q.diff[0].hypot(q.diff[1]) < 1e-7 {
                    return Err(AMBIGUOUS.into());
                }
                q.diff[2] = 0.;
                return Ok(q);
            }
            if (q.gap() > 0.) == (a.gap() > 0.) {
                lo = t
            } else {
                hi = t
            }
            t -= q.gap() / (d[0] * q.diff[0] + d[1] * q.diff[1]);
            if !(lo < t && t < hi) {
                t = (lo + hi) * 0.5
            }
        }
        Err(AMBIGUOUS.into())
    }

    pub(super) fn grid(&self, n: usize, m: &mut Mesh, trace: bool) -> R<Vec<Contour>> {
        let [lo, _, hi, _] = self.sheets[0].corners();
        let mut samples = vec![];
        let mut boundary = vec![];
        let mut rim = None;
        // Keep the original staggered grid for well-resolved islands.
        // Insert rows and columns together so a new vertex is shared by
        // all incident triangles, including those in the display mesh.
        let axis = |k: usize, bias: f64| {
            (0..=n)
                .map(|i| {
                    let t = (i as f64 + if i == 0 || i == n { 0. } else { bias }) / n as f64;
                    lo[k] + (hi[k] - lo[k]) * t
                })
                .collect::<Vec<_>>()
        };
        let mut xs = axis(0, 0.137);
        let mut ys = axis(1, 0.243);
        let outside = self.eval(lo)?.gap() > 0.;
        for [x, y, _] in contact::seeds(&self.sheets[0], &self.sheets[1])? {
            let i = xs.partition_point(|&a| a < x);
            let j = ys.partition_point(|&b| b < y);
            if i == 0 || j == 0 || i == xs.len() || j == ys.len() {
                return Err(AMBIGUOUS.into());
            }
            let mut visible = false;
            for &a in &xs[i - 1..=i] {
                for &b in &ys[j - 1..=j] {
                    visible |= (self.eval([a, b, 0.])?.gap() > 0.) != outside;
                }
            }
            if !visible {
                if xs.len() > n + 12 || ys.len() > n + 12 {
                    return Err(AMBIGUOUS.into());
                }
                if (x - xs[i - 1]).min(xs[i] - x) > 1e-9 {
                    xs.insert(i, x);
                }
                if (y - ys[j - 1]).min(ys[j] - y) > 1e-9 {
                    ys.insert(j, y);
                }
            }
        }
        let (nx, ny) = (xs.len() - 1, ys.len() - 1);
        let idx = |i, j| i * (ny + 1) + j;
        for (i, &x) in xs.iter().enumerate() {
            for (j, &y) in ys.iter().enumerate() {
                let s = self.eval([x, y, 0.])?;
                if s.gap().abs() < 1e-10 {
                    return Err(AMBIGUOUS.into());
                }
                if (i == 0 || i == nx || j == 0 || j == ny)
                    && *rim.get_or_insert(s.gap() > 0.) != (s.gap() > 0.)
                {
                    return Err(AMBIGUOUS.into());
                }
                samples.push(s)
            }
        }
        let outside = rim.ok_or(AMBIGUOUS)?;
        let mut roots = BTreeMap::<Key, Sample>::new();
        let mut next = BTreeMap::new();
        for i in 0..nx {
            for j in 0..ny {
                let (a, b, c, d) = (idx(i, j), idx(i + 1, j), idx(i + 1, j + 1), idx(i, j + 1));
                for tri in [[a, b, c], [a, c, d]] {
                    let inside = tri.map(|v| (samples[v].gap() > 0.) != outside);
                    let mut parts = [Vec::new(), Vec::new()];
                    let mut ends = [None, None];
                    for k in 0..3 {
                        let l = (k + 1) % 3;
                        let (u, v) = (tri[k], tri[l]);
                        let side = usize::from(inside[k]);
                        parts[side].push(samples[u]);
                        if inside[k] != inside[l] {
                            let key = (u.min(v), u.max(v));
                            if let std::collections::btree_map::Entry::Vacant(e) = roots.entry(key)
                            {
                                e.insert(self.root(samples[u], samples[v])?);
                            }
                            ends[side] = Some(key);
                            for p in &mut parts {
                                p.push(roots[&key])
                            }
                        }
                    }
                    // Inside is on the left of a CCW boundary.
                    if let [Some(entry), Some(exit)] = ends {
                        if next.insert(exit, entry).is_some() {
                            return Err(AMBIGUOUS.into());
                        }
                    }
                    if trace {
                        continue;
                    }
                    for (region, poly) in parts.iter().enumerate() {
                        let disk = region == 1;
                        let mut emit = |sheet: usize, reverse: bool| {
                            for k in 2..poly.len() {
                                let mut f = [0, k - 1, k].map(|i| poly[i].z(sheet));
                                if reverse {
                                    f.reverse()
                                }
                                m.push(f.to_vec());
                            }
                        };
                        match self.outer {
                            Some(_) if self.band => {
                                if !disk {
                                    emit(0, false);
                                    emit(1, true)
                                }
                            }
                            Some(o) => emit(if disk { 1 - o } else { o }, false),
                            None => {
                                if disk {
                                    emit(0, false);
                                    emit(1, true)
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(o) = self.outer.filter(|_| !trace) {
            for i in 0..nx {
                boundary.push(idx(i, 0))
            }
            for j in 0..ny {
                boundary.push(idx(nx, j))
            }
            for i in (1..=nx).rev() {
                boundary.push(idx(i, ny))
            }
            for j in (1..=ny).rev() {
                boundary.push(idx(0, j))
            }
            let mid = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, 0.];
            for i in 0..boundary.len() {
                let [a, b] = [i, (i + 1) % boundary.len()].map(|j| samples[boundary[j]]);
                let base = |s: Sample| {
                    if self.band {
                        s.z(1)
                    } else {
                        [s.p[0], s.p[1], 0.]
                    }
                };
                m.push(vec![base(a), base(b), b.z(o), a.z(o)]);
                if !self.band {
                    m.push(vec![mid, base(b), base(a)])
                }
            }
        }
        let mut rings = vec![];
        while let Some((&start, _)) = next.first_key_value() {
            let mut ring = vec![];
            let mut p = start;
            loop {
                ring.push(roots[&p].p);
                p = next.remove(&p).ok_or(AMBIGUOUS)?;
                if p == start {
                    break;
                }
            }
            let area = ring
                .iter()
                .zip(ring.iter().cycle().skip(1))
                .map(|(&a, &b)| cross(a, b)[2])
                .sum::<f64>();
            if area < EPS || ring.len() < 6 || rings.len() >= 12 {
                return Err(AMBIGUOUS.into());
            }
            rings.push(ring)
        }
        if !trace && rings.len() != self.curves.len() {
            return Err("Unresolved spline loop at this resolution".into());
        }
        Ok(rings)
    }

    fn project(&self, p: P) -> R<P> {
        let mut q = p;
        for _ in 0..12 {
            let s = self.eval(q)?;
            let [x, y, g] = s.diff;
            if x * x + y * y < 1e-14 {
                return Err(AMBIGUOUS.into());
            }
            if g.abs() < 1e-10 {
                return Ok(s.p);
            }
            q = sub(q, mul([x, y, 0.], g / (x * x + y * y)));
        }
        Err(AMBIGUOUS.into())
    }
    pub(super) fn fit(&self, ring: &[P]) -> R<Vec<P>> {
        let mut net = vec![ring[0]];
        for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            self.span(a, b, 0, &mut net)?;
        }
        Ok(net)
    }
    pub(super) fn span(&self, a: P, b: P, depth: u8, out: &mut Vec<P>) -> R<()> {
        if depth > 16 || out.len() > 12000 {
            return Err("Spline trim exceeds refinement budget".into());
        }
        let point = |t| self.project(add(a, mul(sub(b, a), t)));
        let u = point(1. / 3.)?;
        let v = point(2. / 3.)?;
        let c = [a, control(a, b, u, v), control(b, a, v, u), b];
        for i in 1..12 {
            let t = i as f64 / 12.;
            let (p, _) = cubic(&c, t);
            let q = self.eval(p)?;
            let dz = p[2] - q.p[2];
            let slope = q.diff[0].hypot(q.diff[1]);
            if slope < 1e-7 {
                return Err(AMBIGUOUS.into());
            }
            if dz
                .abs()
                .max((dz + q.gap()).abs())
                .max(q.gap().abs() / slope)
                > TOL * 0.1
            {
                let mid = point(0.5)?;
                self.span(a, mid, depth + 1, out)?;
                return self.span(mid, b, depth + 1, out);
            }
        }
        out.extend_from_slice(&c[1..]);
        Ok(())
    }
}

pub(super) fn control(a: P, b: P, u: P, v: P) -> P {
    mul(
        add(sub(mul(u, 18.), mul(v, 9.)), sub(mul(b, 2.), mul(a, 5.))),
        1. / 6.,
    )
}

pub(super) fn cubic(c: &[P], t: f64) -> (P, P) {
    let mix = |a, b| add(mul(a, 1. - t), mul(b, t));
    let (a, b, d) = (mix(c[0], c[1]), mix(c[1], c[2]), mix(c[2], c[3]));
    let (u, v) = (mix(a, b), mix(b, d));
    (mix(u, v), mul(sub(v, u), 3.))
}

// Gauss-Legendre rule on [0,1].
fn gauss() -> impl Iterator<Item = (f64, f64)> {
    [
        (0.1834346424956498, 0.362683783378362),
        (0.525532409916329, 0.3137066458778873),
        (0.7966664774136267, 0.2223810344533745),
        (0.9602898564975363, 0.1012285362903763),
    ]
    .into_iter()
    .flat_map(|(x, w)| [((1. - x) * 0.5, w * 0.5), ((1. + x) * 0.5, w * 0.5)])
}
pub(in crate::workbench) fn composite(n: usize) -> impl Iterator<Item = (f64, f64)> {
    (0..n).flat_map(move |i| gauss().map(move |(a, b)| ((a + i as f64) / n as f64, b / n as f64)))
}
impl Patch {
    pub(in crate::workbench) fn integral(&self) -> f64 {
        let mut volume = 0.;
        for u in self.u.knots.windows(2).filter(|w| w[1] > w[0]) {
            for v in self.v.knots.windows(2).filter(|w| w[1] > w[0]) {
                let (du, dv) = (u[1] - u[0], v[1] - v[0]);
                for (a, wa) in composite(4) {
                    for (b, wb) in composite(4) {
                        let [p, x, y] = self.jet(u[0] + a * du, v[0] + b * dv);
                        volume += wa * wb * du * dv * p[2] * cross(x, y)[2];
                    }
                }
            }
        }
        volume
    }
}
impl Trimmed {
    // Integrate the signed height difference over a fan from an arbitrary
    // point to the actual cubic boundary. Signed Jacobians cancel overlaps
    // for concave loops. No display triangles are involved.
    pub(super) fn integrate(&self) -> R<f64> {
        let mut volume = self.outer.map_or(0., |i| self.sheets[i].integral());
        if self.band {
            volume -= self.sheets[1].integral()
        }
        let sign = if self.outer == Some(0) { -1. } else { 1. };
        for net in &self.curves {
            let center = mul(
                net.iter().copied().fold([0.; 3], add),
                1. / net.len() as f64,
            );
            // An open seam has a long closing chord. Integrate that
            // interval more finely than the short fitted Bezier spans.
            let wall_rule = composite(4).collect::<Vec<_>>();
            for (i, c) in net.windows(4).step_by(3).enumerate() {
                let short = [
                    (0.1127016653792583, 5. / 18.),
                    (0.5, 4. / 9.),
                    (0.8872983346207417, 5. / 18.),
                ];
                let rule = if self.wall.is_some() && 3 * i + 4 == net.len() {
                    &wall_rule[..]
                } else {
                    &short[..]
                };
                for &(t, w) in rule {
                    let (p, v) = cubic(c, t);
                    let d = sub(p, center);
                    let j = cross(d, v)[2];
                    for (r, wr) in composite(
                        if self.sheets.iter().any(|p| {
                            p.u.knots.len() > 2 * (1 + p.u.degree)
                                || p.v.knots.len() > 2 * (1 + p.v.degree)
                        }) {
                            6
                        } else {
                            2
                        },
                    ) {
                        let q = self.eval(add(center, mul(d, r)))?;
                        volume += sign * w * wr * r * j * q.gap();
                    }
                }
            }
        }
        Ok(volume)
    }
}
