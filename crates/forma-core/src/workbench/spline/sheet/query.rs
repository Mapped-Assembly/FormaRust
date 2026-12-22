//! Read-only queries on the mathematical surface in world coordinates.
use super::curve::{Arc, U};
use super::*;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Query {
    Evaluate { uv: U },
    Project { point: P },
    Intersect { controls: Vec<P> },
}
fn frame(p: &Patch, q: U) -> Value {
    let [point, du, dv] = p.jet(q[0], q[1]);
    json!({"uv":q,"point":point,"du":du,"dv":dv,"normal":unit(cross(du,dv))})
}
fn bezier(controls: &[P], t: f64) -> (P, P) {
    let mut c = [[0.; 3]; 4];
    c[..controls.len()].copy_from_slice(controls);
    for n in (2..controls.len()).rev() {
        for j in 0..n {
            c[j] = add(c[j], mul(sub(c[j + 1], c[j]), t))
        }
    }
    let d = sub(c[1], c[0]);
    (add(c[0], mul(d, t)), mul(d, (controls.len() - 1) as f64))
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
    fn intersect(&self, p: &Patch, c: &[P]) -> R<Value> {
        if !(2..=4).contains(&c.len()) || c.windows(2).all(|s| norm(sub(s[1], s[0])) < 1e-10) {
            return Err("Use two to four distinct Bézier controls".into());
        }
        let mut hits: Vec<(f64, U)> = vec![];
        let mut contact = vec![];
        let mut budget = 160_000;
        for start in seeds(p) {
            for i in 0..=8 {
                let mut q = start;
                let mut t = i as f64 / 8.;
                for _ in 0..26 {
                    if budget == 0 {
                        return Err("Curve intersection search budget exceeded".into());
                    }
                    budget -= 1;
                    let [x, a, b] = p.jet(q[0], q[1]);
                    let (y, v) = bezier(c, t);
                    let r = sub(y, x);
                    let n = cross(a, b);
                    let det = dot(n, v);
                    let angle = det.abs() / (norm(n) * norm(v)).max(1e-30);
                    if norm(r) < 1e-9 {
                        if !self.cut(q) {
                            if angle < 1e-6 {
                                contact.push(t)
                            } else if !hits.iter().any(|(s, w)| {
                                (s - t).abs() < 1e-7 && norm(sub(x, p.jet(w[0], w[1])[0])) < 1e-7
                            }) {
                                hits.push((t, q));
                            }
                        }
                        break;
                    }
                    if angle < 1e-12 {
                        break;
                    }
                    let du = dot(cross(r, b), v) / det;
                    let dv = dot(cross(a, r), v) / det;
                    let dt = -dot(n, r) / det;
                    let next = self.wrap([q[0] + du, q[1] + dv]);
                    let s = (t + dt).clamp(0., 1.);
                    if next == q && t == s {
                        break;
                    }
                    q = next;
                    t = s;
                }
            }
        }
        if !contact.is_empty() || hits.len() > 128 {
            return Err("Tangent or coincident curve contact is unresolved".into());
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(Value::Array(
            hits.into_iter()
                .map(|(t, q)| {
                    let mut v = frame(p, q);
                    v["t"] = json!(t);
                    v
                })
                .collect(),
        ))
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
            Query::Intersect { controls } => s.intersect(&p, &controls)?,
        };
        if result.to_string().contains("null") {
            return Err("Singular surface query".into());
        }
        Ok(result.to_string())
    }
}
