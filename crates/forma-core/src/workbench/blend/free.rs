//! Section fillets between independently parameterized NURBS graphs.
//! Solve the intersection of the signed normal offsets in transverse
//! planes. Support parallel open trims and star-shaped closed contours.
use super::*;
mod fork;
mod grid;
mod islands;
const BAD: &str = "Trim splits, becomes tangent or leaves the support";
#[derive(Clone, Copy, Debug)]
enum Sweep {
    Linear(usize),
    Radial,
}
#[derive(Clone)]
pub(super) struct Pair {
    linked: Option<Box<fork::Linked>>,
    fork: Option<Box<fork::Fork>>,
    grid: Option<grid::Grid>,
    fans: Vec<islands::Fan>,
    faces: Vec<Patch>,
    owners: Vec<usize>,
    ids: Vec<Id>,
    lo: P,
    hi: P,
    sign: f64,
    sweep: Sweep,
    paths: Vec<Vec<P>>,
}
struct Ray<'a> {
    pair: &'a Pair,
    first_pick: usize,
    start: P,
    dir: P,
    len: f64,
}
impl Pair {
    pub fn read(a: &Body, b: &Body, mode: Mode) -> Option<(Self, Solid)> {
        if let Some(result) = Self::grid(a, b, mode) {
            return Some(result);
        }
        if let Some(result) = Self::extend(a, b, mode).or_else(|| Self::extend(b, a, mode)) {
            return Some(result);
        }
        let (Skin::Roof(x), s) = a.patch.as_ref()? else {
            return None;
        };
        let (Skin::Roof(y), t) = b.patch.as_ref()? else {
            return None;
        };
        if mode == Mode::Cut || s.axes != t.axes || s.origin != t.origin {
            return None;
        }
        let (mut lo, mut hi) = (x.at(0., 0.), x.at(1., 1.));
        if lo[..2] != y.at(0., 0.)[..2] || hi[..2] != y.at(1., 1.)[..2] {
            return None;
        }
        lo[2] = 0.;
        hi[2] = 0.;
        let sign = if mode == Mode::Union { 1. } else { -1. };
        let mut p = Self {
            fans: vec![],
            linked: None,
            fork: None,
            grid: None,
            faces: vec![x.clone(), y.clone()],
            owners: vec![],
            ids: vec![a.id, b.id],
            sweep: Sweep::Radial,
            lo,
            hi,
            sign,
            paths: vec![],
        };
        for sweep in [Sweep::Linear(0), Sweep::Linear(1), Sweep::Radial] {
            p.sweep = sweep;
            let seed = p.ray(0.).start;
            if (p.faces[0].height(seed).ok()?[2] - p.faces[1].height(seed).ok()?[2]) * sign < 0. {
                p.faces.swap(0, 1);
                p.ids.swap(0, 1)
            }
            if p.trace().is_ok() {
                return Some((p, s.clone()));
            }
        }
        p.islands().ok()?;
        Some((p, s.clone()))
    }
    // A later Boolean can expose more than two of the original graphs.
    // Keep their equations and provenance, never the previous preview mesh.
    fn extend(parent: &Body, next: &Body, mode: Mode) -> Option<(Self, Solid)> {
        let SupportSet {
            body: Source::Free(old),
            frame,
        } = parent.support.as_ref()?
        else {
            return None;
        };
        let (Skin::Roof(face), other) = next.patch.as_ref()? else {
            return None;
        };
        if frame.origin != other.origin
            || old.grid.is_some()
            || !old.fans.is_empty()
            || frame.axes != other.axes
            || mode == Mode::Cut
            || (old.sign > 0.) != (mode == Mode::Union)
            || old.faces.len() >= if old.linked.is_some() { 10 } else { 5 }
            || old.lo[..2] != face.at(0., 0.)[..2]
            || old.hi[..2] != face.at(1., 1.)[..2]
        {
            return None;
        }
        let mut p = old.as_ref().clone();
        p.faces.push(face.clone());
        p.ids.push(next.id);
        if p.fork.take().is_some() || p.linked.take().is_some() {
            p.linked = Some(Box::new(fork::Linked::read(&p)?));
            return Some((p, frame.clone()));
        }
        for sweep in [Sweep::Linear(0), Sweep::Linear(1), Sweep::Radial] {
            p.sweep = sweep;
            p.paths.clear();
            p.owners.clear();
            if p.trace().is_ok() {
                return Some((p, frame.clone()));
            }
        }
        if let Some(fork) = fork::Fork::read(&p) {
            p.fork = Some(Box::new(fork));
        } else {
            p.linked = Some(Box::new(fork::Linked::read(&p)?));
        }
        Some((p, frame.clone()))
    }
    fn ray(&self, t: f64) -> Ray<'_> {
        let mut start = self.lo;
        let size = sub(self.hi, self.lo);
        let (dir, len) = match self.sweep {
            Sweep::Linear(i) => {
                start[i] += t * size[i];
                (BASIS[1 - i], size[1 - i])
            }
            Sweep::Radial => {
                start = mul(add(self.lo, self.hi), 0.5);
                let u = 4. * t;
                let d = match u as usize {
                    0 => [u - 0.5, -0.5],
                    1 => [0.5, u - 1.5],
                    2 => [2.5 - u, 0.5],
                    _ => [-0.5, 3.5 - u],
                };
                let v = [d[0] * size[0], d[1] * size[1], 0.];
                (unit(v), norm(v))
            }
        };
        Ray {
            pair: self,
            first_pick: FREE,
            start,
            dir,
            len,
        }
    }
    fn trace(&mut self) -> R<()> {
        let steps = match self.sweep {
            Sweep::Linear(_) => 32,
            Sweep::Radial => 96,
        };
        for i in 0..=steps {
            let ray = self.ray(i as f64 / steps as f64);
            let (owners, cuts) = ray.intervals()?;
            let points = cuts
                .into_iter()
                .enumerate()
                .map(|(k, y)| ray.jet(owners[k], y).map(|p| p.0))
                .collect::<R<Vec<_>>>()?;
            if i == 0 {
                self.paths = vec![vec![]; points.len()];
                self.owners = owners;
            } else if self.owners != owners {
                return Err(BAD.into());
            }
            if points.len() != self.paths.len() {
                return Err(BAD.into());
            }
            for (path, p) in self.paths.iter_mut().zip(points) {
                path.push(p)
            }
        }
        Ok(())
    }
    pub fn targets(&self, s: &Solid, picks: &mut Picks) {
        if let Some(linked) = &self.linked {
            return linked.targets(self, s, picks);
        }
        if let Some(fork) = &self.fork {
            return fork.targets(self, s, picks);
        }
        if let Some(grid) = &self.grid {
            return grid.targets(self, s, picks);
        }
        for (i, path) in self.paths.iter().enumerate() {
            let role = match self.sweep {
                Sweep::Linear(k) if self.paths.len() == 1 => k.to_string(),
                Sweep::Linear(k) => format!("split-{k}-{}-{i}", self.paths.len()),
                Sweep::Radial if self.fans.len() > 1 => {
                    format!("islands-{}-{}-{i}", self.fans[0].axis, self.fans.len())
                }
                Sweep::Radial => format!("loop-{}-{i}", self.paths.len()),
            };
            let pts = path.iter().map(|&p| s.world(p)).collect::<Vec<_>>();
            let old = if self.faces.len() == 2 {
                [self.ids[0], self.ids[1]]
            } else {
                [self.ids[self.owners[i]], self.ids[self.owners[i + 1]]]
            };
            let legacy = format!("free/{role}/{}/{}", old[0], old[1]);
            if !self.fans.is_empty() {
                // Detached islands use geometric fan order, not ray intervals.
                picks.push(FREE + i, legacy, &pts);
                continue;
            }
            // Count both orientations of this support pair. An unrelated
            // seam may appear before it, but a split of this pair must fail.
            let (a, b) = (self.owners[i], self.owners[i + 1]);
            let mut rank = 0;
            let mut count = 0;
            for (j, pair) in self.owners.windows(2).enumerate() {
                if pair == [a, b] || pair == [b, a] {
                    count += 1;
                    rank += usize::from(j < i);
                }
            }
            let sweep = match self.sweep {
                Sweep::Linear(k) => format!("span-{k}"),
                Sweep::Radial => "loop".into(),
            };
            let side = if self.sign > 0. { "upper" } else { "lower" };
            let key = format!(
                "free/{sweep}-{side}-{count}-{rank}/{}/{}",
                self.ids[a], self.ids[b]
            );
            picks.legacy.insert(FREE + i, legacy);
            picks.push(FREE + i, key, &pts);
        }
    }
    pub(super) fn is_fork(&self) -> bool {
        self.fork.is_some() || self.linked.is_some()
    }
    pub(super) fn junction_counts(&self) -> Option<(usize, usize)> {
        self.linked
            .as_ref()
            .map(|group| (group.parts.len(), group.edge_count))
    }
    pub fn blend(&self, laws: &Laws) -> R<Shell> {
        if let Some(fork) = &self.fork {
            return fork.blend(laws, self);
        }
        if let Some(linked) = &self.linked {
            return linked.blend(laws, self);
        }
        if let Some(grid) = &self.grid {
            return grid.blend(self, laws);
        }
        if !self.fans.is_empty() {
            return self.blend_islands(laws);
        }
        let mut spans = match self.sweep {
            Sweep::Linear(_) => 2,
            Sweep::Radial => 16,
        };
        let mut parts = 1;
        loop {
            let mut shell = Shell::default();
            let (mut across, mut along) = (0_f64, 0_f64);
            for i in 0..spans {
                let mut rows = vec![];
                for j in 0..=12 {
                    let t = (12 * i + j) as f64 / (12 * spans) as f64;
                    let ray = self.ray(t);
                    let law_t = match self.sweep {
                        Sweep::Linear(_) => t,
                        Sweep::Radial => (1. - ray.dir[0]) * 0.5,
                    };
                    let (row, gap) = ray.section(laws, law_t, parts)?;
                    across = across.max(gap);
                    rows.push(row)
                }
                along = along.max(fit::strip(&mut shell, &rows)?);
                if let Sweep::Linear(k) = self.sweep {
                    for (j, side) in [(0, -1.), (12, 1.)] {
                        if (j == 0 && i == 0) || (j == 12 && i + 1 == spans) {
                            shell.plane(
                                rows[j].iter().map(|e| e.0.clone()).collect(),
                                mul(BASIS[k], side),
                            )
                        }
                    }
                }
            }
            if across <= 2e-7 && along <= 2e-7 {
                return Ok(shell);
            }
            if across > 2e-7 {
                parts *= 2
            }
            if along > 2e-7 {
                spans *= 2
            }
            if spans > 128
                || parts > 16
                || spans * ((self.paths.len() + 1) * parts + laws.len() + 2) > 448
            {
                return Err("Surface contact fitting tolerance exhausted".into());
            }
        }
    }
}
impl Ray<'_> {
    fn jet(&self, i: usize, y: f64) -> R<(P, P)> {
        let mut p = add(self.start, mul(self.dir, y));
        let h = self.pair.faces[i].height(p)?;
        p[2] = h[2];
        Ok((p, unit(sub(BASIS[2], mul(self.dir, dot(h, self.dir))))))
    }
    fn intervals(&self) -> R<(Vec<usize>, Vec<f64>)> {
        if self.pair.faces.len() == 2 {
            let roots = self.roots()?;
            return Ok(((0..=roots.len()).map(|i| i % 2).collect(), roots));
        }
        let result = self.envelope(48, 4)?;
        if result.1.is_empty() {
            return Err(BAD.into());
        }
        Ok(result)
    }

    // The stock perimeter may include a whole side on the same roof.
    fn envelope(&self, steps: usize, limit: usize) -> R<(Vec<usize>, Vec<f64>)> {
        let score = |i: usize, y: f64| -> R<f64> {
            Ok(self.pair.sign * self.pair.faces[i].height(add(self.start, mul(self.dir, y)))?[2])
        };
        let winner = |y: f64| -> R<usize> {
            let mut best = (0, score(0, y)?);
            for i in 1..self.pair.faces.len() {
                let z = score(i, y)?;
                if z > best.1 {
                    best = (i, z)
                }
            }
            Ok(best.0)
        };
        let mut owners = vec![winner(0.)?];
        let mut cuts = vec![];
        let mut last = 0.;
        for j in 1..=steps {
            let end = self.len * j as f64 / steps as f64;
            let left = *owners.last().unwrap();
            let right = winner(end)?;
            if left != right {
                let mut low = last;
                let mut high = end;
                let mut y = (low + high) * 0.5;
                for _ in 0..40 {
                    let p = add(self.start, mul(self.dir, y));
                    let diff = sub(
                        self.pair.faces[left].height(p)?,
                        self.pair.faces[right].height(p)?,
                    );
                    let slope = dot(diff, self.dir);
                    if diff[2].abs() < 1e-11 {
                        if slope * self.pair.sign >= -1e-5 {
                            return Err(BAD.into());
                        }
                        break;
                    }
                    if diff[2] * self.pair.sign > 0. {
                        low = y
                    } else {
                        high = y
                    }
                    let next = y - diff[2] / slope;
                    y = if next > low && next < high {
                        next
                    } else {
                        (low + high) * 0.5
                    };
                }
                let z = score(left, y)?;
                if y <= EPS
                    || self.len - y <= EPS
                    || (z - score(right, y)?).abs() > 1e-9
                    || y - cuts.last().copied().unwrap_or(0.) <= EPS
                    || cuts.len() >= limit
                {
                    return Err(BAD.into());
                }
                for k in 0..self.pair.faces.len() {
                    if k != left && k != right && score(k, y)? >= z - EPS {
                        return Err(BAD.into());
                    }
                }
                owners.push(right);
                cuts.push(y);
            }
            last = end;
        }
        Ok((owners, cuts))
    }
    fn roots(&self) -> R<Vec<f64>> {
        let difference = |y| -> R<(f64, f64)> {
            let q = add(self.start, mul(self.dir, y));
            let d = sub(self.pair.faces[0].height(q)?, self.pair.faces[1].height(q)?);
            Ok((d[2] * self.pair.sign, dot(d, self.dir) * self.pair.sign))
        };
        if difference(0.)?.0 <= EPS {
            return Err(BAD.into());
        }
        let mut roots = vec![];
        let mut side = 1.;
        let mut lo = 0.;
        for j in 1..=32 {
            let right = self.len * j as f64 / 32.;
            let (d, m) = difference(right)?;
            if d.abs() < 1e-10 {
                if j == 32 || m.abs() < 1e-5 {
                    return Err(BAD.into());
                }
                continue;
            }
            if d * side < 0. {
                let mut hi = right;
                let mut y = (lo + hi) * 0.5;
                for _ in 0..40 {
                    let (f, g) = difference(y)?;
                    if f.abs() < 1e-11 {
                        break;
                    }
                    if f * side > 0. {
                        lo = y
                    } else {
                        hi = y
                    }
                    let next = y - f / g;
                    y = if next > lo && next < hi {
                        next
                    } else {
                        (lo + hi) * 0.5
                    };
                }
                let (f, g) = difference(y)?;
                if f.abs() > 1e-9 || g * side >= -1e-5 {
                    return Err(BAD.into());
                }
                roots.push(y);
                side = -side;
            }
            lo = right;
        }
        if roots.is_empty() || roots.len() > 4 {
            return Err(BAD.into());
        }
        Ok(roots)
    }
    fn contacts(&self, i: usize, seam: f64, r: f64) -> R<(f64, f64, Option<Rail>)> {
        if r == 0. {
            return Ok((seam, seam, None));
        }
        let mut u = seam;
        let mut v = u;
        let offset = |face, y| -> R<(P, P, P)> {
            if y <= EPS || y >= self.len - EPS {
                return Err("Fillet reaches a side wall".into());
            }
            let (q, n) = self.jet(face, y)?;
            Ok((q, n, add(q, mul(n, r * self.pair.sign))))
        };
        let left = self.pair.owners[i];
        let right = self.pair.owners[i + 1];
        for _ in 0..24 {
            let (a, n, c) = offset(left, u)?;
            let (b, m, d) = offset(right, v)?;
            let gap = sub(d, c);
            let wedge = |a: P, b: P| dot(a, self.dir) * b[2] - dot(b, self.dir) * a[2];
            if norm(gap) < 1e-10 {
                if u >= seam - EPS || v <= seam + EPS || c[2] - r <= EPS {
                    return Err(BAD.into());
                }
                let mut arc =
                    corner::circle(c, r, mul(n, -self.pair.sign), mul(m, -self.pair.sign));
                arc[0] = pole(a, 1.);
                arc[2] = pole(b, 1.);
                return Ok((u, v, Some(arc)));
            }
            let h = self.len * 1e-6;
            let partial = |face, y| -> R<P> {
                let du = mul(sub(offset(face, y + h)?.2, offset(face, y - h)?.2), 0.5 / h);
                if dot(du, self.dir) <= 1e-5 {
                    return Err("Radius folds a normal offset".into());
                }
                Ok(du)
            };
            let (x, y) = (partial(left, u)?, partial(right, v)?);
            let det = wedge(x, y);
            if det.abs() < 1e-8 {
                return Err(BAD.into());
            }
            u += wedge(gap, y) / det;
            v += wedge(gap, x) / det;
        }
        Err(BAD.into())
    }
    fn section(&self, laws: &Laws, t: f64, parts: usize) -> R<(fit::Section, f64)> {
        let (owners, roots) = self.intervals()?;
        if owners != self.pair.owners {
            return Err(BAD.into());
        }
        let mut gap = 0_f64;
        let left = self.jet(owners[0], 0.)?.0;
        let right = self.jet(owners[roots.len()], self.len)?.0;
        let base = |mut q: P| {
            q[2] = 0.;
            q
        };
        let mut row = vec![];
        if matches!(self.pair.sweep, Sweep::Linear(_)) {
            row.push((line(base(left), left), mul(self.dir, -1.)))
        }
        let mut start = 0.;
        for (i, &owner) in owners.iter().enumerate() {
            let (end, next, arc) = if let Some(&seam) = roots.get(i) {
                let r = laws
                    .get(&(self.first_pick + i))
                    .map_or(0., |&[a, b]| a + t * (b - a));
                self.contacts(i, seam, r)?
            } else {
                (self.len, self.len, None)
            };
            if end - start <= EPS {
                return Err("Overlapping surface trims".into());
            }
            for j in 0..parts {
                let mut data = [[0.; 4]; 7];
                let pt = |v: f64| {
                    self.jet(owner, start + (end - start) * (j as f64 + v) / parts as f64)
                        .map(|v| v.0)
                };
                for (m, q) in data.iter_mut().enumerate() {
                    *q = pole(pt(m as f64 / 6.)?, 1.)
                }
                let edge = fit::interpolate(data)?;
                for m in (1..12).step_by(2) {
                    let v = m as f64 / 12.;
                    gap = gap.max(norm(sub(pt(v)?, xyz(fit::eval(&edge, v)))))
                }
                row.push((edge, BASIS[2]))
            }
            if let Some(e) = arc {
                row.push((e, BASIS[2]))
            }
            start = next
        }
        row.push((line(right, base(right)), self.dir));
        row.push((line(base(right), base(left)), mul(BASIS[2], -1.)));
        Ok((row, gap))
    }
}
