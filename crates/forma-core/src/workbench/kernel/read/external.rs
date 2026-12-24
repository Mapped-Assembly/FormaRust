//! STEP files from independent B-spline exporters. Decode geometry
//! through references and verify edge uses, not the writer's entity IDs.
use super::*;
use crate::workbench::spline::{
    sheet::{Axis, Surface, Trim},
    Patch,
};
type U = [f64; 2];
const BAD: &str = "Inconsistent STEP spline boundary";
const TOL: f64 = 1e-6;
fn normalize(a: &Axis, t: f64) -> f64 {
    let k = &a.knots;
    let lo = k[a.degree];
    (t - lo) / (k[k.len() - 1 - a.degree] - lo)
}
fn close(a: U, b: U) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-8
}
struct Segment2 {
    start: U,
    end: U,
    handle: Option<P>,
}
struct FaceReader<'a, 'b> {
    model: &'a Model<'b>,
    sid: Index,
    surface: &'a Surface,
    patch: Patch,
    remaining: usize,
}
impl FaceReader<'_, '_> {
    fn uv(&self, x: f64, y: f64) -> R<U> {
        let u = normalize(&self.surface.u, x);
        let v = normalize(&self.surface.v, y);
        if !(-1e-9..=1. + 1e-9).contains(&u) || !(-1e-9..=1. + 1e-9).contains(&v) {
            return Err(BAD.into());
        }
        Ok([u.clamp(0., 1.), v.clamp(0., 1.)])
    }
    fn vertex(&self, id: Index) -> R<P> {
        self.model.point(
            self.model.get(id, "VERTEX_POINT")?.id(0)?,
            "CARTESIAN_POINT",
        )
    }
    fn line(&self, e: &Entity, t: f64) -> R<U> {
        let [x, y] = self.model.uv_point(e.id(0)?)?;
        let vector = self.model.get(e.id(1)?, "VECTOR")?;
        let magnitude = number(
            vector
                .raw
                .rsplit_once(',')
                .ok_or(BAD)?
                .1
                .trim_end_matches(')'),
        )?;
        let d = self
            .model
            .get(vector.id(0)?, "DIRECTION")?
            .raw
            .rsplit_once('(')
            .ok_or(BAD)?
            .1
            .trim_end_matches(')');
        let (a, b) = d.split_once(',').ok_or(BAD)?;
        let (a, b) = (number(a)?, number(b)?);
        let f = t * magnitude / a.hypot(b);
        self.uv(x + f * a, y + f * b)
    }
    fn segment(&mut self, edge: &Entity, forward: bool) -> R<Segment2> {
        let m = self.model;
        let geom = m.get(edge.id(2)?, "")?;
        let seam = geom.kind == "SEAM_CURVE";
        if !edge.sense()?
            || !(seam || geom.kind == "SURFACE_CURVE")
            || geom.refs.len() != if seam { 3 } else { 2 }
            || !geom.raw.ends_with(".PCURVE_S1.)")
        {
            return Err(BAD.into());
        }
        let pc = m.get(geom.id(if seam && !forward { 2 } else { 1 })?, "PCURVE")?;
        if pc.id(0)? != self.sid {
            return Err(BAD.into());
        }
        let rep = m.get(pc.id(1)?, "DEFINITIONAL_REPRESENTATION")?;
        let uv = m.get(rep.id(0)?, "")?;
        let spatial = m.bspline(m.get(geom.id(0)?, "")?, false)?;
        let [lo, hi] = spatial.domain();
        if norm(sub(spatial.point(lo), self.vertex(edge.id(0)?)?)) > TOL
            || norm(sub(spatial.point(hi), self.vertex(edge.id(1)?)?)) > TOL
        {
            return Err(BAD.into());
        }
        let mut s = if uv.kind == "LINE" {
            Segment2 {
                start: self.line(uv, lo)?,
                end: self.line(uv, hi)?,
                handle: None,
            }
        } else {
            let curve = m.bspline(uv, true)?;
            let n = curve.poles.len();
            if !(2..=3).contains(&n)
                || curve.degree + 1 != n
                || curve.knots[..n].iter().any(|&x| x != curve.knots[0])
                || curve.knots[n..].iter().any(|&x| x != curve.knots[n])
            {
                return Err(BAD.into());
            }
            let [x, y, _, w] = curve.poles[0];
            let [u, v, _, z] = curve.poles[n - 1];
            if (w - z).abs() > 1e-10 {
                return Err(BAD.into());
            }
            let handle = if n == 3 {
                let [a, b, _, r] = curve.poles[1];
                let [a, b] = self.uv(a, b)?;
                Some([a, b, r / w])
            } else {
                None
            };
            Segment2 {
                start: self.uv(x, y)?,
                end: self.uv(u, v)?,
                handle,
            }
        };
        // Each nonempty 3D knot span must track the corresponding UV lift.
        for pair in spatial.knots.windows(2) {
            if pair[0] < lo || pair[1] > hi || pair[0] == pair[1] {
                continue;
            }
            let samples = 2 * spatial.degree + 8;
            for i in 0..=samples {
                self.remaining = self.remaining.checked_sub(1).ok_or(BAD)?;
                let t = (pair[0] + (pair[1] - pair[0]) * i as f64 / samples as f64).clamp(lo, hi);
                let f = (t - lo) / (hi - lo);
                let uv: U = if let Some([x, y, w]) = s.handle {
                    let a = (1. - f).powi(2);
                    let b = 2. * f * (1. - f) * w;
                    let c = f * f;
                    std::array::from_fn(|k| {
                        (a * s.start[k] + b * [x, y][k] + c * s.end[k]) / (a + b + c)
                    })
                } else {
                    std::array::from_fn(|k| s.start[k] + f * (s.end[k] - s.start[k]))
                };
                let err = norm(sub(self.patch.jet(uv[0], uv[1])[0], spatial.point(t)));
                if !err.is_finite() || err > TOL {
                    return Err(BAD.into());
                }
            }
        }
        if !forward {
            std::mem::swap(&mut s.start, &mut s.end)
        }
        Ok(s)
    }
    fn wire(&mut self, bound: &Entity, id: Id) -> R<Option<Trim>> {
        let m = self.model;
        if !matches!(bound.kind, "FACE_OUTER_BOUND" | "FACE_BOUND") || bound.refs.len() != 1 {
            return Err(BAD.into());
        }
        let wire = m.get(bound.id(0)?, "EDGE_LOOP")?;
        if !(3..=128).contains(&wire.refs.len()) {
            return Err(BAD.into());
        }
        let mut uses = vec![];
        let mut seam = BTreeMap::<Index, i32>::new();
        for &k in &wire.refs {
            let oe = m.get(k, "ORIENTED_EDGE")?;
            let edge = m.get(oe.id(0)?, "EDGE_CURVE")?;
            let forward = oe.sense()?;
            if m.get(edge.id(2)?, "")?.kind == "SEAM_CURVE" {
                *seam.entry(oe.id(0)?).or_default() += if forward { 1 } else { -1 };
            }
            let (a, b) = (
                edge.id(usize::from(!forward))?,
                edge.id(usize::from(forward))?,
            );
            uses.push((a, b, self.segment(edge, forward)?))
        }
        if seam.values().any(|x| *x != 0) {
            return Err(BAD.into());
        }
        let mut area = 0.;
        for ((_, b, s), (a, _, next)) in uses.iter().zip(uses.iter().cycle().skip(1)) {
            if a != b || !close(s.end, next.start) {
                return Err(BAD.into());
            }
            area += s.start[0] * s.end[1] - s.start[1] * s.end[0];
        }
        let rim = uses.len() == 4
            && uses.iter().all(|(_, _, s)| {
                s.handle.is_none() && s.start.iter().all(|&x| x.min(1. - x) < 1e-9)
            })
            && (area.abs() - 2.).abs() < 1e-8;
        if (area > 0.) == bound.sense()? && rim {
            return Ok(None);
        }
        if rim || bound.kind == "FACE_OUTER_BOUND" || (area > 0.) == bound.sense()? {
            return Err(BAD.into());
        }
        let points = uses.iter().map(|x| x.2.start).collect();
        let mut handles: Vec<_> = uses.iter().map(|x| x.2.handle).collect();
        if handles.iter().all(Option::is_none) {
            handles.clear()
        }
        Ok(Some(Trim {
            id,
            points,
            handles,
        }))
    }
}
impl Model<'_> {
    pub(super) fn external_face(&self, face: &Entity) -> R<Surface> {
        if !face.sense()? || !(2..=14).contains(&face.refs.len()) {
            return Err(BAD.into());
        }
        let sid = *face.refs.last().ok_or(BAD)?;
        let mut s = self.support(self.get(sid, "")?)?;
        let mut r = FaceReader {
            model: self,
            sid,
            surface: &s,
            patch: s.patch()?,
            remaining: 50000,
        };
        let mut rim = 0;
        let mut holes = vec![];
        for &b in &face.refs[..face.refs.len() - 1] {
            if let Some(w) = r.wire(self.get(b, "")?, holes.len() as Id + 1)? {
                holes.push(w)
            } else {
                rim += 1
            }
        }
        if rim != 1 {
            return Err(BAD.into());
        }
        s.trims = holes;
        Ok(s)
    }
}
