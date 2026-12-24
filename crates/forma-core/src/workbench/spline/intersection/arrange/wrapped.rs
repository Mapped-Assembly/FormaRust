//! A closed tensor net can fold around the stock. Split at full-multiplicity
//! knots into individual rational wall charts, each with its own projection.
use super::*;

impl Program {
    pub(in crate::workbench) fn wrapped(p: &Patch, id: Id) -> R<Self> {
        let n = p.net.len();
        let m = p.net[0].len();
        let d = p.u.degree;
        p.v.validate(m)?;
        let k = &p.u.knots;
        if !(2..=6).contains(&d)
            || !(4..=56).contains(&p.steps)
            || n > 65
            || !(n - 1).is_multiple_of(d)
            || (n - 1) / d < 3
            || k.len() != n + d + 1
            || k[1] != 0.
            || k[n] != 1.
            || k.windows(2).any(|q| q[1] < q[0])
            || (1..=n)
                .step_by(d)
                .any(|i| k[i] != k[i + d - 1] || i < n && k[i + d] - k[i] < 1e-9)
            || p.net
                .iter()
                .any(|row| row.len() != m || row.iter().any(|q| !(0.001..=1000.).contains(&q[3])))
        {
            return Err("Expected a closed net of joined Bezier walls".into());
        }
        let xyz = |q: [f64; 4]| [q[0], q[1], q[2]];
        let base = xyz(p.net[0][0]);
        let travel = sub(xyz(p.net[0][m - 1]), base);
        let depth = norm(travel);
        positive(depth)?;
        let y = unit(travel);
        let mut supports = vec![];
        let mut radius = depth;
        let mut expr = Expr::Constant(true);
        for i in (0..n - 1).step_by(d) {
            let origin = xyz(p.net[i][0]);
            let delta = sub(xyz(p.net[i + d][0]), origin);
            positive(norm(delta))?;
            let x = unit(delta);
            let z = cross(x, y);
            if dot(x, y).abs() > 1e-11 || dot(sub(origin, base), y).abs() > 1e-10 {
                return Err("Nonplanar wrapped section".into());
            }
            // Each outward lobe stays behind all the other chord planes.
            // This makes the intersection of the chart predicates the
            // actual finite solid, including near corners.
            for (j, row) in p.net.iter().enumerate() {
                if !(i..=i + d).contains(&j)
                    && row.iter().any(|&q| dot(sub(xyz(q), origin), z) > 1e-10)
                {
                    return Err("Overlapping or reversed wrapped sections".into());
                }
            }
            let mut net = vec![];
            for (u, row) in p.net[i..=i + d].iter().enumerate() {
                let mut local = vec![];
                for (v, &q) in row.iter().enumerate() {
                    radius = radius.max(norm(sub(xyz(q), base)));
                    let r = sub(xyz(q), origin);
                    let (a, b, c) = (dot(r, x), dot(r, y), dot(r, z));
                    if c < -1e-10
                        || (u == 0 || u == d) && c.abs() > 1e-10
                        || (a - dot(sub(xyz(row[0]), origin), x)).abs() > 1e-10
                        || (b - dot(sub(xyz(p.net[0][v]), base), y)).abs() > 1e-10
                        || u > 0 && a - dot(sub(xyz(p.net[i + u - 1][v]), origin), x) < 0.001
                        || v > 0 && b - dot(sub(xyz(row[v - 1]), origin), y) < 0.001
                    {
                        return Err(
                            "Wrapped charts require ordered coordinates and shared straight rails"
                                .into(),
                        );
                    }
                    local.push([a, b, c, q[3]]);
                }
                net.push(local)
            }
            let u = Spline {
                degree: d,
                knots: [vec![0.; d + 1], vec![1.; d + 1]].concat(),
            };
            let patch = Patch {
                u,
                v: p.v.clone(),
                net,
                steps: p.steps,
            };
            let index = supports.len();
            expr = expr.join(Mode::Intersect, Expr::Half(index));
            supports.push(Support {
                origin,
                axes: [x, y, z],
                radius: 0.,
                sheet: Some(patch),
                affine: false,
                id,
                index,
            });
        }
        for (origin, normal) in [(base, mul(y, -1.)), (add(base, travel), y)] {
            let index = supports.len();
            expr = expr.join(Mode::Intersect, Expr::Half(index));
            supports.push(Support {
                origin,
                axes: axes(normal),
                radius: 0.,
                sheet: None,
                affine: false,
                id,
                index,
            });
        }
        Ok(Self {
            surfaces: supports,
            expr,
            center: base,
            radius: radius * 1.1,
        })
    }
}
