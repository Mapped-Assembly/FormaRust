//! Intersect finite solids in their own surface charts. Retain the sign
//! expression across edits, independently of every preview and fitted edge.
use super::*;
use crate::workbench::spatial::{Expr, Model};
mod curves;
mod loft;
mod measure;
mod topology;
mod wrapped;
const BAD: &str = "Unresolved freeform intersection or degenerate contact";
const MAX_SUPPORTS: usize = 96;
const LIMIT: &str = "Freeform arrangement exceeds the workbench budget";
const SNAP: f64 = 2e-7;
#[derive(Clone)]
pub(crate) struct Support {
    pub origin: P,
    pub axes: [P; 3],
    pub radius: f64,
    pub sheet: Option<Patch>,
    affine: bool,
    pub id: Id,
    pub index: usize,
}
fn axes(z: P) -> [P; 3] {
    let x = unit(cross(if z[0].abs() < 0.8 { BASIS[0] } else { BASIS[1] }, z));
    [x, cross(z, x), z]
}
impl Support {
    fn local(&self, p: P) -> P {
        self.axes.map(|u| dot(sub(p, self.origin), u))
    }
    pub(crate) fn world(&self, p: P) -> P {
        add(self.origin, map(self.axes, p))
    }
    fn range(&self) -> [P; 2] {
        let p = self.sheet.as_ref().unwrap();
        let a = p.net[0][0];
        let b = p.net.last().unwrap().last().unwrap();
        [[a[0], a[1], 0.], [b[0], b[1], 0.]]
    }
    // Extend past a chart boundary only for finding a crossing. The
    // original wall half-spaces exclude that extension from the result.
    fn height(&self, mut q: P) -> R<P> {
        let [a, b] = self.range();
        let mut outside = [false; 2];
        for i in 0..2 {
            outside[i] = q[i] < a[i] - 1e-10 || q[i] > b[i] + 1e-10;
            q[i] = q[i].clamp(a[i], b[i]);
        }
        let patch = self.sheet.as_ref().unwrap();
        // An affine XY parameterization needs no inverse solve. This is
        // common in the inner quadrature loop and avoids constructing jets
        // for coordinates whose derivatives are constant.
        let mut h = if self.affine {
            let (w, d) = (b[0] - a[0], b[1] - a[1]);
            let (_, u, du) = patch.u.jet((q[0] - a[0]) / w);
            let (_, v, dv) = patch.v.jet((q[1] - a[1]) / d);
            let mut result = [0.; 3];
            for (i, row) in patch.net.iter().enumerate() {
                for (j, pt) in row.iter().enumerate() {
                    result[0] += du[i] * v[j] * pt[2];
                    result[1] += u[i] * dv[j] * pt[2];
                    result[2] += u[i] * v[j] * pt[2];
                }
            }
            [result[0] / w, result[1] / d, result[2]]
        } else {
            patch.height(q)?
        };
        for i in 0..2 {
            if outside[i] {
                h[i] = 0.
            }
        }
        Ok(h)
    }
    fn field(&self, p: P) -> R<(f64, P)> {
        let q = self.local(p);
        if self.sheet.is_some() {
            let [x, y, h] = self.height(q)?;
            return Ok((q[2] - h, map(self.axes, [-x, -y, 1.])));
        }
        if self.radius > 0. {
            let d = q[0].hypot(q[1]);
            return Ok((
                d - self.radius,
                if d > 1e-15 {
                    map(self.axes, [q[0] / d, q[1] / d, 0.])
                } else {
                    [0.; 3]
                },
            ));
        }
        Ok((q[2], self.axes[2]))
    }
    fn value(&self, p: P) -> R<f64> {
        Ok(self.field(p)?.0)
    }
    fn same(&self, s: &Self) -> Option<bool> {
        if self.sheet.is_some() || s.sheet.is_some() {
            let (a, b) = (self.sheet.as_ref()?, s.sheet.as_ref()?);
            return (a.net == b.net
                && a.u.knots == b.u.knots
                && a.v.knots == b.v.knots
                && norm(sub(self.origin, s.origin)) < 1e-10
                && self
                    .axes
                    .iter()
                    .zip(s.axes)
                    .all(|(&x, y)| norm(sub(x, y)) < 1e-12))
            .then_some(true);
        }
        let z = self.axes[2];
        if norm(cross(z, s.axes[2])) > 1e-12 || (self.radius - s.radius).abs() > 1e-10 {
            return None;
        }
        let d = sub(self.origin, s.origin);
        if self.radius > 0. {
            (norm(cross(z, d)) < 1e-10).then_some(true)
        } else {
            (dot(z, d).abs() < 1e-10).then_some(dot(z, s.axes[2]) > 0.)
        }
    }
}

#[derive(Clone)]
pub(in crate::workbench) struct Program {
    surfaces: Vec<Support>,
    expr: Expr,
    // A conservative enclosing ball for computing finite spans on planes.
    center: P,
    radius: f64,
}
impl Program {
    // Replace each edge's infinite vertical plane by the exact graph of
    // its normal displacement. Translation along the edge only extends
    // its finite chart. The original section expression trims reflex corners.
    pub(in crate::workbench) fn bent(
        id: Id,
        w: &kernel::Loop,
        travel: P,
        bend: f64,
    ) -> Option<Self> {
        if w.len() > 28 || w.iter().any(|e| e.center.is_some()) {
            return None;
        }
        let height = travel[2];
        let model = Model::section(&kernel::Solid::extrude(w.clone(), height).ok()?, id).ok()?;
        let middle = add(mul(travel, 0.5), [2. * bend, 0., 0.]);
        let extent = norm(travel) + norm(middle);
        let mut surfaces = vec![];
        for (index, s) in model.surfaces.iter().enumerate() {
            let mut surface = Support {
                origin: s.origin,
                axes: axes(s.axis),
                radius: 0.,
                sheet: None,
                affine: false,
                id,
                index,
            };
            if let Some(edge) = w.get(index) {
                let x = unit(sub(edge.b, edge.a));
                let z = cross(x, BASIS[2]);
                if dot(z, s.axis) < 1. - 1e-10 {
                    return None;
                }
                let h = dot(middle, z);
                let end = dot(travel, z);
                if h.abs() > 1e-12 || end.abs() > 1e-12 {
                    surface.axes = [x, BASIS[2], z];
                    surface.sheet = Some(Patch {
                        u: Spline {
                            degree: 1,
                            knots: vec![0., 0., 1., 1.],
                        },
                        v: Spline {
                            degree: 2,
                            knots: vec![0., 0., 0., 1., 1., 1.],
                        },
                        net: [-extent, norm(sub(edge.b, edge.a)) + extent]
                            .map(|u| {
                                vec![
                                    [u, 0., 0., 1.],
                                    [u, height / 2., h, 1.],
                                    [u, height, end, 1.],
                                ]
                            })
                            .to_vec(),
                        steps: 16,
                    });
                    surface.affine = true;
                }
            }
            surfaces.push(surface)
        }
        let center = w[0].a;
        let radius = extent + w.iter().map(|e| norm(sub(e.a, center))).fold(0., f64::max);
        Some(Self {
            surfaces,
            expr: model.expr,
            center,
            radius,
        })
    }

    fn from(b: &Body) -> R<Self> {
        if let Some(p) = &b.program {
            return Ok(p.clone());
        }
        let roof = match &b.patch {
            Some((Skin::Roof(p), s)) => Some((p, s)),
            None => None,
            _ => return Err(BAD.into()),
        };
        let m = if let Some((_, s)) = roof {
            Model::section(s, b.id)?
        } else {
            Model::from(b)?
        };
        let mut surfaces = m
            .surfaces
            .into_iter()
            .map(|s| Support {
                origin: s.origin,
                axes: axes(s.axis),
                radius: s.radius,
                sheet: None,
                affine: false,
                id: s.source,
                index: s.index,
            })
            .collect::<Vec<_>>();
        let mut center = centre(b.bounds);
        let mut radius = norm(sub(b.bounds[1], b.bounds[0])).max(1.);
        if let Some((p, s)) = roof {
            // The last predicate of the stock is its upper plane.
            let top = surfaces.last_mut().ok_or(BAD)?;
            if dot(top.axes[2], s.axes[2]) < 0.999999 {
                return Err(BAD.into());
            }
            top.axes = s.axes;
            top.origin = s.origin;
            top.sheet = Some(p.clone());
            let [a, b] = top.range();
            top.affine = p.net.len() == p.u.degree + 1
                && p.net[0].len() == p.v.degree + 1
                && p.net.iter().enumerate().all(|(i, row)| {
                    row.iter().enumerate().all(|(j, q)| {
                        q[3] == p.net[0][0][3]
                            && (q[0] - a[0] - (b[0] - a[0]) * i as f64 / p.u.degree as f64).abs()
                                < 1e-12
                            && (q[1] - a[1] - (b[1] - a[1]) * j as f64 / p.v.degree as f64).abs()
                                < 1e-12
                    })
                });
            center = s.world(mul(add(a, b), 0.5));
            radius = norm(sub(b, a)).max(1.);

            for &[x, y, z, _] in p.net.iter().flatten() {
                radius = radius.max(norm(sub(s.world([x, y, z]), center)));
            }
        }
        Ok(Self {
            surfaces,
            expr: m.expr,
            center,
            radius,
        })
    }
    /// Evaluate the original fields before any curve fitting or mesh sampling.
    pub(in crate::workbench) fn contains(&self, point: P) -> bool {
        let mut signs = [false; MAX_SUPPORTS];
        for (s, inside) in self.surfaces.iter().zip(&mut signs) {
            let Ok(value) = s.value(point) else {
                return false;
            };
            *inside = value <= 0.;
        }
        self.expr.test(&|i| signs[i])
    }
    pub(in crate::workbench) fn join(a: &Body, b: &Body, mode: Mode) -> R<Self> {
        let (mut x, mut y) = (Self::from(a)?, Self::from(b)?);
        if x.surfaces.len() + y.surfaces.len() > MAX_SUPPORTS {
            return Err(LIMIT.into());
        }
        y.expr.shift(x.surfaces.len());
        x.surfaces.extend(y.surfaces);
        x.expr = x.expr.join(mode, y.expr);
        x.radius = x.radius.max(norm(sub(x.center, y.center)) + y.radius);
        Ok(x)
    }
    pub(in crate::workbench) fn align(&mut self, rot: [P; 3], offset: P) {
        self.center = add(map(rot, self.center), offset);
        for s in &mut self.surfaces {
            s.origin = add(map(rot, s.origin), offset);
            s.axes = s.axes.map(|p| map(rot, p));
        }
    }
    pub(in crate::workbench) fn solve(&self) -> R<(Skin, kernel::Solid)> {
        let mut supports = Vec::<Support>::new();
        let mut aliases = vec![];
        for s in &self.surfaces {
            if let Some(pair) = supports
                .iter()
                .enumerate()
                .find_map(|(i, f)| s.same(f).map(|sense| (i, sense)))
            {
                aliases.push(pair);
            } else {
                aliases.push((supports.len(), true));
                supports.push(s.clone());
            }
        }
        let count = supports.len();
        if count > 36 {
            return Err(LIMIT.into());
        }
        // Split each periodic cylinder into two open parameter charts.
        // The seam is internal and never changes the material predicate.
        let mut seam = vec![None; count];
        for (i, slot) in seam.iter_mut().enumerate() {
            if supports[i].radius > 0. {
                let s = &supports[i];
                let plane = Support {
                    origin: s.origin,
                    axes: axes(s.axes[1]),
                    radius: 0.,
                    sheet: None,
                    affine: false,
                    id: s.id,
                    index: s.index,
                };
                *slot = Some(supports.len());
                supports.push(plane)
            }
        }
        let scene = Scene {
            supports,
            expr: &self.expr,
            aliases,
            count,
            seam,
            center: self.center,
            radius: self.radius,
        };
        let result = scene.build()?;
        Ok((
            Skin::Arrangement(Box::new(result)),
            kernel::Solid {
                axes: BASIS,
                origin: [0.; 3],
                layers: vec![],
            },
        ))
    }
}

struct Scene<'a> {
    supports: Vec<Support>,
    expr: &'a Expr,
    aliases: Vec<(usize, bool)>,
    count: usize,
    seam: Vec<Option<usize>>,
    center: P,
    radius: f64,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Side {
    index: usize,
    up: bool,
    second: bool,
}
struct Span {
    a: P,
    b: P,
    sides: [Side; 2],
}
pub(crate) struct Edge {
    pub net: Vec<P>,
    pub ends: [usize; 2],
}
type Ring = Vec<(usize, bool)>;
pub(crate) struct Panel {
    pub surface: usize,
    pub up: bool,
    pub second: bool,
    pub rings: Vec<Ring>,
}
pub(crate) struct Boundary {
    pub supports: Vec<Support>,
    pub points: Vec<P>,
    pub edges: Vec<Edge>,
    pub faces: Vec<Panel>,
    pub sources: Vec<Id>,
    pub volume: f64,
    pub shells: Vec<Vec<usize>>,
    pub holes: Vec<Vec<Vec<usize>>>,
}
