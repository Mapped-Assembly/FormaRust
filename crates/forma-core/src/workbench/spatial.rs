//! Boolean arrangement for planes and circular cylinders. First try a section
//! normal perpendicular to the cylinder axes. In each open interval between
//! topology events the boundary consists of moving line segments. Their ends
//! are exact functions of the station. For independent axes or a plane
//! normal to the sweep, use separate ruled charts on each face.
use super::*;
mod charts;
mod events;
mod shell;
mod trim;
pub(crate) use shell::{Boundary, Curve};
const TOL: f64 = 1e-6;
const UNSUP: &str = "Unsupported spatial Boolean";
#[derive(Clone, Copy)]
pub(crate) struct Surface {
    pub origin: P,
    pub axis: P,
    pub radius: f64,
    pub source: Id,
    pub index: usize,
}
#[derive(Clone)]
pub(super) enum Expr {
    Constant(bool),
    Half(usize),
    Toggle(Box<Expr>, Box<Expr>),
    Pair(Mode, Box<Expr>, Box<Expr>),
}
impl Expr {
    pub(super) fn join(self, mode: Mode, b: Self) -> Self {
        Self::Pair(mode, Box::new(self), Box::new(b))
    }
    pub(super) fn test(&self, inside: &impl Fn(usize) -> bool) -> bool {
        match self {
            Self::Constant(b) => *b,
            Self::Half(i) => inside(*i),
            Self::Toggle(a, b) => a.test(inside) ^ b.test(inside),
            Self::Pair(m, a, b) => match m {
                Mode::Cut => a.test(inside) && !b.test(inside),
                Mode::Intersect => a.test(inside) && b.test(inside),
                Mode::Union => a.test(inside) || b.test(inside),
            },
        }
    }
    pub(super) fn shift(&mut self, offset: usize) {
        match self {
            Self::Constant(_) => (),
            Self::Half(i) => *i += offset,
            Self::Pair(_, a, b) | Self::Toggle(a, b) => {
                a.shift(offset);
                b.shift(offset)
            }
        }
    }
}
// At a vertex, take the cone between the two *reversed* edge rays.
// Its membership is one difference of the incident half-spaces. XOR
// all cones: along an edge line the two backward rays cancel except
// between the endpoints. Thus parity flips precisely on the finite
// chords, including at reentrant corners. Calibrate the outside with
// a direction away from all edge lines. No triangulation planes enter
// the arrangement, and all predicates survive subsequent placements.
fn chord_region(sides: &[(Expr, P, P)]) -> R<Expr> {
    // More distinct directions than edges guarantees a transverse one.
    let ray = (0..=sides.len())
        .map(|i| {
            let (s, c) = (std::f64::consts::PI * i as f64 / (sides.len() + 1) as f64).sin_cos();
            [c, s, 0.]
        })
        .find(|&d| sides.iter().all(|(_, n, _)| dot(d, *n).abs() > 1e-6))
        .ok_or(UNSUP)?;
    let far = |n: P| dot(ray, n) < 0.;
    let mut parity = false;
    let mut cones = Vec::with_capacity(sides.len());
    for i in 0..sides.len() {
        let (a, na, incoming) = &sides[(i + sides.len() - 1) % sides.len()];
        let (b, nb, _) = &sides[i];
        let turn = dot(*incoming, *nb);
        if turn.abs() < 1e-12 {
            if dot(*na, *nb) < 0. {
                return Err(UNSUP.into());
            }
            continue;
        }
        let (left, right, nl, nr) = if turn > 0. {
            (b, a, nb, na)
        } else {
            (a, b, na, nb)
        };
        parity ^= far(*nl) && !far(*nr);
        cones.push(left.clone().join(Mode::Cut, right.clone()));
    }
    Ok(cones.into_iter().fold(Expr::Constant(parity), |a, b| {
        Expr::Toggle(Box::new(a), Box::new(b))
    }))
}
#[derive(Clone)]
pub(super) struct Model {
    pub(super) surfaces: Vec<Surface>,
    pub(super) expr: Expr,
}
impl Model {
    // A horizontal slice of a planar-sided loft has the same directed
    // edge rays at every station. Use the original planes in the parity
    // expression, including at reflex corners. No diagonal triangle planes.
    pub(super) fn ruled(id: Id, a: &Face, b: &Face) -> Option<Self> {
        if a.len() != b.len() || !(3..=30).contains(&a.len()) {
            return None;
        }
        let mut surfaces = vec![];
        let mut plane = |origin, axis| {
            let index = surfaces.len();
            surfaces.push(Surface {
                origin,
                axis,
                radius: 0.,
                source: id,
                index,
            });
            Expr::Half(index)
        };
        let mut sides = vec![];
        for i in 0..a.len() {
            let j = (i + 1) % a.len();
            let edge = sub(a[j], a[i]);
            let other = sub(b[j], b[i]);
            if norm(edge) < EPS || norm(other) < EPS || dot(edge, other) <= 0. {
                return None;
            }
            let n = unit(cross(edge, sub(b[i], a[i])));
            if dot(n, other).abs() > 1e-10 {
                return None;
            }
            sides.push((plane(a[i], n), unit(cross(edge, BASIS[2])), unit(edge)));
        }
        let expr = chord_region(&sides)
            .ok()?
            .join(Mode::Intersect, plane(a[0], mul(BASIS[2], -1.)))
            .join(Mode::Intersect, plane(b[0], BASIS[2]));
        Some(Self { surfaces, expr })
    }

    pub(super) fn contains(&self, p: P) -> bool {
        self.expr.test(&|i| {
            let s = self.surfaces[i];
            let v = sub(p, s.origin);
            let z = dot(v, s.axis);
            if s.radius == 0. {
                z <= 0.
            } else {
                let r = sub(v, mul(s.axis, z));
                dot(r, r) <= s.radius * s.radius
            }
        })
    }

    pub(super) fn from(body: &Body) -> R<Self> {
        if let Some(b) = &body.spatial {
            return Ok(b.model.clone());
        }
        if let Some(model) = &body.ruled {
            return Ok(model.clone());
        }
        let s = body.shape.as_ref().ok_or(UNSUP)?;
        Self::section(s, body.id)
    }
    pub(super) fn section(s: &kernel::Solid, id: Id) -> R<Self> {
        let mut surfaces = vec![];
        let mut surface = |origin: P, axis: P, radius: f64| {
            let index = surfaces.len();
            surfaces.push(Surface {
                origin: s.world(origin),
                axis: map(s.axes, axis),
                radius,
                source: id,
                index,
            });
            Expr::Half(index)
        };
        let mut result: Option<Expr> = None;
        if s.layers
            .iter()
            .flat_map(|l| &l.loops)
            .map(Vec::len)
            .sum::<usize>()
            > 128
        {
            return Err(UNSUP.into());
        }
        for layer in &s.layers {
            let mut profile: Option<Expr> = None;
            for group in kernel::cap_groups(&layer.loops) {
                let mut wire: Option<Expr> = None;
                for (hole, w) in group.into_iter().enumerate() {
                    let e = w[0];
                    let full = e.center.filter(|&c| {
                        w.iter().all(|q| {
                            q.center.is_some_and(|p| norm(sub(p, c)) < 1e-9)
                                && (q.radius() - e.radius()).abs() < 1e-9
                                && q.ccw == e.ccw
                        })
                    });
                    let contour = if let Some(c) = full {
                        surface(c, BASIS[2], e.radius())
                    } else {
                        // Replacing an arc by its chord toggles membership
                        // exactly in the circular segment between them. The
                        // original contour has been validated for simplicity
                        // and all arcs are at most a half-turn.
                        let mut sides = Vec::with_capacity(w.len());
                        let mut convex = true;
                        let mut segments = vec![];
                        for q in w {
                            let right = unit(cross(sub(q.b, q.a), BASIS[2]));
                            let n = if hole == 0 { right } else { mul(right, -1.) };
                            convex &= w.iter().all(|p| dot(sub(p.a, q.a), n) <= EPS);
                            let side = surface(q.a, n, 0.);
                            if let Some(center) = q.center {
                                let disc = surface(center, BASIS[2], q.radius());
                                // A CCW arc lies to the right of the directed chord.
                                let mode = if q.ccw == (hole == 0) {
                                    Mode::Cut
                                } else {
                                    Mode::Intersect
                                };
                                segments.push(disc.join(mode, side.clone()));
                            }
                            sides.push((side, n, unit(sub(q.b, q.a))));
                        }
                        let mut shape = if convex {
                            sides
                                .into_iter()
                                .map(|s| s.0)
                                .reduce(|a, b| a.join(Mode::Intersect, b))
                                .ok_or(UNSUP)?
                        } else {
                            chord_region(&sides)?
                        };
                        for segment in segments {
                            shape = Expr::Toggle(Box::new(shape), Box::new(segment))
                        }
                        shape
                    };
                    wire = Some(match wire {
                        None => contour,
                        Some(a) => a.join(Mode::Cut, contour),
                    });
                }
                let w = wire.ok_or(UNSUP)?;
                profile = Some(match profile {
                    None => w,
                    Some(p) => p.join(Mode::Union, w),
                });
            }
            let band = profile
                .ok_or(UNSUP)?
                .join(
                    Mode::Intersect,
                    surface([0., 0., layer.lo], [0., 0., -1.], 0.),
                )
                .join(Mode::Intersect, surface([0., 0., layer.hi], BASIS[2], 0.));
            result = Some(match result {
                None => band,
                Some(r) => r.join(Mode::Union, band),
            });
        }
        Ok(Self {
            surfaces,
            expr: result.ok_or(UNSUP)?,
        })
    }
    fn normal(&self) -> R<P> {
        let axes: Vec<_> = self
            .surfaces
            .iter()
            .filter(|s| s.radius > 0.)
            .map(|s| s.axis)
            .collect();
        let mut best = 0.;
        let mut y = [0.; 3];
        for i in 0..32 {
            let x = (i as f64 + 0.5) * 2.399963;
            let mut v = unit([x.cos(), x.sin(), i as f64 / 16. - 1.]);
            if let Some(&a) = axes.first() {
                v = cross(a, v);
                for &b in &axes {
                    if norm(cross(a, b)) > 1e-10 {
                        v = cross(a, b);
                        break;
                    }
                }
                if norm(v) < 1e-10 {
                    continue;
                }
                v = unit(v);
            }
            if axes.iter().any(|&a| dot(v, a).abs() > 1e-11) {
                return Err(UNSUP.into());
            }
            let score = self
                .surfaces
                .iter()
                .map(|s| norm(cross(s.axis, v)))
                .fold(1., f64::min);
            if score > best {
                best = score;
                y = v
            }
        }
        if best < 1e-6 {
            return Err(UNSUP.into());
        }
        Ok(y)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Root {
    mid: f64,
    r: f64,
}
impl Root {
    fn at(self, t: f64) -> f64 {
        let u = (t - self.mid).abs();
        if (u - self.r).abs() <= 8. * f64::EPSILON * (1. + self.mid.abs() + self.r) {
            0.
        } else {
            ((self.r - u) * (self.r + u)).max(0.).sqrt()
        }
    }
    fn active(self, t: f64) -> bool {
        (t - self.mid).abs() < self.r
    }
}
#[derive(Clone, Copy)]
struct Line {
    n: P,
    base: f64,
    slope: f64,
    root: Option<Root>,
    face: usize,
}
impl Line {
    fn at(self, t: f64) -> f64 {
        self.base + self.slope * t + self.root.map_or(0., |r| r.at(t))
    }
}
// Intersection of two moving supports. Each circular half-wall contributes
// a signed square root. Equal roots combine into one conic.
#[derive(Clone)]
struct Rail {
    p: P,
    v: P,
    terms: Vec<(Root, P)>,
}
impl Rail {
    fn at(&self, t: f64) -> P {
        self.terms
            .iter()
            .fold(add(self.p, mul(self.v, t)), |p, (r, a)| {
                add(p, mul(*a, r.at(t)))
            })
    }
    fn between(a: Line, b: Line, y: P) -> Option<Self> {
        let det = dot(y, cross(a.n, b.n));
        if det.abs() < 1e-10 {
            return None;
        }
        let u = mul(cross(b.n, y), 1. / det);
        let v = mul(cross(y, a.n), 1. / det);
        let mut terms: Vec<(Root, P)> = vec![];
        for (line, d) in [(a, u), (b, v)] {
            if let Some(r) = line.root {
                if let Some((_, p)) = terms.iter_mut().find(|(k, _)| *k == r) {
                    *p = add(*p, d)
                } else {
                    terms.push((r, d))
                }
            }
        }
        Some(Self {
            p: add(mul(u, a.base), mul(v, b.base)),
            v: add(y, add(mul(u, a.slope), mul(v, b.slope))),
            terms,
        })
    }
}
struct Strip {
    face: usize,
    forward: bool,
    lo: f64,
    hi: f64,
    a: Rail,
    b: Rail,
}
impl Strip {
    fn at(&self, t: f64) -> [P; 2] {
        [self.a.at(t), self.b.at(t)]
    }
}
struct Sweep<'a> {
    model: &'a Model,
    lines: Vec<Line>,
    y: P,
    origin: P,
    extent: f64,
}
impl Sweep<'_> {
    fn strips(&self, lo: f64, hi: f64, out: &mut Vec<Strip>) -> R<()> {
        let t = (lo + hi) * 0.5;
        let active: Vec<_> = self
            .lines
            .iter()
            .copied()
            .filter(|l| l.root.is_none_or(|r| r.active(t)))
            .collect();
        for (i, &line) in active.iter().enumerate() {
            let tangent = cross(self.y, line.n);
            let mut hits = vec![];
            for &other in &active {
                if let Some(rail) = Rail::between(line, other, self.y) {
                    hits.push((dot(rail.at(t), tangent), rail))
                }
            }
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            hits.dedup_by(|a, b| (a.0 - b.0).abs() < EPS);
            let start = out.len();
            for pair in hits.windows(2) {
                let a = &pair[0].1;
                let b = &pair[1].1;
                let mid = mul(add(a.at(t), b.at(t)), 0.5);
                if norm(mid) > self.extent {
                    continue;
                }
                // Own coincident supports once. Symbolic sidedness avoids
                // an arbitrary probe distance through a thin web.
                if active[..i].iter().any(|l| {
                    norm(cross(l.n, line.n)) < 1e-10 && (dot(l.n, mid) - l.at(t)).abs() < EPS
                }) {
                    continue;
                }
                let inside = |sign: f64| {
                    self.model.expr.test(&|index| {
                        let s = self.model.surfaces[index];
                        let mut d = sub(mid, sub(s.origin, self.origin));
                        let dist = if s.radius > 0. {
                            d = sub(d, mul(s.axis, dot(d, s.axis)));
                            norm(d) - s.radius
                        } else {
                            d = s.axis;
                            dot(sub(mid, sub(s.origin, self.origin)), s.axis)
                        };
                        if dist.abs() < EPS {
                            dot(d, line.n) * sign < 0.
                        } else {
                            dist < 0.
                        }
                    })
                };
                let forward = inside(-1.);
                if forward == inside(1.) {
                    continue;
                }
                // Remove splits at the extension of an inactive surface,
                // such as a cutter wall beyond its end cap.
                if let Some(last) = out[start..].last_mut() {
                    let end = if forward { &mut last.b } else { &mut last.a };
                    if last.forward == forward && norm(sub(end.at(t), a.at(t))) < EPS {
                        *end = b.clone();
                        continue;
                    }
                }
                let (a, b) = if forward { (a, b) } else { (b, a) };
                out.push(Strip {
                    face: line.face,
                    forward,
                    lo,
                    hi,
                    a: a.clone(),
                    b: b.clone(),
                });
                if out.len() > 1800 {
                    return Err("Spatial Boolean exceeds the face budget".into());
                }
            }
        }
        Ok(())
    }
}
pub(super) fn boolean(a: &Body, b: &Body, mode: Mode, strict: bool) -> R<Boundary> {
    let mut model = Model::from(a)?;
    let mut right = Model::from(b)?;
    right.expr.shift(model.surfaces.len());
    model.expr = model.expr.join(mode, right.expr);
    model.surfaces.extend(right.surfaces);
    if model.surfaces.len() > 32 {
        return Err(UNSUP.into());
    }

    let origin = mul(add(centre(a.bounds), centre(b.bounds)), 0.5);
    let extent = [a, b]
        .iter()
        .map(|p| norm(sub(centre(p.bounds), origin)) + norm(sub(p.bounds[1], p.bounds[0])))
        .fold(0., f64::max);
    let Ok(y) = model.normal() else {
        return charts::build(model, origin, extent, strict);
    };
    let mut lines: Vec<Line> = vec![];
    for (face, s) in model.surfaces.iter().enumerate() {
        let p = sub(s.origin, origin);
        let k = dot(s.axis, y);
        if s.radius == 0. {
            let d = sub(s.axis, mul(y, k));
            lines.push(Line {
                face,
                n: unit(d),
                base: dot(p, s.axis) / norm(d),
                slope: -k / norm(d),
                root: None,
            })
        } else {
            let mut root = Root {
                mid: dot(p, y),
                r: s.radius,
            };
            for old in lines.iter().filter_map(|l| l.root) {
                if (old.mid - root.mid).abs() < 1e-10 && (old.r - root.r).abs() < 1e-10 {
                    root = old;
                    break;
                }
            }
            for sign in [-1., 1.] {
                let n = mul(unit(cross(y, s.axis)), sign);
                lines.push(Line {
                    face,
                    n,
                    base: dot(n, p),
                    slope: 0.,
                    root: Some(root),
                })
            }
        }
    }
    let sweep = Sweep {
        model: &model,
        lines,
        origin,
        extent,
        y,
    };
    let mut strips = vec![];
    // Many concave profiles exhaust the global station budget on
    // crossings between extended planes far from their trimmed faces.
    // Try the independent, budgeted per-face arrangement in that case.
    let Some(events) = sweep.events() else {
        return charts::build(model, origin, extent, strict);
    };
    for pair in events.windows(2) {
        sweep.strips(pair[0], pair[1], &mut strips)?
    }
    if strips.is_empty() {
        return Err("Empty Boolean result (disjoint, touching or fully removed)".into());
    }
    Boundary::stitch(model, origin, y, strips, strict)
}

// The common normal of two skew full cylinders touches both walls at
// one point only if its feet lie between both pairs of end caps.
pub(super) fn touching(a: &Body, b: &Body) -> bool {
    if let (Some(x), Some(y)) = (&a.shape, &b.shape) {
        if x.contacts(y) {
            return true;
        }
    }
    fn axis(body: &Body) -> Option<(P, P, f64, f64)> {
        let s = body.shape.as_ref()?;
        let [l] = s.layers.as_slice() else {
            return None;
        };
        let [w] = l.loops.as_slice() else { return None };
        let c = w[0].center?;
        let r = w[0].radius();
        if !w
            .iter()
            .all(|e| e.center == Some(c) && (e.radius() - r).abs() < EPS)
        {
            return None;
        }
        Some((s.world([c[0], c[1], l.lo]), s.axes[2], l.hi - l.lo, r))
    }
    let (Some((p, u, h, r)), Some((q, v, k, s))) = (axis(a), axis(b)) else {
        return false;
    };
    let n = cross(u, v);
    let d = sub(q, p);
    let nn = dot(n, n);
    if nn < 1e-16 {
        return false;
    }
    let a = dot(cross(d, v), n) / nn;
    let b = dot(cross(d, u), n) / nn;
    (0. ..=h).contains(&a)
        && (0. ..=k).contains(&b)
        && (dot(d, n).abs() / nn.sqrt() - r - s).abs() < EPS
}
