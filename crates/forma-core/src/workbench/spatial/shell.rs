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
    strips: Vec<Strip>,
    origin: P,
}
impl Strip {
    // Integrate the oriented shoelace contribution of this moving edge.
    // A cosine change of variable removes both square-root endpoint poles.
    fn flux(&self, y: P) -> f64 {
        let h = (self.hi - self.lo) * 0.5;
        let step = std::f64::consts::PI / 512.;
        let mut sum = 0.;
        for i in 1..512 {
            let (s, c) = (step * i as f64).sin_cos();
            let [a, b] = self.at(self.lo + h * (1. - c));
            sum += if i % 2 == 0 { 2. } else { 4. } * dot(y, cross(a, b)) * s;
        }
        sum * h * step / 6.
    }
}
impl Boundary {
    fn vertex(&mut self, p: P) -> usize {
        if let Some(i) = self.points.iter().position(|&v| norm(sub(v, p)) < EPS) {
            return i;
        }
        self.points.push(p);
        self.points.len() - 1
    }
    fn edge(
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
                curve,
                uses: vec![(index, up)],
            });
            (self.edges.len() - 1, up)
        };
        self.faces[index].edges.push((id, forward));
        Ok(())
    }
    fn station(&mut self, a: usize, b: usize, strict: bool) -> R<()> {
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
        let mut s = Self {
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
        };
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
        let mut adj = vec![vec![]; s.faces.len()];
        for e in &s.edges {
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
                    volume += strips[j].flux(y);
                    stack.extend(&adj[j]);
                }
            }
            if !volume.is_finite() || volume.abs() < 1e-10 {
                return Err("Degenerate spatial shell".into());
            }
            s.volume += volume;
            if volume < 0. {
                voids.push(group)
            } else {
                volumes.push(volume);
                s.shells.push(group);
                s.holes.push(vec![]);
            }
        }
        // Pick the smallest enclosing positive shell by ray parity in the
        // same open station interval. This also handles islands in cavities.
        for hole in voids {
            let f = &strips[hole[0]];
            let t = (f.lo + f.hi) * 0.5;
            let [a, b] = f.at(t);
            let p = mul(add(a, b), 0.5);
            let u = unit(sub(b, a));
            let v = cross(y, u);
            let contains = |group: &Vec<usize>| {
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
            };
            let j = (0..s.shells.len())
                .filter(|&i| contains(&s.shells[i]))
                .min_by(|&a, &b| volumes[a].total_cmp(&volumes[b]))
                .ok_or("Uncontained negative Boolean shell")?;
            s.holes[j].push(hole);
        }
        if s.volume <= 0. {
            return Err("Inverted Boolean result".into());
        }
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
        if !(4..=64).contains(&n) {
            return Err("Use 4–64 Boolean preview steps".into());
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
        }
        Ok(m)
    }
}
