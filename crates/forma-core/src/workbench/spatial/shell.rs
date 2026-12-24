use super::*;
pub(crate) enum Curve {
    Line,
    Conic {
        center: P,
        normal: P,
        major: P,
        minor: f64,
    },
    Cubic(Vec<P>),
}
pub(crate) struct Edge {
    pub start: usize,
    pub end: usize,
    pub curve: Curve,
    mid: P,
    pub(super) span: Option<(Rail, f64, f64)>,
    uses: Vec<(usize, bool)>,
}
pub(crate) struct Side {
    pub surface: Surface,
    pub forward: bool,
    pub edges: Vec<(usize, bool)>,
}
pub(crate) struct Boundary {
    pub(super) model: Model,
    pub points: Vec<P>,
    pub edges: Vec<Edge>,
    pub faces: Vec<Side>,
    pub shells: Vec<Vec<usize>>,
    pub holes: Vec<Vec<Vec<usize>>>,
    rot: [P; 3],
    pub volume: f64,
    pub bounded: bool,
    pub(super) panels: Vec<charts::Panel>,
    strips: Vec<Strip>,
    origin: P,
}
impl Strip {
    // Integrate the oriented shoelace contribution of this moving edge.
    // A radical can have its pole just *outside* this strip when two
    // walls almost touch. Tanh-sinh quadrature clusters samples at both
    // ends, resolving that layer without changing the actual trim.
    fn flux(&self, y: P) -> f64 {
        use std::f64::consts::FRAC_PI_2;
        let h = (self.hi - self.lo) * 0.5;
        let step = 1. / 16.;
        let mut sum = 0.;
        for k in -56..=56 {
            let u = k as f64 * step;
            let v = FRAC_PI_2 * u.sinh();
            let weight = FRAC_PI_2 * u.cosh() / v.cosh().powi(2);
            let [a, b] = self.at(self.lo + h * (1. + v.tanh()));
            sum += weight * dot(y, cross(a, b));
        }
        sum * h * step * 0.5
    }
}
impl Boundary {
    pub(super) fn empty(model: Model, origin: P) -> Self {
        Self {
            panels: vec![],
            model,
            origin,
            points: vec![],
            edges: vec![],
            faces: vec![],
            shells: vec![],
            holes: vec![],
            rot: BASIS,
            volume: 0.,
            bounded: false,
            strips: vec![],
        }
    }
    // Common orientation, edge-incidence, connected-component and cavity checks.
    pub(super) fn group(
        &mut self,
        flux: &[f64],
        encloses: impl Fn(usize, &[usize]) -> bool,
    ) -> R<()> {
        let mut adj = vec![vec![]; self.faces.len()];
        for e in &self.edges {
            let &[(a, _), (b, _)] = e.uses.as_slice() else {
                return Err("Open Boolean shell".into());
            };
            adj[a].push(b);
            adj[b].push(a);
        }
        let mut volumes = vec![];
        let mut voids = vec![];
        let mut seen = vec![false; adj.len()];
        for i in 0..adj.len() {
            if seen[i] {
                continue;
            }
            let mut stack = vec![i];
            let mut group = vec![];
            let mut volume = 0.;
            while let Some(j) = stack.pop() {
                if !seen[j] {
                    seen[j] = true;
                    group.push(j);
                    volume += flux[j];
                    stack.extend(&adj[j]);
                }
            }
            if !volume.is_finite() || volume.abs() < 1e-10 {
                return Err("Degenerate spatial shell".into());
            }
            self.volume += volume;
            if volume < 0. {
                voids.push(group)
            } else {
                volumes.push(volume);
                self.shells.push(group);
                self.holes.push(vec![]);
            }
        }
        for hole in voids {
            let j = (0..self.shells.len())
                .filter(|&i| encloses(hole[0], &self.shells[i]))
                .min_by(|&a, &b| volumes[a].total_cmp(&volumes[b]))
                .ok_or("Uncontained negative Boolean shell")?;
            self.holes[j].push(hole);
        }
        if self.volume <= 0. {
            return Err("Inverted Boolean result".into());
        }
        Ok(())
    }

    pub(super) fn vertex(&mut self, p: P) -> usize {
        if let Some(i) = self.points.iter().position(|&v| norm(sub(v, p)) < EPS) {
            return i;
        }
        self.points.push(p);
        self.points.len() - 1
    }
    pub(super) fn edge(
        &mut self,
        from: usize,
        to: usize,
        rail: Option<(&Rail, f64, f64)>,
        up: bool,
        strict: bool,
    ) -> R<()> {
        if from == to {
            return Ok(());
        }
        let (a, b) = if up { (from, to) } else { (to, from) };
        let mid = rail.map_or_else(
            || mul(add(self.points[a], self.points[b]), 0.5),
            |(r, l, h)| r.at((l + h) * 0.5),
        );
        let index = self.faces.len() - 1;
        let (id, forward) = if let Some((i, e)) =
            self.edges.iter_mut().enumerate().find(|(_, e)| {
                ((a, b) == (e.start, e.end) || (a, b) == (e.end, e.start))
                    && norm(sub(mid, e.mid)) < EPS
            }) {
            if e.uses.len() != 1 || e.uses[0].0 == index || e.uses[0].1 == (from == e.start) {
                return Err("Invalid Boolean edge contact or orientation".into());
            }
            e.uses.push((index, from == e.start));
            (i, from == e.start)
        } else {
            let curve = match rail {
                None => Curve::Line,
                Some((r, l, h)) => r.curve(l, h, strict)?,
            };
            self.bounded |= matches!(curve, Curve::Cubic(_));
            self.edges.push(Edge {
                start: a,
                end: b,
                mid,
                span: rail.map(|(r, a, b)| (r.clone(), a, b)),
                curve,
                uses: vec![(index, up)],
            });
            (self.edges.len() - 1, up)
        };
        self.faces[index].edges.push((id, forward));
        Ok(())
    }
    pub(super) fn station(&mut self, a: usize, b: usize, strict: bool) -> R<()> {
        if a == b {
            return Ok(());
        }
        let origin = self.points[a];
        let d = sub(self.points[b], origin);
        let length = norm(d);
        let dir = unit(d);
        let mut chain = vec![(0., a), (length, b)];
        for (i, &p) in self.points.iter().enumerate() {
            let v = sub(p, origin);
            let t = dot(v, dir);
            if t > EPS && t < length - EPS && norm(cross(v, dir)) < EPS {
                chain.push((t, i))
            }
        }
        chain.sort_by(|a, b| a.0.total_cmp(&b.0));
        for e in chain.windows(2) {
            self.edge(e[0].1, e[1].1, None, true, strict)?
        }
        Ok(())
    }
    pub(super) fn stitch(
        model: Model,
        origin: P,
        y: P,
        strips: Vec<Strip>,
        strict: bool,
    ) -> R<Self> {
        let mut s = Self::empty(model, origin);
        let mut corners = vec![];
        for f in &strips {
            corners.push([f.lo, f.hi].map(|t| f.at(t).map(|p| s.vertex(p))));
        }
        for (f, [[a, b], [d, c]]) in strips.iter().zip(corners) {
            s.faces.push(Side {
                surface: s.model.surfaces[f.face],
                forward: f.forward,
                edges: vec![],
            });
            s.station(a, b, strict)?;
            s.edge(b, c, Some((&f.b, f.lo, f.hi)), true, strict)?;
            s.station(c, d, strict)?;
            s.edge(d, a, Some((&f.a, f.lo, f.hi)), false, strict)?;
            if s.faces.last().unwrap().edges.len() < 2 {
                return Err("Collapsed Boolean face".into());
            }
        }
        let flux = strips.iter().map(|r| r.flux(y)).collect::<Vec<_>>();
        s.group(&flux, |i, group| {
            let f = &strips[i];
            let t = (f.lo + f.hi) * 0.5;
            let [a, b] = f.at(t);
            let p = mul(add(a, b), 0.5);
            let u = unit(sub(b, a));
            let v = cross(y, u);
            {
                group
                    .iter()
                    .filter(|&&i| {
                        let r = &strips[i];
                        if t <= r.lo || t >= r.hi {
                            return false;
                        }
                        let [a, b] = r.at(t).map(|q| sub(q, p));
                        let (da, db) = (dot(a, v), dot(b, v));
                        (da > 0.) != (db > 0.)
                            && dot(add(a, mul(sub(b, a), da / (da - db))), u) > 0.
                    })
                    .count()
                    % 2
                    == 1
            }
        })?;
        s.strips = strips;
        // Curves are constructed in local coordinates for numerical stability.
        s.move_edges(BASIS, origin);
        Ok(s)
    }
    fn move_edges(&mut self, rot: [P; 3], delta: P) {
        let point = |p| add(map(rot, p), delta);
        for p in &mut self.points {
            *p = point(*p)
        }
        for e in &mut self.edges {
            match &mut e.curve {
                Curve::Line => (),
                Curve::Conic {
                    center,
                    normal,
                    major,
                    ..
                } => {
                    *center = point(*center);
                    *normal = map(rot, *normal);
                    *major = map(rot, *major)
                }
                Curve::Cubic(net) => {
                    for p in net {
                        *p = point(*p)
                    }
                }
            }
        }
    }
    pub(in crate::workbench) fn align(&mut self, rot: [P; 3], delta: P) {
        self.move_edges(rot, delta);
        self.origin = add(map(rot, self.origin), delta);
        self.rot = self.rot.map(|p| map(rot, p));
        for s in self
            .model
            .surfaces
            .iter_mut()
            .chain(self.faces.iter_mut().map(|f| &mut f.surface))
        {
            s.origin = add(map(rot, s.origin), delta);
            s.axis = map(rot, s.axis);
        }
    }
    pub(in crate::workbench) fn mesh(&self, n: usize) -> R<Mesh> {
        self.mesh_with_curves(n, &mut Vec::new())
    }
    pub(in crate::workbench) fn mesh_with_curves(
        &self,
        n: usize,
        curved: &mut Vec<bool>,
    ) -> R<Mesh> {
        if !(4..=64).contains(&n) {
            return Err("Use 4–64 Boolean preview steps".into());
        }
        if !self.panels.is_empty() {
            return charts::mesh(self, n, self.rot, self.origin, curved);
        }
        let mut m = vec![];
        for strip in &self.strips {
            let mut prev = strip.at(strip.lo);
            let count = if strip.a.terms.is_empty() && strip.b.terms.is_empty() {
                1
            } else {
                n
            };
            for i in 1..=count {
                let t = if i == count {
                    strip.hi
                } else {
                    strip.lo
                        + (strip.hi - strip.lo)
                            * 0.5
                            * (1. - (std::f64::consts::PI * i as f64 / count as f64).cos())
                };
                let next = strip.at(t);
                let [a, b] = prev;
                let [d, c] = next;
                for tri in [[a, b, c], [a, c, d]] {
                    if norm(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]))) > 1e-12 {
                        m.push(tri.map(|p| add(map(self.rot, p), self.origin)).to_vec());
                    }
                }
                prev = next
            }
            curved.resize(m.len(), self.model.surfaces[strip.face].radius > 0.);
        }
        Ok(m)
    }
}
