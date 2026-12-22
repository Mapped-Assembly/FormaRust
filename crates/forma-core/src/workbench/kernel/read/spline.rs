//! Decode clamped rational STEP patches bounded by four straight stock edges.
//! Reuse the solid reader for topology, side faces and the planar base.
use super::*;
use crate::workbench::spline::{Patch, Spline};

fn axis(p: &str, m: &str, k: &str) -> R<Spline> {
    let degree = p.parse().map_err(|_| "Bad spline degree")?;
    let mult = m.split(',').collect::<Vec<_>>();
    let vals = k.split(',').collect::<Vec<_>>();
    if mult.len() != vals.len() || mult.len() > 23 {
        return Err("Spline knot count".into());
    }
    let mut knots = vec![];
    for (n, x) in mult.into_iter().zip(vals) {
        let n = n.parse::<usize>().map_err(|_| "Bad knot multiplicity")?;
        if !(1..=7).contains(&n) {
            return Err("Invalid knot multiplicity".into());
        }
        knots.extend(std::iter::repeat_n(number(x)?, n))
    }
    Ok(Spline { degree, knots })
}
impl Entity<'_> {
    pub(super) fn rational(&self) -> bool {
        self.raw.starts_with("(BOUNDED_SURFACE()B_SPLINE_SURFACE(")
    }
}

impl Model<'_> {
    pub(super) fn patch(&self, e: &Entity) -> R<(Patch, Pose)> {
        let err = "Unsupported STEP spline layout";
        if e.refs.len() > 256 || e.raw.len() > 64000 {
            return Err(err.into());
        }
        let rest = e
            .raw
            .strip_prefix("(BOUNDED_SURFACE()B_SPLINE_SURFACE(")
            .ok_or(err)?;
        let (p, rest) = rest.split_once(',').ok_or(err)?;
        let (q, rest) = rest.split_once(",((").ok_or(err)?;
        let (points, rest) = rest
            .split_once(")),.UNSPECIFIED.,.F.,.F.,.F.)B_SPLINE_SURFACE_WITH_KNOTS((")
            .ok_or(err)?;
        let (k, rest) = rest
            .split_once(
                "),.UNSPECIFIED.)GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE(((",
            )
            .ok_or(err)?;
        let k = k.split("),(").collect::<Vec<_>>();
        let [mu, mv, ku, kv] = k.as_slice() else {
            return Err(err.into());
        };
        let u = axis(p, mu, ku)?;
        let v = axis(q, mv, kv)?;
        let weights = rest
            .strip_suffix(")))REPRESENTATION_ITEM('')SURFACE())")
            .ok_or(err)?;
        let rows = points.split("),(").collect::<Vec<_>>();
        let weights = weights.split("),(").collect::<Vec<_>>();
        if rows.len() != weights.len() || !(2..=16).contains(&rows.len()) {
            return Err(err.into());
        }
        let mut net: Vec<Vec<[f64; 4]>> = vec![];
        for (row, w) in rows.into_iter().zip(weights) {
            let ids = row.split(',').collect::<Vec<_>>();
            let vals = w.split(',').collect::<Vec<_>>();
            if ids.len() != vals.len()
                || !(2..=16).contains(&ids.len())
                || net.first().is_some_and(|r| r.len() != ids.len())
            {
                return Err(err.into());
            }
            let mut controls = vec![];
            for (id, w) in ids.into_iter().zip(vals) {
                let id = id
                    .strip_prefix('#')
                    .and_then(|s| s.parse().ok())
                    .ok_or(err)?;
                let [x, y, z] = self.point(id, "CARTESIAN_POINT")?;
                controls.push([x, y, z, number(w)?])
            }
            net.push(controls)
        }
        let pos = |i: usize, j: usize| {
            let [x, y, z, _] = net[i][j];
            [x, y, z]
        };
        let a = pos(0, 0);
        let x = unit(sub(pos(net.len() - 1, 0), a));
        let y = unit(sub(pos(0, net[0].len() - 1), a));
        let z = cross(x, y);
        if !norm(z).is_finite() || dot(x, y).abs() > 1e-9 {
            return Err("Expected rectangular spline rim".into());
        }
        let h = x[0].hypot(x[1]);
        let (yaw, roll) = if h < 1e-10 {
            ((-y[0]).atan2(y[1]), 0.)
        } else {
            (x[1].atan2(x[0]), y[2].atan2(z[2]))
        };
        let pose = Pose {
            yaw: yaw.to_degrees(),
            pitch: (-x[2]).atan2(h).to_degrees(),
            roll: roll.to_degrees(),
            ..Pose::default()
        };
        Ok((
            Patch {
                u,
                v,
                net,
                steps: 24,
            },
            pose,
        ))
    }
}

pub(super) fn restore(mut patch: Patch, pose: &mut Pose, shape: &Solid) -> R<Kind> {
    let [l] = shape.layers.as_slice() else {
        return Err("Expected one layer under spline".into());
    };
    let [w] = l.loops.as_slice() else {
        return Err("Unsupported spline trims".into());
    };
    if w.len() != 4 || w.iter().any(|e| e.center.is_some()) {
        return Err("Expected four straight spline trims".into());
    }
    let axes = BASIS.map(|p| rotate(p, *pose));
    [pose.x, pose.y, pose.z] = mul(axes[2], l.lo);
    let n = patch.net.len();
    let m = patch.net[0].len();
    let mut ys = vec![];
    for (i, row) in patch.net.iter_mut().enumerate() {
        let mut x = 0.;
        for (j, p) in row.iter_mut().enumerate() {
            let [a, b, c, weight] = *p;
            let q = axes.map(|u| dot(u, [a, b, c]));
            if j == 0 {
                x = q[0]
            }
            if i == 0 {
                ys.push(q[1])
            }
            let rim = i == 0 || j == 0 || i == n - 1 || j == m - 1;
            let x_rail = i == 0 || i == n - 1;
            let y_rail = j == 0 || j == m - 1;
            if x_rail && (x - q[0]).abs() > EPS
                || y_rail && (ys[j] - q[1]).abs() > EPS
                || rim && (q[2] - l.hi).abs() > EPS
            {
                return Err("Spline control net does not match stock".into());
            }
            *p = [
                if x_rail { x } else { q[0] },
                if y_rail { ys[j] } else { q[1] },
                if rim { l.hi - l.lo } else { q[2] - l.lo },
                weight,
            ];
        }
    }
    patch.validate()?;
    for p in [
        patch.net[0][0],
        patch.net[0][m - 1],
        patch.net[n - 1][0],
        patch.net[n - 1][m - 1],
    ] {
        if !w.iter().any(|e| near(e.a, xy(p[0], p[1]))) {
            return Err("Spline and shell corners disagree".into());
        }
    }
    Ok(Kind::Nurbs { patch })
}
