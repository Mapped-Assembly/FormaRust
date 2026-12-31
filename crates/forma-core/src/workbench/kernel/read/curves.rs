//! Part 21 B-spline curves shared by wireframe and pcurve import.
use super::*;
use crate::workbench::spline::{path::Curve, sheet::Axis};
const BAD: &str = "Unsupported STEP spline curve";
pub(super) struct Data {
    pub degree: usize,
    pub knots: Vec<f64>,
    pub poles: Vec<[f64; 4]>,
    closed: bool,
}
impl Data {
    pub fn domain(&self) -> [f64; 2] {
        [self.knots[self.degree], self.knots[self.poles.len()]]
    }
    // STEP lifts can have degree up to 24. Keep these separate from
    // editable poles and use a bounded homogeneous de Boor evaluation.
    pub fn point(&self, t: f64) -> P {
        let k = &self.knots;
        let p = self.degree;
        let span = k.partition_point(|&x| x <= t).min(self.poles.len()) - 1;
        let mut rows = [[0.; 4]; 25];
        for (dst, &[x, y, z, w]) in rows.iter_mut().zip(&self.poles[span - p..=span]) {
            *dst = [x * w, y * w, z * w, w]
        }
        for r in 1..=p {
            for j in (r..=p).rev() {
                let i = span - p + j;
                let f = (t - k[i]) / (k[i + p - r + 1] - k[i]);
                for d in 0..4 {
                    rows[j][d] = (1. - f) * rows[j - 1][d] + f * rows[j][d]
                }
            }
        }
        let [x, y, z, w] = rows[p];
        [x / w, y / w, z / w]
    }
    fn editable(mut self) -> R<Curve> {
        let p = self.degree;
        let periodic = self.closed && self.knots[0] != self.knots[p];
        if periodic {
            let n = self.poles.len() - p;
            if self.poles[..p] != self.poles[n..] {
                return Err(BAD.into());
            }
            self.poles.truncate(n)
        }
        let curve = Curve {
            axis: Axis {
                degree: p,
                knots: self.knots,
                periodic,
            },
            controls: self.poles,
            tolerance_mm: 0.05,
        };
        curve.path(Pose::default())?;
        Ok(curve)
    }
}
pub(super) fn knots(s: &str) -> R<(&str, &str)> {
    for spec in [
        ".UNSPECIFIED.",
        ".PIECEWISE_BEZIER_KNOTS.",
        ".QUASI_UNIFORM_KNOTS.",
        ".UNIFORM_KNOTS.",
    ] {
        if let Some(parts) = s.split_once(&format!("),{spec})")) {
            return Ok(parts);
        }
    }
    Err(BAD.into())
}
impl Model<'_> {
    pub(super) fn bspline(&self, e: &Entity, uv: bool) -> R<Data> {
        if e.refs.len() > 4096 || e.raw.len() > 256000 {
            return Err(BAD.into());
        }
        let rational = e.raw.starts_with("(BOUNDED_CURVE()");
        let prefix = if rational {
            "(BOUNDED_CURVE()B_SPLINE_CURVE("
        } else {
            "B_SPLINE_CURVE_WITH_KNOTS('',"
        };
        let (d, s) = e
            .raw
            .strip_prefix(prefix)
            .and_then(|s| s.split_once(",("))
            .ok_or(BAD)?;
        let degree = d.parse::<usize>().map_err(|_| BAD)?;
        let n = e.refs.len();
        if !(1..=24).contains(&degree) || n <= degree {
            return Err(BAD.into());
        }
        let (ids, s) = s.split_once("),").ok_or(BAD)?;
        if ids.split(',').count() != n
            || !ids.split(',').all(|id| {
                id.strip_prefix('#')
                    .is_some_and(|x| x.parse::<Index>().is_ok())
            })
        {
            return Err(BAD.into());
        }
        let (_, s) = s.split_once(',').ok_or(BAD)?;
        let (closed, s) = s.split_once(',').ok_or(BAD)?;
        if !matches!(closed, ".T." | ".F." | ".U.") {
            return Err(BAD.into());
        }
        let s = s
            .strip_prefix(if rational {
                ".F.)B_SPLINE_CURVE_WITH_KNOTS(("
            } else {
                ".F.,("
            })
            .ok_or(BAD)?;
        let (spec, tail) = knots(s)?;
        let (counts, values) = spec.split_once("),(").ok_or(BAD)?;
        let mut k = vec![];
        let mut values = values.split(',');
        for count in counts.split(',') {
            let count = count.parse::<usize>().map_err(|_| BAD)?;
            let x = number(values.next().ok_or(BAD)?)?;
            if !(1..=degree + 1).contains(&count)
                || k.len() + count > n + degree + 1
                || k.last().is_some_and(|y| *y >= x)
                || (count > degree && !k.is_empty() && k.len() != n)
            {
                return Err(BAD.into());
            }
            k.extend(std::iter::repeat_n(x, count));
        }
        if values.next().is_some()
            || k.len() != n + degree + 1
            || k[degree] >= k[n]
            || k[degree] == k[degree + 1]
            || k[n - 1] == k[n]
        {
            return Err(BAD.into());
        }
        let weights = if rational {
            tail.strip_prefix("CURVE()GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_CURVE((")
                .and_then(|s| s.strip_suffix("))REPRESENTATION_ITEM(''))"))
                .ok_or(BAD)?
                .split(',')
                .map(number)
                .collect::<R<Vec<_>>>()?
        } else if tail.is_empty() {
            vec![1.; n]
        } else {
            return Err(BAD.into());
        };
        if weights.len() != n || weights.iter().any(|w| *w <= 0.) {
            return Err(BAD.into());
        }
        let mut poles = vec![];
        for (&id, w) in e.refs.iter().zip(weights) {
            let [x, y, z] = if uv {
                let [x, y] = self.uv_point(id)?;
                [x, y, 0.]
            } else {
                self.point(id, "CARTESIAN_POINT")?
            };
            poles.push([x, y, z, w])
        }
        Ok(Data {
            degree,
            knots: k,
            poles,
            closed: closed == ".T.",
        })
    }
    fn standalone(&self, entry: &Entity) -> R<Curve> {
        if entry.kind != "TRIMMED_CURVE" {
            return self.bspline(entry, false)?.editable();
        }
        let params = entry
            .raw
            .split("PARAMETER_VALUE(")
            .skip(1)
            .map(|s| number(s.split_once(')').ok_or(BAD)?.0))
            .collect::<R<Vec<_>>>()?;
        if params.len() != 2 || !entry.raw.ends_with(".T.,.PARAMETER.)") {
            return Err(BAD.into());
        }
        let data = self.bspline(self.get(entry.id(0)?, "")?, false)?;
        let [lo, hi] = data.domain();
        let (a, b) = (params[0], params[1]);
        if a < lo || b > hi || a >= b {
            return Err(BAD.into());
        }
        if entry.refs.len() == 3 {
            for (i, t) in [a, b].into_iter().enumerate() {
                if norm(sub(
                    self.point(entry.id(i + 1)?, "CARTESIAN_POINT")?,
                    data.point(t),
                )) > 1e-6
                {
                    return Err(BAD.into());
                }
            }
        } else if entry.refs.len() != 1 {
            return Err(BAD.into());
        }
        let mut c = data.editable()?;
        if a == lo && b == hi {
            return Ok(c);
        }
        if c.axis.periodic {
            return Err("Partial periodic STEP curve trim".into());
        }
        let p = c.axis.degree;
        for t in [a, b] {
            while c.axis.knots.iter().filter(|&&x| x == t).count() < p {
                c.insert(t)?
            }
        }
        let start = c.axis.knots.partition_point(|&x| x <= a) - p - 1;
        let end = c.axis.knots.partition_point(|&x| x < b);
        c.controls = c.controls[start..end].to_vec();
        c.axis.knots = c.axis.knots[start..=end + p].to_vec();
        c.axis.knots[0] = a;
        *c.axis.knots.last_mut().unwrap() = b;
        Ok(c)
    }
    pub(super) fn wireframe(&self, sets: &[&Entity]) -> R<String> {
        let mut nodes = vec![];
        for set in sets {
            if set.refs.is_empty() || set.refs.len() + nodes.len() > 32 {
                return Err(BAD.into());
            }
            for &item in &set.refs {
                let curve = self.standalone(self.get(item, "")?)?;
                nodes.push(Node {
                    step_assembly: None,
                    finish: None,
                    id: nodes.len() as Id + 1,
                    name: String::new(),
                    material: String::new(),
                    pose: Pose::default(),
                    feature: Kind::Curve {
                        curve: Box::new(curve),
                    },
                });
            }
        }
        check_reload(&nodes)?;
        build(&nodes)?;
        let doc = json!({"version":1,"nodes":nodes});
        limits(&doc)?;
        Ok(doc.to_string())
    }
}
