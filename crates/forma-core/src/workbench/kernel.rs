//! Regularized sectional B-rep for solids made from parallel extrusions.
//! Exact lines and trimmed circles persist independently of display resolution.
use super::*;
mod read;
pub(super) use read::{verify_planar_export, Tree};
mod reframe;
mod region;
pub(super) fn inside(w: &Loop, p: P) -> bool {
    region::contains(std::slice::from_ref(w), p)
}
pub(super) use region::fillet_set;
use region::*;
pub(crate) use region::{Edge, Loop, Region};
use std::f64::consts::PI;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layer {
    pub lo: f64,
    pub hi: f64,
    pub loops: Region,
}
#[derive(Clone, Debug)]
pub(crate) struct Solid {
    pub layers: Vec<Layer>,
    pub axes: [P; 3],
    pub origin: P,
}
pub(crate) struct Cap {
    pub z: f64,
    pub up: bool,
    pub wires: Region,
}
pub(crate) fn polygon(f: &Face) -> Loop {
    (0..f.len())
        .map(|i| Edge::line(f[i], f[(i + 1) % f.len()]))
        .collect()
}
pub(super) fn contour(k: &Kind, f: &Face) -> Loop {
    match k {
        Kind::Circle { x, y, .. } => (0..4)
            .map(|i| Edge::arc(f[i * 12], f[(i * 12 + 12) % 48], xy(*x, *y), true))
            .collect(),
        Kind::Path {
            x,
            y,
            segments,
            closing,
        } => {
            let mut a = xy(*x, *y);
            let start = a;
            let mut edges = vec![];
            for s in 0..=segments.len() {
                let (b, t) = if let Some(seg) = segments.get(s) {
                    let angle = seg.angle.to_radians();
                    (
                        add(a, mul(xy(angle.cos(), angle.sin()), seg.length)),
                        seg.sweep.to_radians(),
                    )
                } else {
                    (start, closing.to_radians())
                };
                if t.abs() < 1e-9 {
                    edges.push(Edge::line(a, b))
                } else {
                    let c = add(
                        mul(add(a, b), 0.5),
                        mul(left(sub(b, a)), 0.5 / (t / 2.).tan()),
                    );
                    let e = Edge::arc(a, b, c, t > 0.);
                    let n = (t.abs() / (PI / 2.)).ceil() as usize;
                    for i in 0..n {
                        edges.push(Edge {
                            a: e.at(i as f64 / n as f64),
                            b: e.at((i + 1) as f64 / n as f64),
                            ..e
                        })
                    }
                }
                a = b;
            }
            if area(&edges) < 0. {
                edges.into_iter().rev().map(Edge::reverse).collect()
            } else {
                edges
            }
        }
        _ => polygon(f),
    }
}
fn section(layers: &[Layer], z: f64) -> Region {
    layers
        .iter()
        .find(|l| z > l.lo && z < l.hi)
        .map(|l| l.loops.clone())
        .unwrap_or_default()
}
// A nested box union has no boundary at the old side walls. Splitting
// those coincident edges at every edit makes long histories accumulate
// hundreds of artificial seams even when the result is still a rectangle.
fn rectangle_extents(region: &Region) -> Option<[P; 2]> {
    let [ring] = region.as_slice() else {
        return None;
    };
    if ring.len() != 4
        || ring
            .iter()
            .any(|e| e.center.is_some() || (e.a[0] != e.b[0] && e.a[1] != e.b[1]))
    {
        return None;
    }
    Some(bounds(&vec![ring.iter().map(|e| e.a).collect()]))
}
fn levels(layers: &[Layer]) -> Vec<f64> {
    let mut levels: Vec<_> = layers.iter().flat_map(|l| [l.lo, l.hi]).collect();
    levels.sort_by(f64::total_cmp);
    levels.dedup_by(|a, b| (*a - *b).abs() < EPS);
    levels
}
fn transform(axes: [P; 3], v: P) -> P {
    add(
        add(mul(axes[0], v[0]), mul(axes[1], v[1])),
        mul(axes[2], v[2]),
    )
}
impl Solid {
    pub fn new(layers: Vec<Layer>) -> R<Self> {
        if layers.is_empty() || layers.len() > 40 {
            return Err("Expected 1–40 solid layers".into());
        }
        let mut prev = f64::NEG_INFINITY;
        for l in &layers {
            if l.lo < prev - EPS || l.hi - l.lo < EPS {
                return Err("Invalid section heights".into());
            }
            validate(&l.loops)?;
            prev = l.hi;
            for w in &l.loops {
                let mut other = l
                    .loops
                    .iter()
                    .filter(|&a| !std::ptr::eq(a, w))
                    .filter(|a| contains(std::slice::from_ref(a), w[0].a));
                let depth = other.by_ref().count();
                if (area(w) > 0.) != (depth % 2 == 0) {
                    return Err("Boundary winding disagrees with material".into());
                }
            }
        }
        Ok(Self {
            layers,
            axes: BASIS,
            origin: [0.; 3],
        })
    }
    pub fn extrude(w: Loop, h: f64) -> R<Self> {
        positive(h)?;
        Self::new(vec![Layer {
            lo: 0.,
            hi: h,
            loops: vec![w],
        }])
    }
    pub(super) fn contains(&self, point: P) -> bool {
        let [x, y, z] = self.axes.map(|axis| dot(sub(point, self.origin), axis));
        self.layers
            .iter()
            .any(|l| z >= l.lo && z <= l.hi && region::contains(&l.loops, [x, y, 0.]))
    }
    pub fn world(&self, p: P) -> P {
        add(self.origin, transform(self.axes, p))
    }
    pub fn volume(&self) -> f64 {
        self.layers
            .iter()
            .map(|l| (l.hi - l.lo) * l.loops.iter().map(area).sum::<f64>())
            .sum()
    }
    pub fn align(&mut self, rot: [P; 3], delta: P) {
        self.axes = self.axes.map(|p| transform(rot, p));
        self.origin = add(transform(rot, self.origin), delta)
    }
    // When the regularized overlap is empty, test the closures of the
    // finite sections. Include cap, edge and vertex contact, even at a
    // shared station where neither open interval overlaps the other.
    pub(super) fn contacts(&self, b: &Self) -> bool {
        if !self.parallel(b) {
            return false;
        }
        let local = |p| self.axes.map(|u| dot(u, sub(b.world(p), self.origin)));
        let flat = |p| {
            let [x, y, _] = local(p);
            [x, y, 0.]
        };
        let flip = dot(self.axes[2], b.axes[2]) < 0.;
        for layer in &b.layers {
            let [u, v] = [layer.lo, layer.hi].map(|z| local([0., 0., z])[2]);
            let projected: Region = layer
                .loops
                .iter()
                .map(|w| {
                    w.iter()
                        .map(|e| Edge {
                            a: flat(e.a),
                            b: flat(e.b),
                            center: e.center.map(flat),
                            ccw: e.ccw ^ flip,
                        })
                        .collect()
                })
                .collect();
            for l in &self.layers {
                if l.hi < u.min(v) - EPS || l.lo > u.max(v) + EPS {
                    continue;
                }
                if region::contact(&l.loops, &projected) {
                    return true;
                }
            }
        }
        false
    }
    pub(super) fn boolean(&self, b: &Self, mode: Mode) -> R<Self> {
        if !self.parallel(b) {
            if self.transverse(b.axes[2]) {
                return self.reframe(b.axes[2])?.boolean(b, mode);
            }
            return self.boolean(&b.reframe(self.axes[2])?, mode);
        }
        let local = |p| {
            self.axes
                .map(|axis| dot(axis, sub(b.world(p), self.origin)))
        };
        let z = local([0.; 3])[2];
        let flat = |p| {
            let [x, y, _] = local(p);
            xy(x, y)
        };
        let mut second = b.layers.clone();
        if dot(self.axes[2], b.axes[2]) < 0. {
            second.reverse();
            for l in &mut second {
                (l.lo, l.hi) = (-l.hi, -l.lo);
                for w in &mut l.loops {
                    w.reverse();
                    for e in w {
                        std::mem::swap(&mut e.a, &mut e.b)
                    }
                }
            }
        }
        for l in &mut second {
            l.hi += z;
            l.lo += z;
            for e in l.loops.iter_mut().flatten() {
                e.a = flat(e.a);
                e.b = flat(e.b);
                e.center = e.center.map(flat)
            }
        }
        let mut all = self.layers.clone();
        all.extend_from_slice(&second);
        let mut layers = vec![];
        let stations = levels(&all);
        // With a single slab the outer rectangle is the entire boundary. At
        // a step, shared sides can end partway along a wall. Keep combine's
        // first retained segment and winding so indexed blends still pick
        // the same physical edges and vertices in either operand order.
        let flat_union = stations.len() == 2 && matches!(mode, Mode::Union);
        for pair in stations.windows(2) {
            let (lo, hi) = (pair[0], pair[1]);
            let at = (lo + hi) * 0.5;
            let a = section(&self.layers, at);
            let b = section(&second, at);
            let loops = if let (true, Some([p, q]), Some([r, s])) =
                (flat_union, rectangle_extents(&a), rectangle_extents(&b))
            {
                if (0..2).all(|i| p[i] <= r[i] && s[i] <= q[i]) {
                    a
                } else if (0..2).all(|i| r[i] <= p[i] && q[i] <= s[i]) {
                    b
                } else {
                    combine(&a, &b, mode)?
                }
            } else {
                combine(&a, &b, mode)?
            };
            if !loops.is_empty() {
                layers.push(Layer { lo, hi, loops })
            }
        }
        if layers.is_empty() {
            return Err("Boolean has no solid volume".into());
        }
        let mut s = Self::new(layers)?;
        s.axes = self.axes;
        s.origin = self.origin;
        Ok(s)
    }
    // Preserve original contour numbering even when tangent joins are skipped.
    pub(super) fn edges(&self) -> Vec<(usize, P, P)> {
        let mut edges = vec![];
        let mut id = 0;
        let at = |p: P, z| self.world([p[0], p[1], z]);
        for l in &self.layers {
            for w in &l.loops {
                for (i, e) in w.iter().enumerate() {
                    id += 1;
                    let a = w[(i + w.len() - 1) % w.len()];
                    if norm(sub(a.dir(e.a), e.dir(e.a))) > 1e-8 {
                        edges.push((id, at(e.a, l.lo), at(e.a, l.hi)))
                    }
                }
            }
        }
        for (a, b) in self.rims().unwrap_or_default() {
            id += 1;
            edges.push((id, a, b))
        }
        edges
    }
    pub fn rounded(&self, radius: f64, corner: usize) -> R<Self> {
        let axial = self
            .layers
            .iter()
            .flat_map(|l| &l.loops)
            .map(Vec::len)
            .sum::<usize>();
        if corner > axial {
            return self.rim_round(radius, corner - axial - 1);
        }
        let mut out = self.clone();
        let mut start = 0;
        let mut count = 0;
        for l in &mut out.layers {
            let n = l.loops.iter().map(Vec::len).sum::<usize>();
            if corner == 0 || (corner > start && corner <= start + n) {
                match fillet(&l.loops, radius, corner.saturating_sub(start)) {
                    Ok(r) => {
                        l.loops = r;
                        count += 1
                    }
                    Err(e) if e == "Choose a non-tangent corner" && corner == 0 => (),
                    Err(e) => return Err(e),
                }
            }
            start += n
        }
        if count == 0 {
            return Err("No sharp edge selected".into());
        }
        Self::new(out.layers).map(|mut s| {
            s.axes = self.axes;
            s.origin = self.origin;
            s
        })
    }
    // Conform the shared rims where the cross-section changes. Caps contain
    // only the exposed part of each section, never duplicate internal faces.
    pub fn boundary(&self) -> R<(Vec<Layer>, Vec<Cap>)> {
        let mut layers = self.layers.clone();
        let mut caps = vec![];
        let mut pts: Vec<_> = layers
            .iter()
            .flat_map(|l| l.loops.iter().flatten().map(|e| e.a))
            .collect();
        for z in levels(&layers) {
            let below = layers
                .iter()
                .find(|l| (l.hi - z).abs() < EPS)
                .map(|l| l.loops.clone())
                .unwrap_or_default();
            let above = layers
                .iter()
                .find(|l| (l.lo - z).abs() < EPS)
                .map(|l| l.loops.clone())
                .unwrap_or_default();
            for (a, b, up) in [(&below, &above, true), (&above, &below, false)] {
                let wires = combine(a, b, Mode::Cut)?;
                if !wires.is_empty() {
                    pts.extend(wires.iter().flatten().map(|e| e.a));
                    caps.push(Cap { z, up, wires })
                }
            }
        }
        // A single extrusion has no intermediate section changes.
        // Its two cap loops already share exactly the wall endpoints.
        if layers.len() == 1 && pts.len() > 1800 {
            return Ok((layers, caps));
        }
        if pts.len() > 5000 {
            return Err("Too many section breaks".into());
        }
        for w in layers
            .iter_mut()
            .flat_map(|l| &mut l.loops)
            .chain(caps.iter_mut().flat_map(|c| &mut c.wires))
        {
            *w = w.iter().flat_map(|e| e.split(&pts)).collect()
        }
        Ok((layers, caps))
    }
    pub fn mesh(&self) -> R<Mesh> {
        self.mesh_with_curves(&mut Vec::new())
    }
    pub(super) fn mesh_with_curves(&self, curved: &mut Vec<bool>) -> R<Mesh> {
        let (layers, caps) = self.boundary()?;
        let mut out = vec![];
        for l in layers {
            for w in l.loops {
                let ring: Face = w
                    .into_iter()
                    .flat_map(|edge| {
                        let pts = edge.sample();
                        curved.extend(std::iter::repeat_n(edge.center.is_some(), pts.len()));
                        pts
                    })
                    .collect();
                for i in 0..ring.len() {
                    let a = ring[i];
                    let b = ring[(i + 1) % ring.len()];
                    let point = |p: P, z| self.world([p[0], p[1], z]);
                    out.push(vec![
                        point(a, l.lo),
                        point(b, l.lo),
                        point(b, l.hi),
                        point(a, l.hi),
                    ])
                }
            }
        }
        for cap in caps {
            self.cap_mesh(&cap, &mut out)?
        }
        curved.resize(out.len(), false);
        Ok(out)
    }
    pub(super) fn cap_mesh(&self, c: &Cap, m: &mut Mesh) -> R<()> {
        // Even-odd vertical decomposition supports concave boundaries and islands.
        let mut lines = vec![];
        let mut xs = vec![];
        for w in &c.wires {
            let p: Face = w.iter().flat_map(|e| e.sample()).collect();
            for i in 0..p.len() {
                let a = p[i];
                let b = p[(i + 1) % p.len()];
                xs.push(a[0]);
                if (a[0] - b[0]).abs() > EPS {
                    lines.push((a, b))
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        xs.dedup_by(|a, b| (*a - *b).abs() < EPS);
        for span in xs.windows(2) {
            let (x, y) = (span[0], span[1]);
            let mid = (x + y) * 0.5;
            let mut crossings = vec![];
            for &(a, b) in &lines {
                if mid > a[0].min(b[0]) && mid < a[0].max(b[0]) {
                    let h = |u| a[1] + (b[1] - a[1]) * (u - a[0]) / (b[0] - a[0]);
                    crossings.push((h(mid), h(x), h(y)));
                }
            }
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            if crossings.len() % 2 != 0 {
                return Err("Open section in cap".into());
            }
            for pair in crossings.as_chunks::<2>().0 {
                let (a, b) = (pair[0], pair[1]);
                let mut f = vec![[x, a.1, c.z], [y, a.2, c.z]];
                if b.2 - a.2 > EPS {
                    f.push([y, b.2, c.z])
                }
                if b.1 - a.1 > EPS {
                    f.push([x, b.1, c.z])
                }
                if f.len() >= 3 {
                    if !c.up {
                        f.reverse()
                    }
                    m.push(f.into_iter().map(|p| self.world(p)).collect())
                }
            }
        }
        Ok(())
    }
}
pub(crate) fn signed_area(w: &Loop) -> f64 {
    area(w)
}
pub(crate) fn cap_groups(wires: &Region) -> Vec<Vec<&Loop>> {
    let mut groups: Vec<_> = wires
        .iter()
        .filter(|w| area(w) > 0.)
        .map(|w| vec![w])
        .collect();
    for hole in wires.iter().filter(|w| area(w) < 0.) {
        if let Some(g) = groups
            .iter_mut()
            .filter(|g| contains(std::slice::from_ref(g[0]), hole[0].a))
            .min_by(|a, b| area(a[0]).total_cmp(&area(b[0])))
        {
            g.push(hole)
        }
    }
    groups
}
pub(super) fn circle(r: f64, ccw: bool) -> Loop {
    let v = [xy(r, 0.), xy(0., r), xy(-r, 0.), xy(0., -r)];
    let w: Loop = (0..4)
        .map(|i| Edge::arc(v[i], v[(i + 1) % 4], [0.; 3], true))
        .collect();
    if ccw {
        w
    } else {
        w.into_iter().rev().map(Edge::reverse).collect()
    }
}
pub(super) fn ring(p: &Face, offset: f64) -> R<Option<Solid>> {
    if p.len() != 4
        || (0..4).any(|i| {
            let d = sub(p[i], p[(i + 1) % 4]);
            d[0].abs() > EPS && d[1].abs() > EPS
        })
    {
        return Ok(None);
    }
    let [a, b] = bounds(&vec![p.clone()]);
    if a[0] + offset < 0. {
        return Err("Section crosses spindle axis".into());
    }
    let mut loops = vec![circle(b[0] + offset, true)];
    if a[0] + offset > EPS {
        loops.push(circle(a[0] + offset, false))
    }
    Solid::new(vec![Layer {
        lo: a[1],
        hi: b[1],
        loops,
    }])
    .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(x: f64, y: f64, h: f64) -> Solid {
        let face = vec![xy(x, y), xy(40., y), xy(40., 32.), xy(x, 32.)];
        Solid::extrude(polygon(&face), h).unwrap()
    }

    #[test]
    fn stepped_unions_keep_order_even_when_the_first_wall_is_split() {
        let base = block(0., 0., 14.);
        for top in [block(20., 16., 26.), block(0., 16., 26.)] {
            for (a, b) in [(&base, &top), (&top, &base)] {
                let joined = a.boolean(b, Mode::Union).unwrap();
                let left = &a.layers[0].loops;
                let right = &b.layers[0].loops;
                let expected = combine(left, right, Mode::Union).unwrap();
                let starts = |w: &Loop| w.iter().map(|e| e.a).collect::<Vec<_>>();
                assert_eq!(starts(&joined.layers[0].loops[0]), starts(&expected[0]));
            }
        }
    }

    #[test]
    fn nested_boxes_keep_four_sides_through_long_histories() {
        let mut stock = block(39., 0., 3.);
        for width in 2..=128 {
            let outer = block(40. - f64::from(width), 0., 3.);
            stock = stock.boolean(&outer, Mode::Union).unwrap();
            assert_eq!(stock.layers[0].loops[0].len(), 4);
            assert_eq!(stock.volume(), f64::from(width) * 32. * 3.);
            stock = stock.boolean(&block(39., 0., 3.), Mode::Union).unwrap();
            assert_eq!(stock.layers[0].loops[0].len(), 4);
        }
    }
}
