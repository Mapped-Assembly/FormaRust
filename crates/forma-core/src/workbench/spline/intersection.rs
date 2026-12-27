//! Closed transverse intersections between graph surfaces. All coordinates
//! here are in the first operand's frame, never in display mesh space.
use super::*;
pub(crate) mod arrange;
mod contact;
mod projection;
pub(in crate::workbench) use contact::seeds;
mod section;
mod trace;
pub(in crate::workbench) use trace::composite;
pub(crate) mod window;

const TOL: f64 = 1e-6;
const AMBIGUOUS: &str = "Unresolved spline contact or open intersection";
const INVALID: &str = "Spline projection is folded or outside the common domain";
const EMPTY: &str = "Empty Boolean result (disjoint, touching or fully removed)";

impl Spline {
    // Compute the nonzero basis and its first derivative together. At the
    // upper endpoint use the left-hand limit of the last nonempty span.
    pub(super) fn jet(&self, t: f64) -> (usize, [f64; 7], [f64; 7]) {
        let k = &self.knots;
        let p = self.degree;
        let end = k.partition_point(|&x| x <= t).min(k.len() - p - 1) - 1;
        let start = end - p;
        let mut b = [0.; 7];
        let mut d = [0.; 7];
        b[p] = 1.;
        for level in 1..=p {
            let mut carry = 0.;
            let mut deriv = 0.;
            for j in p + 1 - level..=p {
                let i = start + j;
                let f = b[j] / (k[i + level] - k[i]);
                b[j - 1] = carry + (k[i + level] - t) * f;
                carry = (t - k[i]) * f;
                if level == p {
                    d[j - 1] = deriv - p as f64 * f;
                    deriv = p as f64 * f;
                }
            }
            b[p] = carry;
            d[p] = deriv;
        }
        (start, b, d)
    }
}

impl Patch {
    pub(in crate::workbench) fn jet(&self, u: f64, v: f64) -> [P; 3] {
        let (i, a, da) = self.u.jet(u);
        let (j, b, db) = self.v.jet(v);
        let mut xyz = [[0.; 3]; 3];
        let mut sum = [0.; 3];
        for m in 0..=self.u.degree {
            for n in 0..=self.v.degree {
                let [x, y, z, w] = self.net[i + m][j + n];
                for (k, c) in [a[m] * b[n], da[m] * b[n], a[m] * db[n]]
                    .into_iter()
                    .enumerate()
                {
                    sum[k] += w * c;
                    xyz[k] = add(xyz[k], mul([x, y, z], w * c));
                }
            }
        }
        let p = mul(xyz[0], 1. / sum[0]);
        let tangent = |k: usize| mul(sub(xyz[k], mul(p, sum[k])), 1. / sum[0]);
        [p, tangent(1), tangent(2)]
    }
    // Invert the XY projection independently on each surface. The two
    // patches need not share degrees, knots, weights or parameter values.
    pub(in crate::workbench) fn height(&self, q: P) -> R<P> {
        let last = self.net.len() - 1;
        let end = self.net[0].len() - 1;
        let corner = |i: usize, j: usize| {
            let [x, y, z, _] = self.net[i][j];
            [x, y, z]
        };
        let o = corner(0, 0);
        let (x, y) = (sub(corner(last, 0), o), sub(corner(0, end), o));
        let solve = |a, b, c| -> R<(f64, f64)> {
            let det = cross(a, b)[2];
            if det <= 1e-12 {
                return Err(INVALID.into());
            }
            Ok((cross(c, b)[2] / det, cross(a, c)[2] / det))
        };
        let (mut u, mut v) = solve(x, y, sub(q, o))?;
        for _ in 0..18 {
            u = u.clamp(0., 1.);
            v = v.clamp(0., 1.);
            let [p, du, dv] = self.jet(u, v);
            let delta = sub(q, p);
            let (a, b) = solve(du, dv, delta)?;
            if delta[0].abs().max(delta[1].abs()) < 1e-10 {
                let n = cross(du, dv);
                return Ok([-n[0] / n[2], -n[1] / n[2], p[2]]);
            }
            u += a;
            v += b;
        }
        Err(INVALID.into())
    }
    fn corners(&self) -> [P; 4] {
        [
            self.at(0., 0.),
            self.at(1., 0.),
            self.at(1., 1.),
            self.at(0., 1.),
        ]
    }
}

pub(crate) struct Trimmed {
    pub sheets: [Patch; 2],
    pub ids: Vec<Id>,
    pub wall: Option<[Vec<P>; 2]>,
    // A disk replaces material in a surrounding roof, or two trimmed
    // sheets form a lens. A cut may instead leave an annular band.
    pub outer: Option<usize>,
    pub band: bool,
    pub curves: Vec<Vec<P>>,
    pub volume: f64,
}
impl Trimmed {
    pub fn count(&self) -> usize {
        if self.outer.is_some() {
            1
        } else {
            self.curves.len()
        }
    }
    fn eval(&self, p: P) -> R<Sample> {
        let a = self.sheets[0].height(p)?;
        let b = self.sheets[1].height(p)?;
        Ok(Sample {
            p: [p[0], p[1], a[2]],
            diff: sub(a, b),
        })
    }
    pub(in crate::workbench) fn mesh(&self, n: usize, frame: &kernel::Solid) -> R<Mesh> {
        let mut m = vec![];
        if self.wall.is_some() {
            self.section_mesh(n.min(32), &mut m)?;
        } else {
            self.grid(n, &mut m, false)?;
        }
        for p in m.iter_mut().flatten() {
            *p = frame.world(*p)
        }
        Ok(m)
    }
}
#[derive(Clone, Copy)]
struct Sample {
    p: P,
    diff: P,
}
impl Sample {
    fn z(self, i: usize) -> P {
        let mut p = self.p;
        if i == 1 {
            p[2] -= self.diff[2]
        }
        p
    }
    fn gap(self) -> f64 {
        self.diff[2]
    }
}

fn operand(body: &Body) -> Option<(Patch, &kernel::Solid)> {
    if let Some((Skin::Roof(p), frame)) = &body.patch {
        return Some((p.clone(), frame));
    }
    let s = body.shape.as_ref()?;
    let [l] = s.layers.as_slice() else {
        return None;
    };
    let [w] = l.loops.as_slice() else { return None };
    if l.lo != 0.
        || w.len() != 4
        || w.iter()
            .any(|e| e.center.is_some() || (e.a[0] != e.b[0] && e.a[1] != e.b[1]))
    {
        return None;
    }
    let [a, b] = bounds(&vec![w.iter().map(|e| e.a).collect()]);
    let axis = Spline {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
    };
    let net = [a[0], b[0]]
        .map(|x| [a[1], b[1]].map(|y| [x, y, l.hi, 1.]).to_vec())
        .to_vec();
    Some((
        Patch {
            u: axis.clone(),
            v: axis,
            net,
            steps: 8,
        },
        s,
    ))
}

pub(in crate::workbench) fn boolean(
    a: &Body,
    b: &Body,
    mode: Mode,
    exact: bool,
) -> Option<R<(Skin, kernel::Solid)>> {
    if a.patch.is_none() && b.patch.is_none() {
        return None;
    }
    let clip = |a: &Body, b: &Body| {
        section::clip(a, b, mode, exact).or_else(|| window::clip(a, b, mode, exact))
    };
    if let Some(result) = clip(a, b).or_else(|| {
        if mode == Mode::Intersect && a.shape.is_some() {
            clip(b, a)
        } else {
            None
        }
    }) {
        return Some(result);
    }
    if [a, b]
        .iter()
        .any(|v| matches!(v.patch, Some((Skin::Window(_) | Skin::Trimmed(_), _))))
    {
        return Some(Err(
            "Unsupported chained spline Boolean. Retaining the previous solid".into(),
        ));
    }
    let (first, frame) = operand(a)?;
    let (mut second, other) = operand(b)?;
    if !first.level_rim() || !second.level_rim() {
        return None;
    }
    let local = |q| {
        if frame.axes == other.axes && frame.origin == other.origin {
            return q;
        }
        frame
            .axes
            .map(|d| dot(d, sub(other.world(q), frame.origin)))
    };
    let facing = dot(frame.axes[2], other.axes[2]) < 0.;
    if facing && mode == Mode::Union {
        return None;
    }
    let corners = first.corners();
    if !facing {
        if norm(sub(frame.axes[2], other.axes[2])) > 1e-10
            || dot(frame.axes[2], sub(frame.origin, other.origin)).abs() > EPS
        {
            return None;
        }
        for q in second.corners().map(local) {
            if !corners
                .iter()
                .any(|p| (p[0] - q[0]).hypot(p[1] - q[1]) < EPS)
            {
                return None;
            }
        }
    } else {
        // Both bases must be behind the opposite roof. Then the common
        // region can only be bounded by the two facing sheets.
        if first.net.iter().flatten().any(|&[x, y, z, _]| {
            dot(sub(frame.world([x, y, z]), other.origin), other.axes[2]) <= EPS
        }) {
            return None;
        }
        if second
            .net
            .iter()
            .flatten()
            .any(|&[x, y, z, _]| local([x, y, z])[2] <= EPS)
        {
            return None;
        }
    }
    for [x, y, z, _] in second.net.iter_mut().flatten() {
        [*x, *y, *z] = local([*x, *y, *z]);
    }
    if facing {
        second.net.reverse();
        second.u.knots = second.u.knots.iter().rev().map(|k| 1. - k).collect();
    }
    let mut s = Trimmed {
        sheets: [first, second],
        ids: vec![a.id, b.id],
        wall: None,
        outer: None,
        band: false,
        curves: vec![],
        volume: 0.,
    };
    Some((|| {
        let rim = s.eval(corners[0])?.gap();
        if !facing {
            if let Some(order) = contact::order(&s.sheets[0], &s.sheets[1]) {
                if mode == Mode::Cut && !order.is_gt() {
                    return Err(EMPTY.into());
                }
                if mode != Mode::Cut {
                    let use_second = if mode == Mode::Union {
                        order.is_lt()
                    } else {
                        order.is_gt()
                    };
                    let (roof, base) = if use_second {
                        operand(b).unwrap()
                    } else {
                        operand(a).unwrap()
                    };
                    return Ok((Skin::Roof(roof), base.clone()));
                }
            }
        }
        if rim.abs() < EPS || facing && rim > 0. {
            return Err(AMBIGUOUS.into());
        }
        if facing {
            if mode == Mode::Cut {
                s.outer = Some(0)
            }
        } else {
            match mode {
                Mode::Union => s.outer = Some(usize::from(rim < 0.)),
                Mode::Intersect => s.outer = Some(usize::from(rim > 0.)),
                Mode::Cut if rim > 0. => {
                    s.outer = Some(0);
                    s.band = true
                }
                Mode::Cut => (),
            }
        }
        let rings = s.grid(40, &mut vec![], true)?;
        if rings.is_empty() {
            return Err(AMBIGUOUS.into());
        }
        // Reject a topology that changes under independent refinement.
        if s.grid(73, &mut vec![], true)?.len() != rings.len() {
            return Err(AMBIGUOUS.into());
        }
        if exact {
            return Err("Exact Boolean needs a freeform trim. Clear Exact only to fit spline intersections.".into());
        }
        for ring in rings {
            s.curves.push(s.fit(&ring)?)
        }
        s.volume = s.integrate()?;
        if s.volume <= 0. || !s.volume.is_finite() {
            return Err(AMBIGUOUS.into());
        }
        Ok((Skin::Trimmed(Box::new(s)), frame.clone()))
    })())
}

pub(in crate::workbench) fn mesh((skin, stock): &(Skin, kernel::Solid), n: usize) -> R<Mesh> {
    match skin {
        Skin::Flow(f) => f.mesh(stock, n),
        Skin::Arrangement(s) => s.mesh(n, stock),
        Skin::Trimmed(s) => s.mesh(n, stock),
        Skin::Window(w) => w.mesh(stock, n.min(32)),
        Skin::Roof(p) => Ok(p
            .mesh()?
            .into_iter()
            .map(|f| f.into_iter().map(|q| stock.world(q)).collect())
            .collect()),
        _ => Err("Expected a spline Boolean".into()),
    }
}
