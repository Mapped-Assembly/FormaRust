//! Inherit an extrusion's parameter frame through subtractive history.
//! Only surviving source patches inherit paint. A cutter can have any mesh.
use super::{Kind, Node, Target, R};
use crate::workbench::{
    add, build, detail, dot, kernel, mul, normal, rotate, spatial, sub, Mate, Mode, Scene, BASIS,
    EPS, P,
};
use std::f64::consts::TAU;

pub(super) struct History<'a>(Vec<&'a Node>);

impl<'a> History<'a> {
    pub fn new(nodes: &'a [Node], source: &'a Node) -> R<Self> {
        let mut chain = vec![source];
        let mut parent = source.id;
        loop {
            let mut next = nodes.iter().filter(|n| match n.feature {
                Kind::Boolean {
                    left,
                    mode: Mode::Cut,
                    ..
                } => left == parent,
                Kind::Opening { body, .. }
                | Kind::Pocket { body, .. }
                | Kind::Detail { body, .. } => body == parent,
                _ => false,
            });
            let Some(child) = next.next() else { break };
            if next.next().is_some() || chain.len() >= nodes.len() {
                return Err("Unresolved finish target: multiple outputs or cyclic history".into());
            }
            if child.finish.is_some()
                || child.pose.parent != 0
                || !matches!(child.pose.mate, Mate::Free)
            {
                return Err("Unresolved finish target: competing recipe or mated result".into());
            }
            parent = child.id;
            chain.push(child);
        }
        Ok(Self(chain))
    }
    pub fn live(&self) -> &'a Node {
        self.0.last().copied().unwrap()
    }
    pub fn cut(&self) -> bool {
        matches!(
            self.live().feature,
            Kind::Opening { .. } | Kind::Pocket { .. } | Kind::Boolean { .. }
        )
    }
    pub fn detail(&self) -> Option<&'a crate::workbench::detail::Pattern> {
        self.0.iter().find_map(|n| {
            if let Kind::Detail { pattern, .. } = &n.feature {
                Some(pattern)
            } else {
                None
            }
        })
    }
    pub fn world(&self, p: P) -> P {
        self.0.iter().fold(p, |v, n| {
            let a = n.pose;
            add(rotate(v, a), [a.x, a.y, a.z])
        })
    }
    pub fn direction(&self, p: P) -> P {
        self.0.iter().fold(p, |v, n| rotate(v, n.pose))
    }
}

type UV = [f64; 2];
const ROWS: usize = 64;
fn row(v: f64) -> usize {
    ((v * ROWS as f64) as usize).min(ROWS - 1)
}
fn side(a: UV, b: UV, q: UV) -> f64 {
    (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])
}

enum Predicate {
    Spatial(spatial::Model),
    Section(kernel::Solid),
    Freeform(crate::workbench::spline::intersection::arrange::Program),
}
struct Chart {
    predicate: Predicate,
    target: Target,
    size: P,
    detail: Option<detail::Pattern>,
}
impl Chart {
    // Test the material side of the authored support. An inward offset
    // resolves coincident faces without introducing a display chord error.
    fn point(&self, [u, v]: UV) -> Option<P> {
        let [w, h, height] = self.size;
        let lift = |x, l| {
            self.detail
                .as_ref()
                .map_or(Ok(0.), |p| p.displacement(x, l))
                .ok()
        };
        let inset = 4. * EPS;
        match self.target {
            Target::Cylinder => {
                let z = v * height;
                let radius = w * 0.5 + lift(z, height)? - inset;
                let (s, c) = (u * TAU).sin_cos();
                Some([radius * c, radius * s, z])
            }
            Target::StartCap | Target::EndCap => {
                let z = if self.target == Target::StartCap {
                    inset
                } else {
                    height + lift(u * w, w)? - inset
                };
                Some([(u - 0.5) * w, (v - 0.5) * h, z])
            }
            _ => None,
        }
    }
}

pub(super) struct Coverage {
    chart: Option<Chart>,
    pub origin: P,
    pub axes: [P; 3],
    pub inherited: Vec<bool>,
    triangles: Vec<[UV; 3]>,
    rows: Vec<Vec<usize>>,
    wraps: bool,
}
impl Coverage {
    pub fn for_design(nodes: &[Node], source: &Node, target: Target) -> R<Option<Self>> {
        let history = History::new(nodes, source)?;
        if !history.cut() {
            return Ok(None);
        }
        Self::new(nodes, &history, target, &build(nodes)?).map(Some)
    }
    pub fn new(nodes: &[Node], history: &History<'_>, target: Target, scene: &Scene) -> R<Self> {
        let Kind::Extrude { profile, height } = history.0[0].feature else {
            return Err("Unresolved finish: cut needs an extrusion chart".into());
        };
        let body = scene
            .bodies
            .iter()
            .find(|b| b.id == history.live().id)
            .ok_or("Unresolved finish output")?;
        let wraps = target == Target::Cylinder;
        let (center, w, h, r) = match nodes.iter().find(|n| n.id == profile).map(|n| &n.feature) {
            Some(Kind::Rectangle {
                x,
                y,
                width,
                height,
                ..
            }) if !wraps => ([*x, *y, 0.], *width, *height, 0.),
            Some(Kind::Circle { x, y, radius }) => {
                ([*x, *y, 0.], 2. * radius, 2. * radius, *radius)
            }
            _ => return Err("Unresolved finish: unsupported cut profile".into()),
        };
        let origin = history.world(center);
        let axes = BASIS.map(|a| history.direction(a));
        // Keep the analytic result, including its placed Boolean expression.
        // Large section stacks need not fit the spatial solver's plane budget.
        let predicate = spatial::Model::from(body)
            .ok()
            .map(Predicate::Spatial)
            .or_else(|| body.shape.clone().map(Predicate::Section))
            .or_else(|| body.program.clone().map(Predicate::Freeform));
        let mut mesh = Self {
            chart: predicate.map(|predicate| Chart {
                predicate,
                target,
                size: [w, h, height],
                detail: history.detail().filter(|_| wraps || r == 0.).cloned(),
            }),
            origin,
            axes,
            wraps,
            inherited: vec![],
            triangles: vec![],
            rows: vec![vec![]; ROWS],
        };
        let lift = |x, length| {
            history
                .detail()
                .map_or(Ok(0.), |p| p.displacement(x, length))
        };
        for (index, f) in body.mesh.iter().enumerate() {
            let local: Vec<_> = f
                .iter()
                .map(|p| axes.map(|a| dot(sub(*p, origin), a)))
                .collect();
            let n = normal(&local);
            let same = match target {
                Target::StartCap => n[2] < -0.999999 && local.iter().all(|p| p[2].abs() < EPS),
                Target::EndCap => {
                    let mid = local.iter().map(|p| p[0]).sum::<f64>() / local.len() as f64;
                    let top = height + if r == 0. { lift(mid + w / 2., w)? } else { 0. };
                    n[2] > 0.999999 && local.iter().all(|p| (p[2] - top).abs() < EPS)
                }
                Target::Cylinder => {
                    let mid = local.iter().map(|p| p[2]).sum::<f64>() / local.len() as f64;
                    let radius = r + lift(mid, height)?;
                    body.curved.get(index).copied().unwrap_or(n[2].abs() < 1e-6)
                        && local.iter().all(|p| {
                            (p[0].hypot(p[1]) - radius).abs() < EPS
                                && n[0] * p[0] + n[1] * p[1] > 0.
                        })
                }
                _ => false,
            };
            mesh.inherited.push(same);
            if !same || mesh.chart.is_some() {
                continue;
            }
            for j in 2..local.len() {
                let mut tri = [local[0], local[j - 1], local[j]].map(|[x, y, z]| {
                    if wraps {
                        [(y.atan2(x) / TAU).rem_euclid(1.), z / height]
                    } else {
                        [x / w + 0.5, y / h + 0.5]
                    }
                });
                unwrap(&mut tri, wraps);
                if side(tri[0], tri[1], tri[2]).abs() <= 1e-16 {
                    continue;
                }
                let range = tri.map(|q| row(q[1]));
                for i in *range.iter().min().unwrap()..=*range.iter().max().unwrap() {
                    mesh.rows[i].push(mesh.triangles.len());
                }
                mesh.triangles.push(tri);
            }
        }
        if !mesh.inherited.contains(&true) || (mesh.chart.is_none() && mesh.triangles.is_empty()) {
            return Err("Unresolved finish: cut removed the entire target".into());
        }
        Ok(mesh)
    }
    pub fn contains(&self, q: UV) -> bool {
        if let Some(chart) = &self.chart {
            let Some(local) = chart.point(q) else {
                return false;
            };
            let point = self
                .axes
                .iter()
                .zip(local)
                .fold(self.origin, |p, (&axis, x)| add(p, mul(axis, x)));
            return match &chart.predicate {
                Predicate::Spatial(model) => model.contains(point),
                Predicate::Section(solid) => solid.contains(point),
                Predicate::Freeform(program) => program.contains(point),
            };
        }
        self.rows[row(q[1])].iter().any(|i| {
            let [a, b, c] = self.triangles[*i];
            let mut p = q;
            if self.wraps {
                p[0] += (a[0] - q[0]).round();
            }
            let signs = [side(a, b, p), side(b, c, p), side(c, a, p)];
            signs.iter().all(|d| *d >= -1e-13) || signs.iter().all(|d| *d <= 1e-13)
        })
    }
}
pub(super) fn unwrap(tri: &mut [UV; 3], wraps: bool) {
    if wraps {
        let base = tri[0][0];
        for q in &mut *tri {
            q[0] += (base - q[0]).round();
        }
        if tri.iter().any(|p| p[0] < -1e-10) {
            for p in tri {
                p[0] += 1.;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::workbench::Design;
    use serde_json::{json, Value};

    fn plate() -> Value {
        serde_json::from_str(include_str!(
            "../../../../../fixtures/surface-recipes/brush.json"
        ))
        .unwrap()
    }

    #[test]
    fn analytic_hole_between_two_display_vertices() {
        let mut j = plate();
        j["nodes"].as_array_mut().unwrap().extend([
            json!({"id":3,"feature":{"kind":"circle","x":0,"y":0,"radius":6}}),
            json!({"id":4,"feature":{"kind":"extrude","profile":3,"height":5},"pose":{"z":-1}}),
            json!({"id":5,"feature":{"kind":"boolean","left":2,"right":4,"mode":"cut","exact":true},"pose":{"x":30,"pitch":22}})
        ]);
        let mut d = Design::default();
        d.edit(0, &j.to_string(), false).unwrap();
        // At half a 3.75 degree display step the chord is over 3 microns
        // inside the circle. Both probes lie outside that polygon.
        let (s, c) = (std::f64::consts::PI / 96.).sin_cos();
        for r in [5.999, 6.001] {
            let (u, v) = (0.5 + r * c / 80., 0.5 + r * s / 50.);
            assert_eq!(d.finish_sample(2, "grain", u, v).is_ok(), r > 6.);
            assert_eq!(d.finish_stack(2, "grain", u, v).is_ok(), r > 6.);
        }
    }

    #[test]
    fn tapered_cut_is_exact_but_a_curved_profile_is_not_a_plane() {
        let mut j = plate();
        j["nodes"].as_array_mut().unwrap().extend([
            json!({"id":3,"feature":{"kind":"rectangle","x":0,"y":0,"width":20,"height":16}}),
            json!({"id":4,"feature":{"kind":"rectangle","x":0,"y":0,"width":10,"height":8}}),
            json!({"id":5,"feature":{"kind":"loft","profile":3,"top":4,"height":10},"pose":{"z":-2,"yaw":23}}),
            json!({"id":6,"feature":{"kind":"boolean","left":2,"right":5,"mode":"cut","exact":true}})
        ]);
        let mut d = Design::default();
        let state: Value =
            serde_json::from_str(&d.edit(0, &j.to_string(), false).unwrap()).unwrap();
        let info = &state["scene"]["bodies"][0]["boolean_result"];
        assert_eq!(info["quality"], "exact");
        assert!((info["volume_mm3"].as_f64().unwrap() - 11344.8).abs() < 1e-6);
        assert!(d.finish_sample(2, "grain", 0.5, 0.5).is_err());
        assert!(d.step().is_ok());
        for i in 2..4 {
            j["nodes"][i]["feature"] = json!({"kind":"circle","x":0,"y":0,"radius":10-i});
        }
        assert!(d
            .edit(1, &j.to_string(), false)
            .unwrap_err()
            .contains("Exact Boolean unavailable"));
    }
}
