//! Change sweep direction exactly for rectilinear parts, including through
//! cuts, stair steps, concave corners and parts placed in an assembly.
use super::*;

impl Solid {
    pub(super) fn transverse(&self, axis: P) -> bool {
        let d = self.axes.map(|u| dot(u, axis));
        d[2].abs() < 1e-10
            && self
                .layers
                .iter()
                .flat_map(|l| l.loops.iter().flatten())
                .all(|e| {
                    let u = e.dir(e.a);
                    e.center.is_none() && (dot(u, d).abs() < 1e-10 || dot(u, left(d)).abs() < 1e-10)
                })
    }
    pub(super) fn parallel(&self, b: &Self) -> bool {
        norm(cross(self.axes[2], b.axes[2])) < 1e-10
    }
    pub(in crate::workbench) fn compatible(&self, b: &Self) -> bool {
        self.parallel(b) || self.transverse(b.axes[2]) || b.transverse(self.axes[2])
    }

    pub(super) fn reframe(&self, axis: P) -> R<Self> {
        if !self.transverse(axis) {
            return Err("Cannot reorient section along this edge".into());
        }
        let dir = self.axes.map(|u| dot(u, axis));
        let u = left(dir);
        let mut stations: Vec<_> = self
            .layers
            .iter()
            .flat_map(|l| l.loops.iter().flatten())
            .map(|e| dot(e.a, dir))
            .collect();
        stations.sort_by(f64::total_cmp);
        stations.dedup_by(|a, b| (*a - *b).abs() < EPS);
        if stations.len() > 41 {
            return Err("Too many section breaks for this direction".into());
        }
        let mut layers = vec![];
        for interval in stations.windows(2) {
            let (lo, hi) = (interval[0], interval[1]);
            let at = (lo + hi) * 0.5;
            let mut loops = vec![];
            for l in &self.layers {
                let mut x: Vec<_> = l
                    .loops
                    .iter()
                    .flatten()
                    .filter(|e| (dot(e.a, dir) > at) != (dot(e.b, dir) > at))
                    .map(|e| dot(e.a, u))
                    .collect();
                x.sort_by(f64::total_cmp);
                let (spans, odd) = x.as_chunks::<2>();
                if !odd.is_empty() {
                    return Err("Unpaired transverse wall".into());
                }
                let strips: Region = spans
                    .iter()
                    .map(|&[a, b]| {
                        polygon(&vec![xy(a, l.lo), xy(b, l.lo), xy(b, l.hi), xy(a, l.hi)])
                    })
                    .collect();
                loops = combine(&loops, &strips, Mode::Union)?;
            }
            if !loops.is_empty() {
                layers.push(Layer { lo, hi, loops })
            }
        }
        let mut result = Self::new(layers)?;
        result.axes = [transform(self.axes, u), self.axes[2], axis];
        result.origin = self.origin;
        if (result.volume() - self.volume()).abs() > self.volume() * 1e-8 {
            return Err("Reorientation changed volume".into());
        }
        Ok(result)
    }

    pub(super) fn rims(&self) -> R<Vec<(P, P)>> {
        let first = self.layers[0].loops[0][0];
        if !self.transverse(transform(self.axes, first.dir(first.a))) {
            return Ok(vec![]);
        }
        let mut edges = vec![];
        let (_, caps) = self.boundary()?;
        for cap in caps {
            let at = |p: P| self.world([p[0], p[1], cap.z]);
            for e in cap.wires.into_iter().flatten() {
                edges.push((at(e.a), at(e.b)));
            }
        }
        Ok(edges)
    }
    pub(super) fn rim_round(&self, radius: f64, index: usize) -> R<Self> {
        let &(a, b) = self.rims()?.get(index).ok_or("No such rim edge")?;
        let axis = unit(sub(b, a));
        let s = self.reframe(axis)?;
        let target = s.axes.map(|u| dot(u, sub(a, s.origin)));
        let end = target[2] + norm(sub(b, a));
        let mut out = s.clone();
        let mut length = 0.;
        for l in &mut out.layers {
            if l.hi < target[2] + EPS || l.lo > end - EPS {
                continue;
            }
            let i = l
                .loops
                .iter()
                .flatten()
                .position(|e| near(e.a, xy(target[0], target[1])))
                .ok_or("Rim does not span this section")?;
            l.loops = fillet(&l.loops, radius, i + 1)?;
            length += l.hi - l.lo;
        }
        if (length - norm(sub(b, a))).abs() > EPS {
            return Err("Incomplete rim span".into());
        }
        Self::new(out.layers).map(|mut v| {
            v.axes = s.axes;
            v.origin = s.origin;
            v
        })
    }
}
