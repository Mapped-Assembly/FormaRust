//! Section fillets between independently parameterized NURBS graphs.
//! Solve the intersection of the two signed normal offsets in each
//! transverse plane. Never infer curvature from a display triangle.
use super::*;
const BAD: &str = "Trim splits, becomes tangent or leaves the support";
pub(super) struct Pair {
    faces: [Patch; 2],
    ids: [Id; 2],
    axis: usize,
    lo: P,
    hi: P,
    sign: f64,
}
impl Pair {
    pub fn read(a: &Body, b: &Body, mode: Mode) -> Option<(Self, Solid)> {
        let (Skin::Roof(x), s) = a.patch.as_ref()? else {
            return None;
        };
        let (Skin::Roof(y), t) = b.patch.as_ref()? else {
            return None;
        };
        if mode == Mode::Cut || s.axes != t.axes || s.origin != t.origin {
            return None;
        }
        let (lo, hi) = (x.at(0., 0.), x.at(1., 1.));
        if lo[..2] != y.at(0., 0.)[..2] || hi[..2] != y.at(1., 1.)[..2] {
            return None;
        }
        let sign = if mode == Mode::Union { 1. } else { -1. };
        for axis in 0..2 {
            let mut p = Self {
                faces: [x.clone(), y.clone()],
                ids: [a.id, b.id],
                axis,
                lo,
                hi,
                sign,
            };
            if (lo[2] - y.at(0., 0.)[2]) * sign < 0. {
                p.faces.swap(0, 1);
                p.ids.swap(0, 1)
            }
            if (0..=8).all(|i| p.seam(i as f64 / 8.).is_ok()) {
                return Some((p, s.clone()));
            }
        }
        None
    }
    fn point(&self, t: f64, y: f64) -> P {
        let mut p = self.lo;
        p[self.axis] += t * (self.hi[self.axis] - self.lo[self.axis]);
        p[1 - self.axis] = y;
        p
    }
    fn jet(&self, i: usize, t: f64, y: f64) -> R<(P, P)> {
        let mut p = self.point(t, y);
        let h = self.faces[i].height(p)?;
        p[2] = h[2];
        let mut n = BASIS[2];
        n[1 - self.axis] = -h[1 - self.axis];
        Ok((p, unit(n)))
    }
    fn seam(&self, t: f64) -> R<P> {
        let k = 1 - self.axis;
        let (lo, hi) = (self.lo[k], self.hi[k]);
        let mut y = (lo + hi) * 0.5;
        // Require a single transverse crossing, with consistent face ownership.
        let mut bracket = (lo, hi);
        for j in 0..=12 {
            let v = lo + (hi - lo) * j as f64 / 12.;
            let q = self.point(t, v);
            let a = self.faces[0].height(q)?;
            let b = self.faces[1].height(q)?;
            if self.sign * (a[k] - b[k]) >= -1e-5
                || (j == 0 && self.sign * (a[2] - b[2]) <= EPS)
                || (j == 12 && self.sign * (a[2] - b[2]) >= -EPS)
            {
                return Err(BAD.into());
            }
        }
        for _ in 0..32 {
            let q = self.point(t, y);
            let a = self.faces[0].height(q)?;
            let b = self.faces[1].height(q)?;
            let d = a[2] - b[2];
            if d.abs() < 1e-11 {
                return Ok(self.jet(0, t, y)?.0);
            }
            if d * self.sign > 0. {
                bracket.0 = y
            } else {
                bracket.1 = y
            }
            let next = y - d / (a[k] - b[k]);
            y = if next > bracket.0 && next < bracket.1 {
                next
            } else {
                (bracket.0 + bracket.1) * 0.5
            };
        }
        Err(BAD.into())
    }
    pub fn targets(&self, s: &Solid, picks: &mut Picks) -> R<()> {
        let path = (0..=32)
            .map(|i| self.seam(i as f64 / 32.).map(|p| s.world(p)))
            .collect::<R<Vec<_>>>()?;
        picks.push(
            FREE,
            format!("free/{}/{}/{}", self.axis, self.ids[0], self.ids[1]),
            &path,
        );
        Ok(())
    }
    fn contacts(&self, t: f64, r: f64) -> R<(P, P, Option<Rail>)> {
        let k = 1 - self.axis;
        let seam = self.seam(t)?;
        if r == 0. {
            return Ok((seam, seam, None));
        }
        let mut u = seam[k];
        let mut v = u;
        let offset = |i, y| -> R<(P, P, P)> {
            if y <= self.lo[k] + EPS || y >= self.hi[k] - EPS {
                return Err("Fillet reaches a side wall".into());
            }
            let (q, n) = self.jet(i, t, y)?;
            Ok((q, n, add(q, mul(n, r * self.sign))))
        };
        for _ in 0..24 {
            let (a, n, c) = offset(0, u)?;
            let (b, m, d) = offset(1, v)?;
            let gap = sub(d, c);
            let wedge = |a: P, b: P| a[k] * b[2] - b[k] * a[2];
            if norm(gap) < 1e-10 {
                if u >= seam[k] - EPS || v <= seam[k] + EPS || c[2] - r <= EPS {
                    return Err(BAD.into());
                }
                let mut arc = corner::circle(c, r, mul(n, -self.sign), mul(m, -self.sign));
                arc[0] = pole(a, 1.);
                arc[2] = pole(b, 1.);
                return Ok((a, b, Some(arc)));
            }
            let h = (self.hi[k] - self.lo[k]) * 1e-6;
            let partial = |i, y| -> R<P> {
                let du = mul(sub(offset(i, y + h)?.2, offset(i, y - h)?.2), 0.5 / h);
                if du[k] <= 1e-5 {
                    return Err("Radius folds a normal offset".into());
                }
                Ok(du)
            };
            let (x, y) = (partial(0, u)?, partial(1, v)?);
            let det = wedge(x, y);
            if det.abs() < 1e-8 {
                return Err(BAD.into());
            }
            u += wedge(gap, y) / det;
            v += wedge(gap, x) / det;
        }
        Err(BAD.into())
    }
    fn section(&self, t: f64, r: f64, parts: usize) -> R<(fit::Section, f64)> {
        let k = 1 - self.axis;
        let (a, b, arc) = self.contacts(t, r)?;
        let mut gap: f64 = 0.;
        let left = self.jet(0, t, self.lo[k])?.0;
        let right = self.jet(1, t, self.hi[k])?.0;
        let base = |mut q: P| {
            q[2] = 0.;
            q
        };
        let mut row = vec![(line(base(left), left), mul(BASIS[k], -1.))];
        for (i, (start, end)) in [(self.lo[k], a[k]), (b[k], self.hi[k])]
            .into_iter()
            .enumerate()
        {
            for j in 0..parts {
                let mut data = [[0.; 4]; 7];
                let pt = |v: f64| {
                    self.jet(i, t, start + (end - start) * (j as f64 + v) / parts as f64)
                        .map(|v| v.0)
                };
                for (m, q) in data.iter_mut().enumerate() {
                    *q = pole(pt(m as f64 / 6.)?, 1.)
                }
                let edge = fit::interpolate(data)?;
                for m in (1..12).step_by(2) {
                    let v = m as f64 / 12.;
                    gap = gap.max(norm(sub(pt(v)?, xyz(fit::eval(&edge, v)))))
                }
                row.push((edge, BASIS[2]))
            }
            if i == 0 {
                if let Some(e) = &arc {
                    row.push((e.clone(), BASIS[2]))
                }
            }
        }
        row.push((line(right, base(right)), BASIS[k]));
        row.push((line(base(right), base(left)), mul(BASIS[2], -1.)));
        Ok((row, gap))
    }
    pub fn blend(&self, start: f64, end: f64) -> R<Shell> {
        let mut spans = 2;
        let mut parts = 1;
        loop {
            let mut shell = Shell::default();
            let (mut across, mut along) = (0_f64, 0_f64);
            for i in 0..spans {
                let mut rows = vec![];
                for j in 0..=12 {
                    let t = (12 * i + j) as f64 / (12 * spans) as f64;
                    let (row, gap) = self.section(t, start + t * (end - start), parts)?;
                    across = across.max(gap);
                    rows.push(row)
                }
                along = along.max(fit::strip(&mut shell, &rows)?);
                for (j, side) in [(0, -1.), (12, 1.)] {
                    if (j == 0 && i == 0) || (j == 12 && i + 1 == spans) {
                        shell.plane(
                            rows[j].iter().map(|e| e.0.clone()).collect(),
                            mul(BASIS[self.axis], side),
                        )
                    }
                }
            }
            if across <= 2e-7 && along <= 2e-7 {
                return Ok(shell);
            }
            if across > 2e-7 {
                parts *= 2
            }
            if along > 2e-7 {
                spans *= 2
            }
            if spans > 32 || parts > 16 || spans * (parts * 2 + 4) > 240 {
                return Err("Surface contact fitting tolerance exhausted".into());
            }
        }
    }
}
