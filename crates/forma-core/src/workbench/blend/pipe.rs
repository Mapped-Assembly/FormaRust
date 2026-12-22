//! Tangent rolling-ball branch saddles. In a frame about the branch,
//! intersect the two inflated cylinders analytically at each azimuth.
//! The corresponding radial projections are the contact curves.
use super::*;
use std::f64::consts::FRAC_PI_2 as HALF;
// Restrict the trigonometric evaluation to [-π/4, π/4]. Platform
// sin/cos implementations can differ by an ulp, which the Bernstein
// interpolation amplifies into different serialized STEP poles.
// Through degree 21 the first omitted term is below 5e-23 here.
fn quarter_turns(t: f64) -> (f64, f64) {
    let quadrant = t.round();
    let x = (t - quadrant) * HALF;
    let mut sin = 1.;
    let mut cos = 1.;
    for j in (1..=10).rev() {
        let n = (2 * j) as f64;
        sin = 1. - x * x * sin / (n * (n + 1.));
        cos = 1. - x * x * cos / (n * (n - 1.));
    }
    let sin = x * sin;
    match (quadrant as i32).rem_euclid(4) {
        0 => (sin, cos),
        1 => (cos, -sin),
        2 => (-sin, -cos),
        _ => (-cos, sin),
    }
}
const BAD: &str = "Branch or ball breaks through another wall or end cap";
#[derive(Clone, Copy)]
struct Tube {
    origin: P,
    axis: P,
    r: f64,
    len: f64,
    id: Id,
}
impl Tube {
    fn read(b: &Body) -> Option<Self> {
        let s = b.shape.as_ref()?;
        let [l] = s.layers.as_slice() else {
            return None;
        };
        let [w] = l.loops.as_slice() else { return None };
        let a = w[0];
        let c = a.center?;
        if w.iter()
            .any(|e| e.center != Some(c) || !e.ccw || (e.radius() - a.radius()).abs() > EPS)
        {
            return None;
        }
        Some(Self {
            origin: s.world([c[0], c[1], l.lo]),
            axis: s.axes[2],
            r: a.radius(),
            len: l.hi - l.lo,
            id: b.id,
        })
    }
    fn at(self, z: f64) -> P {
        add(self.origin, mul(self.axis, z))
    }
}
pub(super) struct Joint {
    main: Tube,
    arms: Vec<Tube>,
    bore: Option<Box<Joint>>,
}
impl Joint {
    pub fn read(a: &Body, b: &Body) -> Option<Self> {
        let (mut main, mut branch) = (Tube::read(a)?, Tube::read(b)?);
        if branch.r > main.r {
            std::mem::swap(&mut main, &mut branch)
        }
        let radial = |p: P| {
            let v = sub(p, main.origin);
            norm(sub(v, mul(main.axis, dot(v, main.axis))))
        };
        let y = cross(main.axis, branch.axis);
        if norm(y) < 1e-4
            || (main.r == branch.r && dot(unit(y), sub(branch.origin, main.origin)).abs() > 1e-10)
        {
            return None;
        }
        let mut arms = vec![];
        for arm in [
            branch,
            Tube {
                origin: branch.at(branch.len),
                axis: mul(branch.axis, -1.),
                ..branch
            },
        ] {
            if radial(arm.at(arm.len)) > main.r + branch.r + EPS {
                arms.push(arm)
            } else if !(branch.r == main.r && radial(arm.at(arm.len)) < 1e-10)
                && radial(arm.at(arm.len)) + branch.r >= main.r - EPS
            {
                return None;
            }
        }
        if arms.is_empty() {
            return None;
        }
        let pair = Self {
            main,
            arms,
            bore: None,
        };
        for &arm in &pair.arms {
            if pair.equal() {
                let (o, _) = pair.crossing(arm);
                if dot(sub(arm.origin, o), arm.axis) > EPS {
                    return None;
                }
                for side in 0..2 {
                    pair.equal_section(arm, 0., side, 1.).ok()?;
                }
                continue;
            }
            for i in 0..64 {
                pair.section(arm, 0., i as f64 / 16.).ok()?;
            }
        }
        Some(pair)
    }
    // Subtract aligned, smaller cylinders as a single connected passage.
    // Require matching finite ends so an open port cannot become a blind bore.
    pub fn hollow(outer: &SupportSet, inner: &SupportSet) -> Option<Self> {
        let Source::Pipe(a) = &outer.body else {
            return None;
        };
        let Source::Pipe(b) = &inner.body else {
            return None;
        };
        if a.bore.is_some()
            || b.bore.is_some()
            || a.arms.len() != b.arms.len()
            || a.equal() != b.equal()
        {
            return None;
        }
        let world = |t: Tube, f: &Solid| Tube {
            origin: f.world(t.origin),
            axis: map(f.axes, t.axis),
            ..t
        };
        let pair = |u: Tube, v: Tube| {
            let p = world(u, &outer.frame);
            let q = world(v, &inner.frame);
            (p.r - q.r > 0.001
                && norm(sub(p.origin, q.origin)) < EPS
                && norm(sub(p.at(p.len), q.at(q.len))) < EPS)
                .then_some((p, q))
        };
        let (main, core) = pair(a.main, b.main)?;
        let mut arms = vec![];
        let mut bores = vec![];
        for (&p, &q) in a.arms.iter().zip(&b.arms) {
            let (x, y) = pair(p, q)?;
            arms.push(x);
            bores.push(y);
        }
        Some(Self {
            main,
            arms,
            bore: Some(Box::new(Self {
                main: core,
                arms: bores,
                bore: None,
            })),
        })
    }
    pub fn targets(&self, s: &Solid, picks: &mut Picks) -> R<()> {
        let key = format!(
            "branch/{}/{}/{}",
            self.main.id,
            self.arms[0].id,
            self.arms.len()
        );
        let key = if let Some(inner) = &self.bore {
            format!("{key}/bore/{}/{}", inner.main.id, inner.arms[0].id)
        } else {
            key
        };
        for &arm in &self.arms {
            if self.equal() {
                for side in 0..2 {
                    let pts = (0..=48)
                        .map(|i| {
                            self.equal_section(arm, 0., side, i as f64 / 24.)
                                .map(|v| s.world(xyz(v[0].0[0])))
                        })
                        .collect::<R<Vec<_>>>()?;
                    picks.push(PIPE, format!("{key}/equal"), &pts)
                }
                continue;
            }
            let pts = (0..=96)
                .map(|i| {
                    self.section(arm, 0., i as f64 / 24.)
                        .map(|v| s.world(xyz(v[0].0[0])))
                })
                .collect::<R<Vec<_>>>()?;
            picks.push(PIPE, key.clone(), &pts)
        }
        Ok(())
    }
    fn section(&self, arm: Tube, r: f64, t: f64) -> R<fit::Section> {
        let m = self.main;
        let y = unit(cross(m.axis, arm.axis));
        let x = cross(y, m.axis);
        let z = cross(arm.axis, y);
        let (sin, cos) = quarter_turns(t - 0.5);
        let b = add(mul(y, cos), mul(z, sin));
        let start = add(arm.origin, mul(b, arm.r + r));
        let rel = sub(start, m.origin);
        let v = dot(rel, y) / (m.r + r);
        if v.abs() >= 1. - 1e-6 {
            return Err(BAD.into());
        }
        let n = add(mul(x, (1. - v * v).sqrt()), mul(y, v));
        let h = ((m.r + r) * dot(n, x) - dot(rel, x)) / dot(arm.axis, x);
        let center = add(start, mul(arm.axis, h));
        let level = dot(sub(center, m.origin), m.axis);
        if h <= EPS
            || h >= arm.len - EPS
            || level <= r + EPS
            || level >= m.len - r - EPS
            || dot(n, b).abs() > 0.99999
        {
            return Err(BAD.into());
        }
        let p = sub(center, mul(n, r));
        let q = sub(center, mul(b, r));
        // Unwrap the near half-cylinder as a rectangle with one interior
        // loop. Each side of the rectangle owns a quarter of the loop.
        let (angle, end) = if t <= 1. {
            (1., m.len * t)
        } else if t <= 2. {
            (3. - 2. * t, m.len)
        } else if t <= 3. {
            (-1., m.len * (3. - t))
        } else {
            (2. * t - 7., 0.)
        };
        let (sine, cosine) = quarter_turns(angle);
        let d = add(mul(x, cosine), mul(y, sine));
        let mut span = corner::circle(m.at(level), m.r, n, d);
        span[0] = pole(p, 1.);
        span[1] = pole(
            add(xyz(span[1]), mul(m.axis, (end - level) / 2.)),
            span[1][3],
        );
        span[2] = pole(add(m.at(end), mul(d, m.r)), 1.);
        let mut row = vec![
            (span, add(n, d)),
            (line(q, add(arm.at(arm.len), mul(b, arm.r))), b),
        ];
        if r > 0. {
            row.push((
                corner::circle(center, r, mul(n, -1.), mul(b, -1.)),
                add(n, b),
            ));
        }
        Ok(row)
    }
    // The common tangencies of equal intersecting cylinders split the
    // intersection into two half ellipses per arm. Keep their endpoints
    // as single vertices. There is no circular trim of positive length there.
    fn equal(&self) -> bool {
        self.main.r == self.arms[0].r
    }
    fn crossing(&self, arm: Tube) -> (P, f64) {
        let m = self.main;
        let x = cross(unit(cross(m.axis, arm.axis)), m.axis);
        let shift = dot(sub(m.origin, arm.origin), x) / dot(arm.axis, x);
        let h = dot(sub(arm.at(shift), m.origin), m.axis);
        (m.at(h), h)
    }
    fn equal_section(&self, arm: Tube, r: f64, side: usize, t: f64) -> R<fit::Section> {
        let m = self.main;
        let (o, h) = self.crossing(arm);
        let len = dot(sub(arm.at(arm.len), o), arm.axis);
        let height = if side == 0 { h } else { m.len - h };
        // In the axes' plane the centre lies on the angle bisector.
        // Its largest projection along either axis is (R+r) cot(angle/2).
        let z = mul(m.axis, if side == 0 { -1. } else { 1. });
        let cosine = dot(z, arm.axis);
        let sine = norm(cross(z, arm.axis));
        let reach = (m.r + r) * (1. + cosine) / sine;
        if len.min(height) <= reach + EPS {
            return Err(BAD.into());
        }
        let y = unit(cross(m.axis, arm.axis));
        let (s, c) = quarter_turns(t);
        let radial = |a, b| add(mul(sub(a, mul(b, cosine)), s / sine), mul(y, c));
        let n = radial(arm.axis, z);
        let b = radial(z, arm.axis);
        let center = add(o, add(mul(n, m.r + r), mul(z, reach * s)));
        let p = sub(center, mul(n, r));
        let q = sub(center, mul(b, r));
        let mut row = vec![
            (line(p, add(add(o, mul(z, height)), mul(n, m.r))), n),
            (line(q, add(add(o, mul(arm.axis, len)), mul(b, m.r))), b),
        ];
        if r > 0. {
            row.push((
                corner::circle(center, r, mul(n, -1.), mul(b, -1.)),
                add(n, b),
            ))
        }
        Ok(row)
    }
    fn equal_panels(&self, r: f64, count: usize) -> R<(Shell, f64)> {
        let m = self.main;
        let mut shell = Shell::default();
        let mut ends = [vec![], vec![]];
        let mut gap = 0_f64;
        for &arm in &self.arms {
            let mut port = vec![];
            for (side, end) in ends.iter_mut().enumerate() {
                let mut half = vec![];
                for i in 0..2 * count {
                    let rows = (0..=12)
                        .map(|j| {
                            self.equal_section(
                                arm,
                                r,
                                side,
                                (12 * i + j) as f64 / (12 * count) as f64,
                            )
                        })
                        .collect::<R<Vec<_>>>()?;
                    gap = gap.max(fit::strip(&mut shell, &rows)?);
                    let rim =
                        |id: usize| fit::interpolate(std::array::from_fn(|j| rows[2 * j][id].0[1]));
                    end.push(rim(0)?);
                    half.push(rim(1)?);
                }
                if side == 1 {
                    half.reverse();
                    for e in &mut half {
                        e.reverse()
                    }
                }
                port.extend(half);
            }
            shell.plane(port, arm.axis);
        }
        if let [arm] = self.arms.as_slice() {
            let (o, _) = self.crossing(*arm);
            let y = unit(cross(m.axis, arm.axis));
            let back = cross(m.axis, y);
            for (a, b) in [(mul(y, -1.), back), (back, y)] {
                for (side, end) in ends.iter_mut().enumerate() {
                    let edge = corner::circle(m.at(side as f64 * m.len), m.r, a, b);
                    shell.patch(vec![corner::circle(o, m.r, a, b), edge.clone()], add(a, b));
                    end.push(edge)
                }
            }
        }
        let [base, top] = ends;
        shell.plane(base, mul(m.axis, -1.));
        shell.plane(top, m.axis);
        Ok((shell, gap))
    }
    fn panels(&self, r: f64, count: usize) -> R<(Shell, f64)> {
        if self.equal() {
            return self.equal_panels(r, count);
        }
        let m = self.main;
        let mut shell = Shell::default();
        let mut caps = [vec![], vec![]];
        let mut gap: f64 = 0.;
        for &arm in &self.arms {
            let mut cap = vec![];
            for i in 0..4 * count {
                let rows = (0..=12)
                    .map(|j| self.section(arm, r, (i * 12 + j) as f64 / (count * 12) as f64))
                    .collect::<R<Vec<_>>>()?;
                gap = gap.max(fit::strip(&mut shell, &rows)?);
                let rim = |index: usize| {
                    fit::interpolate(std::array::from_fn(|k| {
                        *rows[2 * k][index].0.last().unwrap()
                    }))
                };
                cap.push(rim(1)?);
                match i / count {
                    1 => caps[1].push(rim(0)?),
                    3 => caps[0].push(rim(0)?),
                    _ => (),
                }
            }
            shell.plane(cap, arm.axis);
        }
        if self.arms.len() == 1 {
            let y = unit(cross(m.axis, self.arms[0].axis));
            let x = cross(y, m.axis);
            for (a, b) in [(mul(y, -1.), mul(x, -1.)), (mul(x, -1.), y)] {
                let arc = |z| corner::circle(m.at(z), m.r, a, b);
                for i in 0..count {
                    let net = (0..7)
                        .map(|j| arc(m.len * (i * 6 + j) as f64 / (count * 6) as f64))
                        .collect();
                    shell.patch(net, add(a, b));
                }
                caps[1].push(arc(m.len));
            }
            for (a, b) in [(y, mul(x, -1.)), (mul(x, -1.), mul(y, -1.))] {
                caps[0].push(corner::circle(m.origin, m.r, a, b))
            }
        }
        let [base, top] = caps;
        shell.plane(base, mul(m.axis, -1.));
        shell.plane(top, m.axis);
        Ok((shell, gap))
    }
    pub fn blend(&self, r: f64) -> R<Shell> {
        for count in [4, 8, 12, 16] {
            let (mut shell, mut gap) = self.panels(r, count)?;
            if let Some(bore) = &self.bore {
                let (inside, error) = bore.panels(r, count)?;
                gap = gap.max(error);
                // Replace each pair of end disks by an annulus, then turn
                // the bore patches inside out before sewing the inner wall.
                let mut full = Shell::default();
                for (outer, inner) in shell.0.into_iter().zip(inside.0) {
                    match (outer.support, inner.support) {
                        (Support::Patch(a), Support::Patch(b)) => {
                            let n = |s: &Patch| {
                                let [_, u, v] = s.jet(0.5, 0.5);
                                cross(u, v)
                            };
                            let (na, nb) = (n(&a), n(&b));
                            full.patch(a.net, na);
                            full.patch(b.net, mul(nb, -1.));
                        }
                        (Support::Plane(n), Support::Plane(_)) => {
                            for (a, b) in outer.edges.into_iter().zip(inner.edges) {
                                full.patch(vec![a, b], n)
                            }
                        }
                        _ => return Err(BAD.into()),
                    }
                }
                shell = full;
            }
            if gap < 2e-7 {
                return Ok(shell);
            }
        }
        Err("Branch contact fitting tolerance exhausted".into())
    }
}

#[test]
fn quadrants_match_angles_across_both_wraps() {
    for i in -384..=384 {
        let t = i as f64 / 96.;
        let (s, c) = quarter_turns(t);
        let (a, b) = (t * HALF).sin_cos();
        assert!((s - a).abs().max((c - b).abs()) < 2e-15);
    }
}
