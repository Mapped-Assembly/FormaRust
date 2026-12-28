//! Closed rational extrusion charts. Recover the exact oriented section
//! before looking at any projection or display subdivisions.
use super::*;

impl Patch {
    pub(in crate::workbench) fn sweep(&self) -> R<Option<kernel::Solid>> {
        let n = self.net.len();
        if self.v.degree != 1
            || self.net.first().is_none_or(|r| r.len() != 2)
            || n < 4
            || self.net.first() != self.net.last()
        {
            return Ok(None);
        }
        self.v.validate(2)?;
        if !(4..=56).contains(&self.steps)
            || !(1..=2).contains(&self.u.degree)
            || n > 65
            || self
                .net
                .iter()
                .any(|r| r.len() != 2 || r.iter().any(|p| !(0.001..=1000.).contains(&p[3])))
        {
            return Err("Invalid ruled spline net".into());
        }
        let d = self.u.degree;
        let k = &self.u.knots;
        // Piecewise Bezier spans with full interior multiplicity. The
        // end controls coincide. Accept either a clamped seam or exterior
        // knots of a cyclic extension on the active interval [0,1].
        if !(n - 1).is_multiple_of(d)
            || k.len() != n + d + 1
            || k[1] != 0.
            || k[n] != 1.
            || k.windows(2).any(|p| p[0] > p[1])
            || (1..=n)
                .step_by(d)
                .any(|i| k[i] != k[i + d - 1] || i < n && k[i + d] - k[i] < 1e-9)
        {
            return Err("Expected joined linear or quadratic Bezier spans".into());
        }
        let xyz = |p: [f64; 4]| [p[0], p[1], p[2]];
        let origin = xyz(self.net[0][0]);
        let travel = sub(xyz(self.net[0][1]), origin);
        positive(norm(travel))?;
        let z = unit(travel);
        let chord = sub(xyz(self.net[1][0]), origin);
        positive(norm(chord))?;
        let y = unit(cross(z, chord));
        let x = cross(y, z);
        let mut points = vec![];
        for r in &self.net {
            let p = sub(xyz(r[0]), origin);
            if !x[0].is_finite()
                || dot(p, z).abs() > 1e-10
                || norm(sub(sub(xyz(r[1]), xyz(r[0])), travel)) > 1e-10
                || r[0][3] != r[1][3]
            {
                return Err(
                    "Expected perpendicular translation of a planar rational section".into(),
                );
            }
            points.push([dot(p, x), dot(p, y), 0.]);
        }
        let mut wire = vec![];
        for i in (0..n - 1).step_by(d) {
            let (a, b) = (points[i], points[i + d]);
            if d == 1 {
                wire.push(kernel::Edge::line(a, b));
                continue;
            }
            let t = points[i + 1];
            let (u, v) = (sub(t, a), sub(b, t));
            let [wa, wt, wb] = [i, i + 1, i + 2].map(|j| self.net[j][0][3]);
            let turn = cross(u, v)[2];
            if norm(u) < EPS || norm(v) < EPS || norm(sub(a, b)) < EPS {
                return Err("Collapsed spline span".into());
            }
            if turn.abs() < 1e-12 && dot(u, v) > 0. {
                wire.push(kernel::Edge::line(a, b));
                continue;
            }
            // Equal tangent lengths plus the rational half-angle identity
            // characterize the circular conic independently of parameter speed.
            let cosine = dot(unit(u), unit(v));
            if turn.abs() < 1e-12
                || (norm(u) - norm(v)).abs() > 1e-10
                || (wt * wt / (wa * wb) - (1. + cosine) * 0.5).abs() > 1e-12
            {
                return Err("Ruled section needs line or circular spans".into());
            }
            let r = norm(u) * (1. + cosine) / cross(unit(u), unit(v))[2];
            let c = add(a, mul(unit([-u[1], u[0], 0.]), r));
            if !r.is_finite() || (norm(sub(b, c)) - r.abs()).abs() > 1e-9 {
                return Err("Unresolved circular span".into());
            }
            wire.push(kernel::Edge::arc(a, b, c, turn > 0.));
        }
        if kernel::signed_area(&wire) < 0. {
            wire = wire.into_iter().rev().map(kernel::Edge::reverse).collect();
        }
        let mut solid = kernel::Solid::extrude(wire, norm(travel))?;
        solid.align([x, y, z], origin);
        Ok(Some(solid))
    }
}
