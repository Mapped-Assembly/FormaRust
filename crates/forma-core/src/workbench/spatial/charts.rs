//! Independent ruled charts for arrangements with no common sweep normal.
//! A plane uses parallel lines. A cylinder uses two half-angle charts,
//! each covering half of the wall without a periodic seam inside it.
use super::*;
mod events;
mod sew;

fn basis(axis: P) -> P {
    let a = BASIS
        .into_iter()
        .min_by(|&a, &b| dot(a, axis).abs().total_cmp(&dot(b, axis).abs()))
        .unwrap();
    unit(cross(a, axis))
}
fn radial(v: P, axis: P) -> P {
    sub(v, mul(axis, dot(v, axis)))
}
impl Surface {
    fn distance(self, p: P) -> (f64, P) {
        let d = sub(p, self.origin);
        if self.radius == 0. {
            (dot(d, self.axis), self.axis)
        } else {
            let r = radial(d, self.axis);
            (norm(r) - self.radius, r)
        }
    }
    fn same(self, b: Self) -> bool {
        if norm(cross(self.axis, b.axis)) > 1e-12 {
            return false;
        }
        if self.radius == 0. && b.radius == 0. {
            return self.distance(b.origin).0.abs() < EPS;
        }
        (self.radius - b.radius).abs() < EPS
            && norm(radial(sub(self.origin, b.origin), self.axis)) < EPS
    }
}
// Choose one coordinate for both uses of an edge. Cylinder/cylinder uses
// the common normal of the two axes. For a plane, project its chart's
// horizontal coordinate onto the cylinder along the plane normal.
fn parameter(model: &Model, i: usize, j: usize) -> Option<P> {
    let (a, b) = (model.surfaces[i.min(j)], model.surfaces[i.max(j)]);
    if a.radius > 0. && b.radius > 0. {
        let y = cross(a.axis, b.axis);
        return (norm(y) > 1e-12).then(|| unit(y));
    }
    if a.radius == 0. && b.radius == 0. {
        return None;
    }
    let (plane, wall) = if a.radius == 0. { (a, b) } else { (b, a) };
    let d = dot(wall.axis, plane.axis);
    if d.abs() < 1e-12 {
        return None;
    }
    let u = basis(plane.axis);
    Some(unit(sub(u, mul(plane.axis, dot(u, wall.axis) / d))))
}

#[derive(Clone, Copy)]
struct Chart {
    id: usize,
    center: P,
    u: P,
    v: P,
    z: P,
    width: f64,
    radius: f64,
}
impl Chart {
    fn new(id: usize, s: Surface, width: f64, sign: f64) -> Self {
        let u = mul(basis(s.axis), sign);
        let v = cross(s.axis, u);
        if s.radius == 0. {
            Self {
                id,
                center: mul(s.axis, dot(s.axis, s.origin)),
                u,
                v: s.axis,
                z: v,
                width,
                radius: 0.,
            }
        } else {
            Self {
                id,
                center: radial(s.origin, s.axis),
                u,
                v,
                z: s.axis,
                width: s.radius,
                radius: s.radius,
            }
        }
    }
    fn base(&self, t: f64) -> (P, P, f64) {
        if self.radius == 0. {
            return (
                add(self.center, mul(self.u, self.width * t)),
                self.v,
                self.width,
            );
        }
        let k = 1. / (1. + t * t);
        let n = add(mul(self.u, (1. - t * t) * k), mul(self.v, 2. * t * k));
        (
            add(self.center, mul(n, self.radius)),
            n,
            2. * self.radius * k,
        )
    }
    fn t(&self, p: P) -> f64 {
        let v = sub(p, self.center);
        if self.radius == 0. {
            dot(v, self.u) / self.width
        } else {
            dot(v, self.v) / (self.radius + dot(v, self.u))
        }
    }
    fn cut(&self, face: Surface, base: P) -> Option<(f64, f64)> {
        let d = sub(base, face.origin);
        if face.radius == 0. {
            let k = dot(face.axis, self.z);
            if k.abs() < 1e-12 {
                return None;
            }
            let z = -dot(d, face.axis) / k;
            return Some((z, z));
        }
        let z = cross(self.z, face.axis);
        let den = dot(z, z);
        if den < 1e-24 {
            return None;
        }
        let u = cross(d, face.axis);
        let h = -dot(u, z) / den;
        let v = add(u, mul(z, h));
        let r = face.radius.powi(2);
        let disc = r - dot(v, v);
        if disc < -r * 1e-10 {
            return None;
        }
        let span = if disc.abs() < r * 1e-13 {
            0.
        } else {
            (disc / den).max(0.).sqrt()
        };
        Some((h - span, h + span))
    }
    fn panels(self, model: &Model, extent: f64, out: &mut Vec<Panel>) -> R<()> {
        let cuts = self.events(model)?;
        for pair in cuts.windows(2) {
            let (lo, hi) = (pair[0], pair[1]);
            let (base, n, _) = self.base((lo + hi) * 0.5);
            let mut hits = vec![];
            for (index, &surface) in model.surfaces.iter().enumerate() {
                if index == self.id {
                    continue;
                }
                if let Some((a, b)) = self.cut(surface, base) {
                    hits.push((
                        a,
                        Hit {
                            surface,
                            index,
                            upper: false,
                        },
                    ));
                    if b - a > EPS {
                        hits.push((
                            b,
                            Hit {
                                surface,
                                index,
                                upper: true,
                            },
                        ))
                    }
                }
            }
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            hits.dedup_by(|a, b| (a.0 - b.0).abs() < EPS);
            let mut previous = None;
            for (k, w) in hits.windows(2).enumerate() {
                let p = add(base, mul(self.z, 0.5 * (w[0].0 + w[1].0)));
                if norm(p) > extent {
                    continue;
                }
                let inside = |side: f64| {
                    model.expr.test(&|i| {
                        let (dist, normal) = model.surfaces[i].distance(p);
                        if dist.abs() < EPS {
                            dot(normal, n) * side < 0.
                        } else {
                            dist < 0.
                        }
                    })
                };
                let forward = inside(-1.);
                if forward == inside(1.) {
                    continue;
                }
                if previous == Some((k, forward)) {
                    out.last_mut().unwrap().high = w[1].1;
                } else {
                    out.push(Panel {
                        chart: self,
                        low: w[0].1,
                        high: w[1].1,
                        lo,
                        hi,
                        forward,
                    });
                }
                previous = Some((k + 1, forward));
                if out.len() > 1800 {
                    return Err("Spatial Boolean exceeds the face budget".into());
                }
            }
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
struct Hit {
    surface: Surface,
    index: usize,
    upper: bool,
}
impl Hit {
    fn height(self, c: &Chart, base: P) -> R<f64> {
        let (a, b) = c
            .cut(self.surface, base)
            .ok_or("Trim left its supporting surface")?;
        Ok(if self.upper { b } else { a })
    }
}
pub(super) struct Panel {
    chart: Chart,
    low: Hit,
    high: Hit,
    lo: f64,
    hi: f64,
    forward: bool,
}
impl Panel {
    fn ends(&self, t: f64) -> R<[P; 2]> {
        let (p, _, _) = self.chart.base(t);
        let at = |cut: Hit| -> R<P> { Ok(add(p, mul(self.chart.z, cut.height(&self.chart, p)?))) };
        Ok([at(self.low)?, at(self.high)?])
    }
    // The divergence theorem reduces the volume integral to a sum of
    // signed surface fluxes. The normal is constant along each ruling.
    fn flux(&self) -> R<f64> {
        let h = (self.hi - self.lo) / 2.;
        let delta = std::f64::consts::PI / 512.;
        let mut flux = 0.;
        for k in 1..512 {
            let (s, c) = (delta * k as f64).sin_cos();
            let (p, n, j) = self.chart.base(self.lo + h * (1. - c));
            let width = self.high.height(&self.chart, p)? - self.low.height(&self.chart, p)?;
            if width < -EPS {
                return Err("Unresolved Boolean ordering".into());
            }
            let w = if k % 2 == 0 { 2. } else { 4. };
            flux += w * width * dot(n, p) * j * s;
        }
        Ok(flux * delta * h / 9. * if self.forward { 1. } else { -1. })
    }
}

pub(super) fn build(mut model: Model, origin: P, extent: f64, strict: bool) -> R<Boundary> {
    for s in &mut model.surfaces {
        s.origin = sub(s.origin, origin)
    }
    let mut panels = vec![];
    for (id, &s) in model.surfaces.iter().enumerate() {
        if model.surfaces[..id].iter().any(|&b| s.same(b)) {
            continue;
        }
        Chart::new(id, s, extent, 1.).panels(&model, extent, &mut panels)?;
        if s.radius > 0. {
            Chart::new(id, s, extent, -1.).panels(&model, extent, &mut panels)?
        }
    }
    if panels.is_empty() {
        return Err("Empty Boolean result (disjoint, touching or fully removed)".into());
    }
    sew::join(model, panels, origin, strict)
}

// Sample both uses of an edge identically. Triangulate each ruled panel
// in its monotone chart, never using display samples for STEP or volume.
pub(super) fn mesh(
    s: &Boundary,
    n: usize,
    rot: [P; 3],
    origin: P,
    curved: &mut Vec<bool>,
) -> R<Mesh> {
    let local = |p| rot.map(|u| dot(u, sub(p, origin)));
    let mut result = vec![];
    for (f, p) in s.faces.iter().zip(&s.panels) {
        let mut chains = [vec![], vec![]];
        let mut seams = vec![];
        for &(id, forward) in &f.edges {
            let e = &s.edges[id];
            let mut pts = vec![s.points[e.start]];
            if let Some((rail, a, b)) = &e.span {
                let angle = rail
                    .terms
                    .iter()
                    .map(|(r, _)| {
                        let arg = |v: f64| ((v - r.mid) / r.r).clamp(-1., 1.).asin();
                        arg(*b) - arg(*a)
                    })
                    .fold(0., f64::max);
                let count = (angle * n as f64 / std::f64::consts::FRAC_PI_2)
                    .ceil()
                    .max(2.) as usize;
                for i in 1..count {
                    let k = i as f64 / count as f64;
                    let t = a + (b - a) * 0.5 * (1. - (k * std::f64::consts::PI).cos());
                    pts.push(add(origin, map(rot, rail.at(t))));
                }
            }
            pts.push(s.points[e.end]);
            if !forward {
                pts.reverse()
            }
            let start = p.chart.t(local(pts[0]));
            let end = p.chart.t(local(pts[pts.len() - 1]));
            if (end - start).abs() * p.chart.width < 1e-9 {
                seams.extend(pts);
                continue;
            }
            let upper = (end < start) == p.forward;
            chains[usize::from(upper)].extend(pts.into_iter().map(|q| (p.chart.t(local(q)), q)));
        }
        for chain in &mut chains {
            chain.sort_by(|a, b| a.0.total_cmp(&b.0));
            chain.dedup_by(|a, b| norm(sub(a.1, b.1)) < EPS);
            if chain.len() < 2 {
                return Err("Cannot tessellate Boolean panel".into());
            }
        }
        if p.chart.radius == 0. {
            planar_mesh(chains, f.surface.axis, p.forward, &seams, &mut result);
            curved.resize(result.len(), false);
            continue;
        }
        let [a, b] = chains;
        let (mut i, mut j) = (0, 0);
        while i + 1 < a.len() || j + 1 < b.len() {
            let mut tri = if j + 1 >= b.len() || (i + 1 < a.len() && a[i + 1].0 <= b[j + 1].0) {
                i += 1;
                vec![a[i - 1].1, a[i].1, b[j].1]
            } else {
                j += 1;
                vec![a[i].1, b[j].1, b[j - 1].1]
            };
            if !p.forward {
                tri.reverse()
            }
            if norm(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]))) > 1e-12 {
                if !seams.is_empty() && (i + j == 1 || i + j + 2 == a.len() + b.len()) {
                    split_seam(tri, &seams, &mut result)
                } else {
                    result.push(tri)
                }
            }
        }
        curved.resize(result.len(), true);
    }
    Ok(result)
}

// A planar patch may have a concave trim (for example the inside of a
// slot). Joining the next samples blindly can send a diagonal outside
// the face. Triangulate the monotone polygon with a visibility stack.
// The chain of the middle vertex determines the expected orientation.
fn planar_mesh(chains: [Vec<(f64, P)>; 2], normal: P, forward: bool, seams: &[P], out: &mut Mesh) {
    let [lower, upper] = chains;
    let mut points: Vec<_> = lower
        .into_iter()
        .map(|(t, p)| (t, p, false))
        .chain(upper.into_iter().map(|(t, p)| (t, p, true)))
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut stack: Vec<(P, bool)> = vec![];
    for (_, p, top) in points {
        let last = stack.last().copied();
        let switch = last.is_some_and(|(_, side)| side != top);
        while stack.len() >= 2 {
            let (a, _) = stack[stack.len() - 2];
            let (b, side) = stack[stack.len() - 1];
            let turn = dot(cross(sub(b, a), sub(p, a)), normal) * if side { -1. } else { 1. };
            if !switch && turn <= 1e-12 {
                break;
            }
            if turn.abs() > 1e-12 {
                let tri = if side == forward {
                    vec![p, b, a]
                } else {
                    vec![a, b, p]
                };
                if seams.is_empty() {
                    out.push(tri)
                } else {
                    split_seam(tri, seams, out)
                }
            }
            stack.pop();
        }
        if switch {
            stack.clear();
            stack.extend(last);
        }
        stack.push((p, top));
    }
}

// Vertical sides can meet two or more panels. Keep the intermediate
// vertices in both triangle fans to avoid cracks in the GPU preview.
fn split_seam(tri: Face, seams: &[P], out: &mut Mesh) {
    for i in 0..3 {
        let (a, b, c) = (tri[i], tri[(i + 1) % 3], tri[(i + 2) % 3]);
        let d = sub(b, a);
        let length = norm(d);
        let axis = unit(d);
        let mut chain = vec![(0., a), (length, b)];
        for &q in seams {
            let r = sub(q, a);
            let t = dot(r, axis);
            if t > EPS && t < length - EPS && norm(cross(r, axis)) < EPS {
                chain.push((t, q))
            }
        }
        if chain.len() > 2 {
            chain.sort_by(|a, b| a.0.total_cmp(&b.0));
            chain.dedup_by(|a, b| (a.0 - b.0).abs() < EPS);
            for w in chain.windows(2) {
                out.push(vec![w[0].1, w[1].1, c]);
            }
            return;
        }
    }
    out.push(tri)
}
