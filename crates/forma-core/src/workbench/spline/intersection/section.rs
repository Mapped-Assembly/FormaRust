//! Split a two-sheet lens by a finite through prism. The retained seam is
//! open; the two lifted edges on the closing wall share its endpoints.
use super::*;
use kernel::{Edge, Solid};

pub(super) fn clip(a: &Body, b: &Body, mode: Mode, strict: bool) -> Option<R<(Skin, Solid)>> {
    let (Skin::Trimmed(t), frame) = a.patch.as_ref()? else {
        return None;
    };
    let tool = b.shape.as_ref()?;
    if t.outer.is_some() || t.wall.is_some() || t.curves.len() != 1 || mode == Mode::Union {
        return None;
    }
    let [layer] = tool.layers.as_slice() else {
        return None;
    };
    let [wire] = layer.loops.as_slice() else {
        return None;
    };
    if wire.iter().any(|e| e.center.is_some()) || wire.len() > 96 {
        return None;
    }
    let mut frame = frame.clone();
    let projected;
    let t = if norm(cross(frame.axes[2], tool.axes[2])) > 1e-10 {
        let mut z = tool.axes[2];
        if dot(z, frame.axes[2]) < 0. {
            z = mul(z, -1.)
        }
        if dot(z, frame.axes[2]) < 1e-6 {
            return None;
        }
        let x = unit(cross(frame.axes[1], z));
        let axes = [x, cross(z, x), z];
        projected = t.reproject(frame.axes, axes)?;
        frame.axes = axes;
        &projected
    } else {
        t
    };
    let local = |p| frame.axes.map(|u| dot(u, sub(tool.world(p), frame.origin)));
    let [l, h] = [layer.lo, layer.hi].map(|z| local([0., 0., z])[2]);
    if t.sheets
        .iter()
        .flat_map(|p| p.net.iter().flatten())
        .any(|p| p[2] < l.min(h) || p[2] > l.max(h))
    {
        return None;
    }
    let flat = |p| {
        let [x, y, _] = local(p);
        [x, y, 0.]
    };
    let mut plane = None;
    for e in wire {
        let o = flat(e.a);
        let mut d = unit(sub(flat(e.b), o));
        if h < l {
            d = mul(d, -1.)
        }
        let side = |p| cross(d, sub(p, o))[2];
        // A single active plane suffices only for a convex cutter whose
        // other planes strictly contain the entire Bezier control hull.
        if wire.iter().any(|f| side(flat(f.a)) < -EPS) {
            return None;
        }
        if t.curves[0].iter().all(|&p| side(p) > TOL) {
            continue;
        }
        if plane.is_some() || t.curves[0].iter().all(|&p| side(p) < TOL) {
            return None;
        }
        plane = Some((o, if mode == Mode::Cut { mul(d, -1.) } else { d }));
    }
    let (o, d) = plane?;
    if strict {
        return Some(Err(
            "Exact Boolean requires a fitted spline wall trim".into()
        ));
    }
    Some(
        t.section(o, d, b.id)
            .map(|s| (Skin::Trimmed(Box::new(s)), frame)),
    )
}

impl Trimmed {
    // Re-express the *original* surfaces in the cutter frame. For
    // constant weights each derivative is a positive combination of
    // adjacent control differences. Testing every pair certifies the XY
    // orientation even for secants between distinct parameter points.
    fn reproject(&self, old: [P; 3], axes: [P; 3]) -> Option<Self> {
        let rotate = |p| axes.map(|u| dot(u, map(old, p)));
        let mut sheets = self.sheets.clone();
        for p in &mut sheets {
            let w = p.net[0][0][3];
            for [x, y, z, weight] in p.net.iter_mut().flatten() {
                if *weight != w {
                    return None;
                }
                [*x, *y, *z] = rotate([*x, *y, *z]);
            }
            let delta = |a: [f64; 4], b: [f64; 4]| [b[0] - a[0], b[1] - a[1], 0.];
            let dv = p
                .net
                .iter()
                .flat_map(|r| r.windows(2).map(|q| delta(q[0], q[1])))
                .collect::<Vec<_>>();
            for rows in p.net.windows(2) {
                for (&a, &b) in rows[0].iter().zip(&rows[1]) {
                    if dv.iter().any(|&v| cross(delta(a, b), v)[2] <= 1e-12) {
                        return None;
                    }
                }
            }
        }
        Some(Self {
            sheets,
            ids: self.ids.clone(),
            outer: None,
            band: false,
            curves: vec![self.curves[0].iter().copied().map(rotate).collect()],
            wall: None,
            volume: self.volume,
        })
    }

    fn section(&self, o: P, d: P, id: Id) -> R<Self> {
        let side = |p| cross(d, sub(p, o))[2];
        let mut spans = vec![];
        for c in self.curves[0].windows(4).step_by(3) {
            // Bernstein sign variations bound how many roots this span can have.
            let mut sign = 0;
            let mut changes = 0;
            for &p in c {
                let v = side(p);
                if v.abs() < 1e-11 {
                    continue;
                }
                let next = if v > 0. { 1 } else { -1 };
                if sign != 0 && next != sign {
                    changes += 1
                }
                sign = next;
            }
            if changes > 1 || sign == 0 {
                return Err(AMBIGUOUS.into());
            }
            let (mut a, mut b) = (c[0], c[3]);
            if side(a) <= 1e-11 && side(b) <= 1e-11 {
                if c.iter().any(|&p| side(p) > 1e-11) {
                    return Err(AMBIGUOUS.into());
                }
                continue;
            }
            if side(a) <= 1e-11 || side(b) <= 1e-11 {
                let (mut lo, mut hi) = (0., 1.);
                for _ in 0..48 {
                    let mid = (lo + hi) * 0.5;
                    if (side(trace::cubic(c, mid).0) > 1e-11) == (side(a) > 1e-11) {
                        lo = mid
                    } else {
                        hi = mid
                    }
                }
                // Refine the triple intersection on both actual surfaces,
                // constrained to the wall rather than the fitted curve.
                let seed = trace::cubic(c, lo).0;
                let mut v = dot(sub(seed, o), d);
                let mut root = None;
                for _ in 0..10 {
                    let q = self.eval(add(o, mul(d, v)))?;
                    let slope = dot(q.diff, d);
                    if slope.abs() < 1e-7 {
                        return Err(AMBIGUOUS.into());
                    }
                    if q.gap().abs() < 1e-11 && norm(sub(q.p, seed)) < TOL {
                        root = Some(q.p);
                        break;
                    }
                    v -= q.gap() / slope;
                }
                let q = root.ok_or(AMBIGUOUS)?;
                if side(a) <= 1e-11 {
                    a = q
                } else {
                    b = q
                }
            }
            if norm(sub(a, b)) > 1e-9 {
                spans.push((a, b))
            }
        }
        let breaks = (0..spans.len())
            .filter(|&i| spans[(i + spans.len() - 1) % spans.len()].1 != spans[i].0)
            .collect::<Vec<_>>();
        let [start] = breaks.as_slice() else {
            return Err(AMBIGUOUS.into());
        };
        spans.rotate_left(*start);
        let mut net = vec![spans[0].0];
        for (a, b) in spans {
            self.span(a, b, 0, &mut net)?
        }
        let (a, b) = (*net.last().unwrap(), net[0]);
        if dot(sub(b, a), d) < TOL || net.len() < 13 || net.iter().any(|&p| side(p) < -TOL) {
            return Err(AMBIGUOUS.into());
        }
        let edge = Edge::line([a[0], a[1], 0.], [b[0], b[1], 0.]);
        let mut wall = [
            window::rim(&self.sheets[0], edge)?,
            window::rim(&self.sheets[1], edge)?,
        ];
        for rim in &mut wall {
            rim[0] = a;
            *rim.last_mut().unwrap() = b
        }
        // Only XY is used for signed integration. Store the closing chord
        // separately from the two spatial edge curves used in STEP.
        net.extend([
            add(a, mul(sub(b, a), 1. / 3.)),
            add(a, mul(sub(b, a), 2. / 3.)),
            b,
        ]);
        let mut ids = self.ids.clone();
        ids.push(id);
        let mut result = Self {
            sheets: self.sheets.clone(),
            ids,
            outer: None,
            band: false,
            curves: vec![net],
            wall: Some(wall),
            volume: 0.,
        };
        result.volume = result.integrate()?;
        if !result.volume.is_finite() || result.volume <= EPS {
            return Err(AMBIGUOUS.into());
        }
        Ok(result)
    }

    pub(super) fn section_mesh(&self, n: usize, m: &mut Mesh) -> R<()> {
        let net = &self.curves[0];
        let count = (net.len() - 1) / 3 - 1;
        let mut border = vec![];
        for i in 0..4 * n {
            let u = i as f64 * count as f64 / (4 * n) as f64;
            let j = u.floor() as usize;
            let p = trace::cubic(&net[3 * j..3 * j + 4], u.fract()).0;
            border.push([p, p]);
        }
        let a = net[3 * count];
        border.push([a, a]);
        let pair = |p| -> R<[P; 2]> {
            let q = self.eval(p)?;
            if q.gap() <= 0. {
                return Err(AMBIGUOUS.into());
            }
            Ok([q.p, q.z(1)])
        };
        for i in 1..n {
            border.push(pair(add(a, mul(sub(net[0], a), i as f64 / n as f64)))?)
        }
        let center = mul(
            border.iter().fold([0.; 3], |p, q| add(p, q[0])),
            1. / border.len() as f64,
        );
        let mut prev = vec![pair(center)?; border.len()];
        for i in 1..=n {
            let next = if i == n {
                border.clone()
            } else {
                border
                    .iter()
                    .map(|p| pair(add(center, mul(sub(p[0], center), i as f64 / n as f64))))
                    .collect::<R<Vec<_>>>()?
            };
            for j in 0..border.len() {
                let k = (j + 1) % border.len();
                if cross(sub(next[j][0], center), sub(next[k][0], center))[2] <= 0. {
                    return Err(AMBIGUOUS.into());
                }
                for side in 0..2 {
                    let mut f = vec![prev[j][side], next[j][side], next[k][side]];
                    if i > 1 {
                        f.push(prev[k][side])
                    }
                    if side == 1 {
                        f.reverse()
                    }
                    m.push(f)
                }
                if i == n && j >= 4 * n {
                    let mut wall = vec![next[j][1], next[k][1]];
                    if k != 0 {
                        wall.push(next[k][0])
                    }
                    if j != 4 * n {
                        wall.push(next[j][0])
                    }
                    m.push(wall)
                }
            }
            prev = next;
        }
        Ok(())
    }
}
