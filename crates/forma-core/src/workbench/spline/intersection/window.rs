//! Trim a rational graph against finite planar and cylindrical walls. Keep
//! the oriented XY arrangement so a later operation never clips a mesh.
use super::*;
use kernel::{Edge, Solid};

pub(crate) struct Window {
    pub sheet: Patch,
    pub sources: Vec<Id>,
    pub volume: f64,
    pub count: usize,
    pub loops: usize,
}
fn graph(body: &Body) -> Option<(&Patch, &Solid, Vec<Id>)> {
    match body.patch.as_ref()? {
        (Skin::Roof(p), s) => Some((p, s, vec![body.id])),
        (Skin::Window(w), s) => Some((&w.sheet, s, w.sources.clone())),
        _ => None,
    }
}

pub(super) fn clip(a: &Body, b: &Body, mode: Mode, strict: bool) -> Option<R<(Skin, Solid)>> {
    let (p, frame, mut ids) = graph(a)?;
    let mut tool;
    if let Some((q, t, sources)) = graph(b) {
        // Recombine separately trimmed pieces of one and the same support.
        if !matches!(a.patch, Some((Skin::Window(_), _)))
            && !matches!(b.patch, Some((Skin::Window(_), _)))
        {
            return None;
        }
        if p.net != q.net
            || p.u.knots != q.u.knots
            || p.v.knots != q.v.knots
            || frame.axes != t.axes
            || frame.origin != t.origin
        {
            return Some(Err(
                "Trimmed graphs need a common support for this operation".into(),
            ));
        }
        ids.extend(sources);
        tool = t.clone();
    } else {
        let t = b.shape.as_ref()?;
        if mode == Mode::Union || norm(cross(frame.axes[2], t.axes[2])) > 1e-10 {
            return None;
        }
        let [layer] = t.layers.as_slice() else {
            return None;
        };
        let z = dot(sub(t.origin, frame.origin), frame.axes[2]);
        let sense = dot(t.axes[2], frame.axes[2]);
        let (u, v) = (z + sense * layer.lo, z + sense * layer.hi);
        let upper = p.net.iter().flatten().map(|q| q[2]).fold(0., f64::max);
        if u.min(v) > 0. || u.max(v) < upper {
            return None;
        }
        // Only the footprint matters when the cutter spans the entire
        // control hull. Match the placeholder stock interval exactly.
        tool = t.clone();
        tool.origin = sub(t.origin, mul(frame.axes[2], z));
        let h = frame.layers[0].hi;
        (tool.layers[0].lo, tool.layers[0].hi) = if sense > 0. { (0., h) } else { (-h, 0.) };
        ids.push(b.id);
    }
    Some((|| {
        let mut stock = frame.boolean(&tool, mode).map_err(|e| {
            if e == "Boolean has no solid volume" {
                EMPTY.to_string()
            } else {
                e
            }
        })?;
        if stock.layers.len() != 1 {
            return Err("Unresolved roof clipping levels".into());
        }
        if strict {
            return Err("Exact Boolean requires a fitted spline wall trim".into());
        }
        ids.sort_unstable();
        ids.dedup();
        let wires = &mut stock.layers[0].loops;
        if wires.iter().map(Vec::len).sum::<usize>() > 96 {
            return Err("Spline wall budget exceeded".into());
        }
        let count = kernel::cap_groups(wires).len();
        let loops = wires.len();
        let volume = integral(p, wires)?;
        if !volume.is_finite() || volume <= EPS {
            return Err(EMPTY.into());
        }
        // Fail during editing, before a candidate can replace the current STEP.
        for &e in wires.iter().flatten() {
            rim(p, e)?;
        }
        Ok((
            Skin::Window(Box::new(Window {
                sheet: p.clone(),
                sources: ids,
                volume,
                count,
                loops,
            })),
            stock,
        ))
    })())
}

impl Patch {
    pub(crate) fn lift(&self, q: P) -> R<P> {
        lift(self, q)
    }
}
fn lift(p: &Patch, q: P) -> R<P> {
    Ok([q[0], q[1], p.height(q)?[2]])
}

// Signed fan integration of the graph height. Circular edges use their
// true angular derivative, not the chords used by the display.
fn integral(p: &Patch, wires: &kernel::Region) -> R<f64> {
    let center = mul(add(p.corners()[0], p.corners()[2]), 0.5);
    let integrate = |n| -> R<f64> {
        let mut v = 0.;
        for &e in wires.iter().flatten() {
            let speed = e
                .center
                .map_or_else(|| norm(sub(e.b, e.a)), |_| e.radius() * e.sweep().abs());
            for (t, w) in trace::composite(n) {
                let q = e.at(t);
                let d = sub(q, center);
                let j = cross(d, e.dir(q))[2] * speed;
                for (r, wr) in trace::composite(n) {
                    v += w * wr * j * r * p.height(add(center, mul(d, r)))?[2];
                }
            }
        }
        Ok(v)
    };
    let mut old = integrate(1)?;
    for n in [2, 4, 8] {
        let v = integrate(n)?;
        if (v - old).abs() < 1e-9 * v.abs().max(1.) {
            return Ok(v);
        }
        old = v;
    }
    Err("Unresolved spline volume quadrature".into())
}

// Interpolate both intersection endpoints and two interior stations.
// Refine until the sampled displacement from the actual lifted arc is small.
pub(crate) fn rim(p: &Patch, e: Edge) -> R<Vec<P>> {
    fn span(p: &Patch, e: Edge, a: f64, b: f64, depth: u8, out: &mut Vec<P>) -> R<()> {
        if depth > 16 || out.len() > 12000 {
            return Err("Spline wall refinement limit".into());
        }
        let at = |t| lift(p, e.at(a + (b - a) * t));
        let (x, u, v, y) = (at(0.)?, at(1. / 3.)?, at(2. / 3.)?, at(1.)?);
        let c = [x, trace::control(x, y, u, v), trace::control(y, x, v, u), y];
        for i in 1..12 {
            let t = i as f64 / 12.;
            let q = trace::cubic(&c, t).0;
            if norm(sub(q, at(t)?)) > TOL * 0.05 || (p.height(q)?[2] - q[2]).abs() > TOL * 0.05 {
                let mid = (a + b) * 0.5;
                span(p, e, a, mid, depth + 1, out)?;
                return span(p, e, mid, b, depth + 1, out);
            }
        }
        out.extend_from_slice(&c[1..]);
        Ok(())
    }
    let mut net = vec![lift(p, e.a)?];
    span(p, e, 0., 1., 0, &mut net)?;
    Ok(net)
}

impl Window {
    pub(super) fn mesh(&self, stock: &Solid, n: usize) -> R<Mesh> {
        let mut flat = stock.clone();
        flat.origin = [0.; 3];
        flat.axes = BASIS;
        let [lo, _, hi, _] = self.sheet.corners();
        let size = (hi[0] - lo[0]).max(hi[1] - lo[1]) / n as f64;
        let mut result = vec![];
        // Slice the planar trapezoids and walls before lifting. Long chords
        // between equal-height boundary points could erase the whole crown.
        for face in flat.mesh()? {
            let mut pieces = vec![face];
            for axis in 0..2 {
                let mut next = vec![];
                for f in pieces {
                    let mut rest = f;
                    for i in 1..n {
                        let x = lo[axis] + size * i as f64;
                        if rest.iter().any(|q| q[axis] < x - EPS)
                            && rest.iter().any(|q| q[axis] > x + EPS)
                        {
                            let mut pair = [vec![], vec![]];
                            for (&a, &b) in rest.iter().zip(rest.iter().cycle().skip(1)) {
                                if a[axis] <= x + EPS {
                                    pair[0].push(a)
                                }
                                if a[axis] >= x - EPS {
                                    pair[1].push(a)
                                }
                                if (a[axis] - x) * (b[axis] - x) < 0.
                                    && (a[axis] - x).abs() > EPS
                                    && (b[axis] - x).abs() > EPS
                                {
                                    let q =
                                        add(a, mul(sub(b, a), (x - a[axis]) / (b[axis] - a[axis])));
                                    for side in &mut pair {
                                        side.push(q)
                                    }
                                }
                            }
                            let [first, last] = pair;
                            next.push(first);
                            rest = last;
                        }
                    }
                    next.push(rest);
                }
                pieces = next;
            }
            for f in pieces {
                let pts = f
                    .into_iter()
                    .map(|q| Ok(stock.world(if q[2] > EPS { lift(&self.sheet, q)? } else { q })))
                    .collect::<R<Vec<_>>>()?;
                for i in 2..pts.len() {
                    result.push(vec![pts[0], pts[i - 1], pts[i]])
                }
                if result.len() > 20_000 {
                    return Err("Reduce spline preview resolution".into());
                }
            }
        }
        Ok(result)
    }
}
