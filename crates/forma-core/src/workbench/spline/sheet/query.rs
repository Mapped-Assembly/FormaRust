//! Read-only queries on the mathematical surface in world coordinates.
use super::super::path::Path;
use super::curve::{Arc, U};
use super::*;
mod contact;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Query {
    Evaluate {
        uv: U,
    },
    Project {
        point: P,
    },
    Intersect {
        #[serde(default)]
        controls: Vec<P>,
        #[serde(default)]
        curve: Option<Id>,
    },
}
fn frame(p: &Patch, q: U) -> Value {
    let [point, du, dv] = p.jet(q[0], q[1]);
    json!({"uv":q,"point":point,"du":du,"dv":dv,"normal":unit(cross(du,dv))})
}
fn stations(axis: &Spline) -> Vec<f64> {
    let mut s: Vec<_> = (0..=8).map(|i| i as f64 / 8.).collect();
    for w in axis.knots.windows(2) {
        if w[0] >= 0. && w[1] <= 1. && w[0] < w[1] {
            s.push((w[0] + w[1]) * 0.5)
        }
    }
    s.sort_by(f64::total_cmp);
    s.dedup();
    s
}
fn seeds(p: &Patch) -> Vec<U> {
    let v = stations(&p.v);
    stations(&p.u)
        .into_iter()
        .flat_map(|u| v.iter().map(move |&v| [u, v]))
        .collect()
}
impl Surface {
    fn project(&self, p: &Patch, target: P) -> R<Value> {
        let distance = |[u, v]: U| norm(sub(p.jet(u, v)[0], target));
        let mut best = (f64::INFINITY, [0.; 2]);
        for mut q in seeds(p) {
            for _ in 0..36 {
                let [x, a, b] = p.jet(q[0], q[1]);
                let n = cross(a, b);
                let d = dot(n, n);
                if d < 1e-24 {
                    break;
                }
                let r = sub(target, x);
                let step = [dot(cross(r, b), n) / d, dot(cross(a, r), n) / d];
                let mut f = 1.;
                while f >= 1. / 1024. {
                    let trial = self.wrap([q[0] + f * step[0], q[1] + f * step[1]]);
                    if distance(trial) < norm(r) - 1e-14 {
                        q = trial;
                        break;
                    }
                    f *= 0.5;
                }
                if f < 1. / 1024. || norm(r) < 1e-12 {
                    break;
                }
            }
            let e = distance(q);
            if e < best.0 && !self.cut(q) {
                best = (e, q);
            }
        }
        // A constrained minimum can lie on any edge, including the rim of a hole.
        let mut edges = vec![];
        for x in [0., 1.] {
            if !self.u.periodic {
                edges.push(Arc([x, 0.], None, [x, 1.]))
            }
            if !self.v.periodic {
                edges.push(Arc([0., x], None, [1., x]))
            }
        }
        edges.extend(self.trims.iter().flat_map(Trim::arcs));
        for edge in edges {
            let pos = |t| self.wrap(edge.eval(t));
            let eval = |t| distance(pos(t));
            let samples = 32;
            let values: Vec<_> = (0..=samples)
                .map(|i| eval(i as f64 / samples as f64))
                .collect();
            for i in 0..=samples {
                if (i > 0 && values[i - 1] < values[i])
                    || (i < samples && values[i + 1] < values[i])
                {
                    continue;
                }
                let t = i as f64 / samples as f64;
                if values[i] < best.0 {
                    best = (values[i], pos(t))
                }
                let mut l = (t - 1. / samples as f64).max(0.);
                let mut r = (t + 1. / samples as f64).min(1.);
                for _ in 0..58 {
                    let h = (r - l) / 3.;
                    if eval(l + h) < eval(r - h) {
                        r -= h
                    } else {
                        l += h
                    }
                }
                let q = pos((l + r) * 0.5);
                if distance(q) < best.0 {
                    best = (distance(q), q)
                }
            }
        }
        if !best.0.is_finite() {
            return Err("No regular projection".into());
        }
        let mut result = frame(p, best.1);
        result["distance_mm"] = json!(best.0);
        Ok(result)
    }
}

impl Design {
    /// Evaluate, project or intersect a finite Bézier curve without committing an edit.
    pub fn surface_query(&self, id: u32, request: &str) -> R<String> {
        if request.len() > 4096 {
            return Err("Oversize surface query".into());
        }
        let raw: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
        limits(&raw)?;
        let node = self
            .nodes
            .iter()
            .find(|s| s.id == id)
            .ok_or("Unknown sheet")?;
        if let Kind::Curve { curve } = &node.feature {
            if raw["op"] != "evaluate" || raw.as_object().is_none_or(|r| r.len() != 2) {
                return Err("Expected a curve parameter".into());
            }
            let result = curve
                .path(node.pose)?
                .eval(raw["t"].as_f64().ok_or("Missing curve parameter")?)?;
            return Ok(result.to_string());
        }
        let Kind::Surface { surface: s } = &node.feature else {
            return Err("Select a surface sheet".into());
        };
        let p = s.world_patch(node.pose)?;
        let result = match serde_json::from_value(raw).map_err(|e| e.to_string())? {
            Query::Evaluate { uv } => {
                let q = s.wrap(uv);
                if (!s.u.periodic && q[0] != uv[0]) || (!s.v.periodic && q[1] != uv[1]) || s.cut(q)
                {
                    return Err("Point outside trimmed sheet".into());
                }
                frame(&p, q)
            }
            Query::Project { point } => s.project(&p, point)?,
            Query::Intersect { controls, curve } => {
                let probe = if let Some(id) = curve {
                    if !controls.is_empty() {
                        return Err("Supply a curve ID or Bézier controls".into());
                    }
                    let node = self
                        .nodes
                        .iter()
                        .find(|x| x.id == id)
                        .ok_or("Unknown probe")?;
                    let Kind::Curve { curve } = &node.feature else {
                        return Err("Select a spatial curve".into());
                    };
                    curve.path(node.pose)?
                } else {
                    Path::bezier(&controls)?
                };
                s.intersect(&p, &probe)?
            }
        };
        if result.to_string().contains("null") {
            return Err("Singular surface query".into());
        }
        Ok(result.to_string())
    }
}
