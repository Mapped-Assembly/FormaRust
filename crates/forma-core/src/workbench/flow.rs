//! Moving profiles in stock coordinates. Z is affine, translation quadratic,
//! and corresponding section edges interpolate linearly before translation.
use super::*;
use kernel::{Edge, Loop, Region, Solid};
use spline::{Patch, Skin, Spline};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct Flow {
    pub top: Region,
    pub spans: Vec<[f64; 2]>,
    // Departure from a straight rail at half height, per loop.
    pub bows: Vec<P>,
}
#[derive(Clone)]
pub(super) struct Motion {
    low: Loop,
    high: Loop,
    height: f64,
    bow: P,
}
fn mix(a: P, b: P, t: f64) -> P {
    add(a, mul(sub(b, a), t))
}
fn section(a: &Loop, b: &Loop, bow: P, t: f64) -> Loop {
    let point = |p, q| add(mix(p, q, t), mul(bow, 4. * t * (1. - t)));
    a.iter()
        .zip(b)
        .map(|(e, f)| Edge {
            a: point(e.a, f.a),
            b: point(e.b, f.b),
            center: e.center.zip(f.center).map(|(p, q)| point(p, q)),
            ccw: e.ccw,
        })
        .collect()
}
fn transformed(w: &Loop, f: impl Fn(P) -> P) -> Loop {
    w.iter()
        .map(|e| Edge {
            a: f(e.a),
            b: f(e.b),
            center: e.center.map(&f),
            ccw: e.ccw,
        })
        .collect()
}
fn disk(w: &Loop) -> bool {
    w.len() == 4 && w[0].center.is_some() && w.iter().all(|e| e.center == w[0].center && e.ccw)
}
impl Motion {
    pub fn sweep(w: &Loop, height: f64, dx: f64, dy: f64, bend: f64) -> Self {
        Self {
            low: w.clone(),
            high: transformed(w, |p| add(p, [dx, dy, 0.])),
            height,
            bow: [bend, 0., 0.],
        }
    }
    pub fn loft(a: &Loop, b: &Loop, rings: &[Face; 2], height: f64) -> Option<Self> {
        let (low, high) = if disk(a)
            && disk(b)
            && a.iter().zip(b).all(|(e, f)| {
                norm(sub(
                    unit(sub(e.a, e.center.unwrap())),
                    unit(sub(f.a, f.center.unwrap())),
                )) < 1e-12
            }) {
            (a.clone(), b.clone())
        } else if a.iter().chain(b).all(|e| e.center.is_none()) {
            let flatten = |f: &Face| kernel::polygon(&f.iter().map(|p| [p[0], p[1], 0.]).collect());
            (flatten(&rings[0]), flatten(&rings[1]))
        } else {
            return None;
        };
        Some(Self {
            low,
            high,
            height,
            bow: [0.; 3],
        })
    }
    fn at(&self, t: f64) -> Loop {
        section(&self.low, &self.high, self.bow, t)
    }
    // A changing polygon must remain convex for the entire interval. Every
    // edge/vertex orientation is quadratic. Certify by its Bernstein hull.
    pub(super) fn safe(&self) -> bool {
        if disk(&self.low)
            || self.bow != [0.; 3]
            || self
                .low
                .iter()
                .zip(&self.high)
                .all(|(a, b)| norm(sub(sub(a.a, b.a), sub(self.low[0].a, self.high[0].a))) < EPS)
        {
            return true;
        }
        for (i, (a, b)) in self.low.iter().zip(&self.high).enumerate() {
            let u = sub(a.b, a.a);
            let v = sub(b.b, b.a);
            if dot(u, v) <= 0. {
                return false;
            }
            for (j, (c, d)) in self.low.iter().zip(&self.high).enumerate() {
                if i == j || (i + 1) % self.low.len() == j {
                    continue;
                }
                let x = sub(c.a, a.a);
                let y = sub(d.a, b.a);
                if cross(u, x)[2] <= EPS
                    || cross(v, y)[2] <= EPS
                    || cross(u, y)[2] + cross(v, x)[2] <= EPS
                {
                    return false;
                }
            }
        }
        true
    }
}

// Inverse placement makes nested subtractors and transformed compounds
// independent of preview resolution. Share operands across the history DAG.
#[derive(Clone)]
pub(super) struct Field {
    axes: [P; 3],
    origin: P,
    kind: Arc<Source>,
}
pub(super) enum Source {
    Moving(Motion),
    Turn(Loop, f64),
    Solid(Solid),
    Spatial(spatial::Model),
    Program(spline::intersection::arrange::Program),
    Pair(Mode, Field, Field),
}
impl Field {
    pub fn new(kind: Source) -> Self {
        Self {
            axes: BASIS,
            origin: [0.; 3],
            kind: Arc::new(kind),
        }
    }
    pub fn from(b: &Body) -> Option<Self> {
        if let Some(f) = &b.field {
            return Some(f.clone());
        }
        if let Some(p) = &b.program {
            return Some(Self::new(Source::Program(p.clone())));
        }
        if let Ok(m) = spatial::Model::from(b) {
            return Some(Self::new(Source::Spatial(m)));
        }
        b.shape.clone().map(|s| Self::new(Source::Solid(s)))
    }
    pub fn place(&mut self, axes: [P; 3], origin: P) {
        self.axes = axes;
        self.origin = origin
    }
    pub fn contains(&self, p: P) -> bool {
        let q = self.axes.map(|u| dot(sub(p, self.origin), u));
        let [x, y, z] = q;
        match self.kind.as_ref() {
            Source::Moving(m) => {
                if z < 0. || z > m.height {
                    return false;
                }
                let t = z / m.height;
                if disk(&m.low) && disk(&m.high) {
                    let a = m.low[0];
                    let b = m.high[0];
                    let c = add(
                        mix(a.center.unwrap(), b.center.unwrap(), t),
                        mul(m.bow, 4. * t * (1. - t)),
                    );
                    let r = a.radius() * (1. - t) + b.radius() * t;
                    return (x - c[0]).hypot(y - c[1]) <= r;
                }
                kernel::inside(&m.at(t), [x, y, 0.])
            }
            Source::Turn(w, offset) => kernel::inside(w, [x.hypot(y) - offset, z, 0.]),
            Source::Solid(s) => s.contains(q),
            Source::Spatial(s) => s.contains(q),
            Source::Program(s) => s.contains(q),
            Source::Pair(mode, a, b) => match mode {
                Mode::Union => a.contains(q) || b.contains(q),
                Mode::Intersect => a.contains(q) && b.contains(q),
                Mode::Cut => a.contains(q) && !b.contains(q),
            },
        }
    }
}

// Bound an entire moving loop by the convex hull of the trajectory of
// each rational Bezier pole, including the middle control of a curved rail.
fn envelope(a: &Loop, b: &Loop, bow: P) -> [P; 2] {
    let poles = |e: &Edge| {
        let middle = e.center.map_or(e.a, |c| {
            add(
                c,
                mul(sub(e.at(0.5), c), 1. / (e.sweep() * 0.5).cos().powi(2)),
            )
        });
        [e.a, middle]
    };
    let points = a
        .iter()
        .flat_map(poles)
        .zip(b.iter().flat_map(poles))
        .flat_map(|(p, q)| [p, q, add(mix(p, q, 0.5), mul(bow, 2.))])
        .collect();
    bounds(&vec![points])
}

pub(super) fn through(stock: &Body, tool: &Body, mode: Mode) -> Option<(Skin, Solid)> {
    let field = tool.field.as_ref()?;
    let Source::Moving(m) = field.kind.as_ref() else {
        return None;
    };
    let (frame, previous) = match (&stock.shape, &stock.patch) {
        (Some(s), _) => (s, None),
        (_, Some((Skin::Flow(f), s))) if mode != Mode::Intersect => (s, Some(f.as_ref())),
        _ => return None,
    };
    let [layer] = frame.layers.as_slice() else {
        return None;
    };
    if !m.safe() || norm(sub(frame.axes[2], field.axes[2])) > 1e-12 {
        return None;
    }
    let outer = layer.loops.first()?;
    // One convex island with optional separated holes. A moving outer
    // boundary from an earlier intersection cannot serve as fixed stock.
    if kernel::signed_area(outer) <= 0.
        || previous.is_none()
            && layer
                .loops
                .iter()
                .skip(1)
                .any(|w| kernel::signed_area(w) >= 0.)
        || previous.is_some_and(|f| {
            f.bows[0] != [0.; 3]
                || f.top[0]
                    .iter()
                    .zip(outer)
                    .any(|(a, b)| a.a != b.a || a.center != b.center)
        })
    {
        return None;
    }
    let origin = sub(field.origin, frame.origin);
    let z = dot(origin, frame.axes[2]);
    let (lo, hi) = ((layer.lo - z) / m.height, (layer.hi - z) / m.height);
    let span = [layer.lo.max(z), layer.hi.min(z + m.height)];
    if span[1] - span[0] <= EPS {
        return None;
    }
    let (lo, hi) = (lo.max(0.), hi.min(1.));
    let local = |p| [dot(frame.axes[0], p), dot(frame.axes[1], p), 0.];
    let ring = |t| transformed(&m.at(t), |p| local(add(origin, map(field.axes, p))));
    let (mut a, mut b) = (ring(lo), ring(hi));
    let bow = mul(local(map(field.axes, m.bow)), (hi - lo).powi(2));
    let [min, max] = envelope(&a, &b, bow);
    let corners = [
        [min[0], min[1], 0.],
        [min[0], max[1], 0.],
        [max[0], min[1], 0.],
        [max[0], max[1], 0.],
    ];
    if disk(outer) {
        let center = outer[0].center?;
        if corners
            .iter()
            .any(|&p| norm(sub(p, center)) >= outer[0].radius() - EPS)
        {
            return None;
        }
    } else {
        for e in outer {
            let n = unit(cross(sub(e.b, e.a), BASIS[2]));
            if e.center.is_some()
                || outer.iter().any(|f| dot(n, sub(f.a, e.a)) > EPS)
                || corners.iter().any(|&p| dot(n, sub(p, e.a)) >= -EPS)
            {
                return None;
            }
        }
    }
    if layer
        .loops
        .iter()
        .flatten()
        .any(|e| e.center.is_some() && e.sweep().abs() >= std::f64::consts::PI - 1e-10)
    {
        return None;
    }
    let mut base = frame.clone();
    let mut flow = previous.cloned().unwrap_or_else(|| Flow {
        top: layer.loops.clone(),
        spans: vec![[layer.lo, layer.hi]; layer.loops.len()],
        bows: vec![[0.; 3]; layer.loops.len()],
    });
    for (i, w) in layer.loops.iter().enumerate().skip(1) {
        let [u, v] = envelope(w, &flow.top[i], flow.bows[i]);
        // A cavity entirely below or above this tool cannot interfere.
        let [start, stop] = flow.spans[i];
        if z > stop + EPS || z + m.height < start - EPS {
            continue;
        }
        if kernel::signed_area(w) > 0. {
            return None;
        }
        if !(0..2).any(|j| min[j] > v[j] + EPS || max[j] < u[j] - EPS) {
            return None;
        }
    }
    // The overlapping interval is strictly inside material. A union
    // contributes only the projecting ends, each with its own clipped rail.
    if mode == Mode::Union {
        let mut added = false;
        for (start, stop) in [(z, layer.lo), (layer.hi, z + m.height)] {
            if stop <= start {
                continue;
            }
            if stop - start <= EPS {
                return None;
            }
            let t0 = (start - z) / m.height;
            let t1 = (stop - z) / m.height;
            base.layers[0].loops.push(ring(t0));
            flow.top.push(ring(t1));
            flow.spans.push([start, stop]);
            flow.bows
                .push(mul(local(map(field.axes, m.bow)), (t1 - t0).powi(2)));
            added = true;
        }
        return added.then(|| (Skin::Flow(Box::new(flow)), base));
    }
    if mode == Mode::Cut {
        for w in [&mut a, &mut b] {
            w.reverse();
            for e in w {
                *e = e.reverse()
            }
        }
    } else {
        base.layers[0].loops.clear();
        flow.spans.clear();
        base.layers[0].lo = span[0];
        base.layers[0].hi = span[1];
        flow.top.clear();
        flow.bows.clear();
    }
    base.layers[0].loops.push(a);
    flow.top.push(b);
    flow.spans.push(span);
    flow.bows.push(bow);
    Some((Skin::Flow(Box::new(flow)), base))
}

impl Flow {
    // A terminating hole closes with its own disk. Only loops reaching
    // the exterior trim that end of the stock. Share topology with STEP.
    pub(crate) fn caps(&self, base: &Solid) -> Vec<kernel::Cap> {
        use kernel::Cap;
        let l = &base.layers[0];
        let mut caps = vec![];
        for (i, z, up, rings) in [(0, l.lo, false, &l.loops), (1, l.hi, true, &self.top)] {
            let mut wires = vec![];
            for (j, (ring, span)) in rings.iter().zip(&self.spans).enumerate() {
                // A boss trims the stock with its opposite end. Its far
                // end is a separate outward cap in the same shell.
                if j != 0 && kernel::signed_area(ring) > 0. {
                    if span[1 - i] == z {
                        let joint = if up { &l.loops[j] } else { &self.top[j] };
                        wires.push(joint.iter().rev().map(|e| e.reverse()).collect());
                        caps.push(Cap {
                            z: span[i],
                            up,
                            wires: vec![ring.clone()],
                        });
                    }
                    continue;
                }
                if span[i] == z {
                    wires.push(ring.clone())
                } else {
                    let disk = ring.iter().rev().map(|e| e.reverse()).collect();
                    caps.push(Cap {
                        z: span[i],
                        up: !up,
                        wires: vec![disk],
                    });
                }
            }
            caps.push(Cap { z, up, wires });
        }
        caps
    }
    pub(crate) fn wall(a: Edge, b: Edge, lo: f64, hi: f64, bow: P) -> R<Patch> {
        let line = Spline {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
        };
        let mut patch = if a.center.is_some() {
            spline::ruled_arc(a, b, lo, hi)?
        } else {
            let row = |x: P, y: P| vec![[x[0], x[1], lo, 1.], [y[0], y[1], hi, 1.]];
            Patch {
                u: line.clone(),
                v: line,
                net: vec![row(a.a, b.a), row(a.b, b.b)],
                steps: 16,
            }
        };
        if bow != [0.; 3] {
            patch.v = Spline {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
            };
            for row in &mut patch.net {
                let (p, q) = (row[0], row[1]);
                row.insert(
                    1,
                    [
                        (p[0] + q[0]) * 0.5 + 2. * bow[0],
                        (p[1] + q[1]) * 0.5 + 2. * bow[1],
                        (lo + hi) * 0.5,
                        p[3],
                    ],
                );
            }
        }
        Ok(patch)
    }
    pub(super) fn volume(&self, base: &Solid) -> f64 {
        let l = &base.layers[0];
        l.loops
            .iter()
            .zip(&self.top)
            .zip(&self.bows)
            .zip(&self.spans)
            .map(|(((a, b), &bow), &[lo, hi])| {
                // Translation cancels from area. The remaining area is quadratic.
                (kernel::signed_area(a)
                    + 4. * kernel::signed_area(&section(a, b, bow, 0.5))
                    + kernel::signed_area(b))
                    * (hi - lo)
                    / 6.
            })
            .sum()
    }
    pub(super) fn mesh(&self, base: &Solid, n: usize) -> R<Mesh> {
        let l = &base.layers[0];
        let mut out = vec![];
        for cap in self.caps(base) {
            base.cap_mesh(&cap, &mut out)?;
        }
        for (((a, b), &bow), &[lo, hi]) in l
            .loops
            .iter()
            .zip(&self.top)
            .zip(&self.bows)
            .zip(&self.spans)
        {
            let steps = if bow == [0.; 3]
                && a.iter()
                    .zip(b)
                    .all(|(e, f)| norm(cross(sub(e.b, e.a), sub(f.b, f.a))) < EPS)
            {
                1
            } else {
                n.clamp(4, 24)
            };
            let ring = |t| {
                let z = lo + t * (hi - lo);
                section(a, b, bow, t)
                    .into_iter()
                    .flat_map(Edge::sample)
                    .map(|p| base.world([p[0], p[1], z]))
                    .collect::<Face>()
            };
            let mut prev = ring(0.);
            for k in 1..=steps {
                let next = ring(k as f64 / steps as f64);
                if next.len() != prev.len() {
                    return Err("Mismatched passage rails".into());
                }
                for i in 0..prev.len() {
                    let j = (i + 1) % prev.len();
                    out.push(vec![prev[i], prev[j], next[j]]);
                    out.push(vec![prev[i], next[j], next[i]]);
                }
                prev = next;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(x: f64, mode: &str, exact: bool) -> Value {
        let mut j: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/surface-recipes/brush.json"
        ))
        .unwrap();
        if mode != "cut" {
            j["nodes"][1].as_object_mut().unwrap().remove("finish");
        }
        j["nodes"].as_array_mut().unwrap().extend([
            json!({"id":3,"feature":{"kind":"circle","x":0,"y":0,"radius":5}}),
            json!({"id":4,"feature":{"kind":"sweep","profile":3,"height":5,"dx":0,"dy":0,"bend":4},"pose":{"x":x,"z":-1}}),
            json!({"id":5,"feature":{"kind":"boolean","left":2,"right":4,"mode":mode,"exact":exact}})
        ]);
        j
    }

    #[test]
    fn blind_sweeps_close_at_either_end() {
        for z in [-3, 1] {
            for mode in ["cut", "intersect"] {
                let mut d = Design::default();
                let mut design = tool(0., mode, true);
                design["nodes"][3]["pose"]["z"] = json!(z);
                let state: Value =
                    serde_json::from_str(&d.edit(0, &design.to_string(), false).unwrap()).unwrap();
                let result = &state["scene"]["bodies"][0]["boolean_result"];
                assert_eq!(result["quality"], "exact");
                let v = 50. * std::f64::consts::PI;
                let expected = if mode == "cut" { 12000. - v } else { v };
                assert!((result["volume_mm3"].as_f64().unwrap() - expected).abs() < 1e-7);
                assert!(d.step().unwrap().contains("RATIONAL_B_SPLINE_SURFACE"));
            }
        }
    }
    #[test]
    fn complementary_volumes_and_shared_spline_rails() {
        let mut d = Design::default();
        for (i, mode) in ["cut", "intersect"].into_iter().enumerate() {
            let state: Value = serde_json::from_str(
                &d.edit(i as u32, &tool(0., mode, true).to_string(), false)
                    .unwrap(),
            )
            .unwrap();
            let info = &state["scene"]["bodies"][0]["boolean_result"];
            assert_eq!(info["quality"], "exact");
            let v = 75. * std::f64::consts::PI;
            let expected = if i == 0 { 12000. - v } else { v };
            assert!((info["volume_mm3"].as_f64().unwrap() - expected).abs() < 1e-7);
            assert!(d.step().unwrap().contains("RATIONAL_B_SPLINE_SURFACE"));
        }
    }
    #[test]
    fn faceted_breakout_uses_the_tool_equation_and_strict_rejection_is_atomic() {
        let mut d = Design::default();
        let state: Value = serde_json::from_str(
            &d.edit(0, &tool(35., "cut", false).to_string(), false)
                .unwrap(),
        )
        .unwrap();
        let info = &state["scene"]["bodies"][0]["boolean_result"];
        assert_eq!(info["quality"], "faceted");
        assert_eq!(info["coverage"], "source");
        assert!(d
            .edit(1, &tool(35., "cut", true).to_string(), false)
            .is_err());
        // z=3 => t=.8. The true left edge is x=35+2.56-5=32.56.
        let check = |x| d.finish_sample(2, "grain", 0.5 + x / 80., 0.5);
        assert!(check(32.561).unwrap_err().contains("clipped"));
        assert!(check(32.559).is_ok());
    }
}
