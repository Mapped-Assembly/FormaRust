//! Inherit an extrusion's parameter frame through subtractive history.
//! Only surviving source patches inherit paint. A cutter can have any mesh.
use super::{Kind, Node, Target, R};
use crate::workbench::{add, build, dot, normal, rotate, sub, Mate, Mode, Scene, BASIS, EPS, P};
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

pub(super) struct Coverage {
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
        let mut mesh = Self {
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
            if !same {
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
        if mesh.triangles.is_empty() {
            return Err("Unresolved finish: cut removed the entire target".into());
        }
        Ok(mesh)
    }
    pub fn contains(&self, q: UV) -> bool {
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
