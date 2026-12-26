//! One oriented boundary for the display mesh and the STEP writer.
//! Every patch is a single rational Bernstein span in each direction.
use super::*;
use crate::workbench::spline::Spline;

pub(crate) type Pole = [f64; 4];
pub(crate) type Rail = Vec<Pole>;
pub(crate) enum Support {
    Patch(Patch),
    Plane(P),
    Sphere {
        center: P,
        radius: f64,
        axis: P,
        reference: P,
        inward: bool,
    },
}
pub(crate) struct Piece {
    pub edges: Vec<Rail>,
    pub support: Support,
}
#[derive(Default)]
pub(crate) struct Shell(pub Vec<Piece>, pub(super) Option<Chain>);
const N: usize = 16;
pub(super) const W: f64 = std::f64::consts::FRAC_1_SQRT_2;
pub(super) fn pole([x, y, z]: P, w: f64) -> Pole {
    [x, y, z, w]
}
pub(super) fn xyz([x, y, z, _]: Pole) -> P {
    [x, y, z]
}
pub(super) fn line(a: P, b: P) -> Rail {
    vec![pole(a, 1.), pole(b, 1.)]
}
pub(super) fn arc(a: P, mid: P, b: P) -> Rail {
    vec![pole(a, 1.), pole(mid, W), pole(b, 1.)]
}
fn basis(n: usize) -> Spline {
    let mut knots = vec![0.; n];
    knots.resize(2 * n, 1.);
    Spline {
        degree: n - 1,
        knots,
    }
}
pub(super) fn steps(n: usize) -> usize {
    if n == 7 {
        4
    } else if n == 2 {
        1
    } else {
        N
    }
}
pub(super) fn sample(edge: &Rail, i: usize) -> P {
    xyz(fit::eval(edge, i as f64 / steps(edge.len()) as f64))
}
fn reverse(edges: &mut [Rail]) {
    edges.reverse();
    for e in edges {
        e.reverse()
    }
}
fn point_edge(edge: &Rail) -> bool {
    edge.iter()
        .all(|&q| norm(sub(xyz(q), xyz(edge[0]))) < 1e-12)
}
impl Shell {
    pub(super) fn patch(&mut self, net: Vec<Rail>, out: P) {
        let (m, n) = (net.len(), net[0].len());
        let mut s = Patch {
            u: basis(m),
            v: basis(n),
            net,
            steps: N,
        };
        let du = sub(s.at(0.51, 0.5), s.at(0.49, 0.5));
        let dv = sub(s.at(0.5, 0.51), s.at(0.5, 0.49));
        if dot(cross(du, dv), out) < 0. {
            s.net.reverse()
        }
        let mut edges = vec![
            s.net.iter().map(|r| r[0]).collect(),
            s.net[m - 1].clone(),
            s.net.iter().rev().map(|r| r[n - 1]).collect(),
            s.net[0].iter().rev().copied().collect(),
        ];
        // At tangential junctions an entire end section shrinks to
        // a vertex. Keep the singular surface, omit only point edges.
        edges.retain(|e| !point_edge(e));
        self.0.push(Piece {
            edges,
            support: Support::Patch(s),
        })
    }
    // The two trims on this cylinder have the same angular parameter.
    // Elevate the circular row in homogeneous coordinates for the surface,
    // retaining the original quadratic edge for its neighboring shoulder.
    pub(super) fn collar(&mut self, trim: Rail, arc: Rail, out: P) -> R<()> {
        let samples = std::array::from_fn(|i| fit::eval(&arc, i as f64 / 6.));
        let elevated = fit::interpolate(samples)?;
        self.patch(vec![trim, elevated], out);
        let face = self.0.last_mut().unwrap();
        for edge in &mut face.edges {
            if edge.len() != 7 {
                continue;
            }
            let near = |i| norm(sub(xyz(edge[0]), xyz(arc[i]))) < 1e-9;
            if near(0) {
                *edge = arc;
                return Ok(());
            }
            if near(2) {
                *edge = arc.into_iter().rev().collect();
                return Ok(());
            }
        }
        Err("Could not sew the carrier circle".into())
    }

    pub(super) fn plane(&mut self, mut edges: Vec<Rail>, out: P) {
        let pts = edges.iter().map(|e| xyz(e[0])).collect();
        if dot(normal(&pts), out) < 0. {
            reverse(&mut edges)
        }
        self.0.push(Piece {
            edges,
            support: Support::Plane(out),
        })
    }
    pub(super) fn polygon(&mut self, pts: &[P], out: P) {
        let edges = pts
            .iter()
            .zip(pts.iter().cycle().skip(1))
            .map(|(&a, &b)| line(a, b))
            .collect();
        self.plane(edges, out)
    }
    pub(super) fn spherical_corner(&mut self, center: P, mut axes: [P; 3], radius: f64) {
        if dot(cross(axes[0], axes[1]), axes[2]) < 0. {
            axes.swap(0, 1)
        }
        let edges = axes
            .iter()
            .zip(axes.iter().cycle().skip(1))
            .map(|(&a, &b)| corner::circle(center, radius, a, b))
            .collect();
        // Keep the poles and the parameter seam outside the spherical triangle.
        let axis = unit(sub(axes[0], axes[1]));
        let reference = mul(unit(add(add(axes[0], axes[1]), axes[2])), -1.);
        self.0.push(Piece {
            edges,
            support: Support::Sphere {
                inward: false,
                center,
                radius,
                axis,
                reference,
            },
        })
    }
    pub(super) fn inward_corner(&mut self, center: P, radius: f64, normals: [P; 3]) {
        self.spherical_corner(center, normals.map(|n| mul(n, -1.)), radius);
        let piece = self.0.last_mut().unwrap();
        reverse(&mut piece.edges);
        if let Support::Sphere { inward, .. } = &mut piece.support {
            *inward = true
        }
    }
    pub(super) fn mesh(&self, stock: &Solid) -> R<Mesh> {
        // Dense fitted strips are already split longitudinally. Keep
        // the transverse sampling identical on their caps and patches.
        let fitted = self
            .0
            .iter()
            .any(|f| matches!(&f.support,Support::Patch(s) if s.net.len()==7));
        // A mixed planar network uses cubic shoulders and their matching
        // planar rails. Use fewer longitudinal samples on large
        // networks. The STEP patches stay exact.
        let mixed = self.0.len() > 50
            && self
                .0
                .iter()
                .any(|p| matches!(p.support, Support::Sphere { .. }));
        // Predict the face budget before sampling. Use one shared schedule
        // for all sphere rims, strips and trimming curves in a large graph.
        let compact = mixed
            && self
                .0
                .iter()
                .map(|piece| match &piece.support {
                    Support::Sphere { .. } => piece.edges.len() * N * 11,
                    Support::Plane(_) => piece.edges.len() * N,
                    Support::Patch(p) => {
                        let count = |n| {
                            if n == 2 {
                                1
                            } else if n == 4 {
                                8
                            } else {
                                N
                            }
                        };
                        2 * count(p.net.len()) * count(p.net[0].len())
                    }
                })
                .sum::<usize>()
                > 20_000;
        let collar = self.0.iter().any(|f| {
            matches!(&f.support, Support::Patch(s) if s.net.len() == 2 && s.net[0].len() == 7)
                && f.edges.iter().any(|e| e.len() == 3)
        });
        // Refining both directions of a roof fan multiplies its patch
        // count. Reserve the sphere and wall triangles first. Every
        // degree-six boundary must use the same number of samples.
        let mut span_steps = 8;
        if compact && fitted {
            let budget = |k: usize| {
                let count = |n| match n {
                    2 => 1,
                    4 => 4,
                    7 => k,
                    _ => 8,
                };
                self.0
                    .iter()
                    .map(|piece| match &piece.support {
                        Support::Sphere { .. } => piece.edges.len() * 8 * 5,
                        Support::Plane(_) => piece.edges.iter().map(|e| count(e.len())).sum(),
                        Support::Patch(p) => 2 * count(p.net.len()) * count(p.net[0].len()),
                    })
                    .sum::<usize>()
            };
            while span_steps > 4 && budget(span_steps) > 20_000 {
                span_steps -= 1;
            }
        }
        let subdivisions = |n| {
            if compact {
                return match n {
                    2 => 1,
                    4 => 4,
                    7 => span_steps,
                    _ => 8,
                };
            }
            if (mixed || collar) && n == 7 && !fitted {
                return N;
            }
            if mixed && n == 4 {
                return 8;
            }
            if n == 3 && fitted && self.0.len() > 96 {
                8
            } else {
                steps(n)
            }
        };
        let mesh = match self.tessellate(compact, subdivisions)? {
            Some(mesh) => mesh,
            // Only retry an actual triangle overflow. Keep the cross sections
            // and sphere rims intact and resample every degree-six edge
            // together, including edges shared by planar caps.
            None if compact && fitted => self
                .tessellate(compact, |n| if n == 7 { 3 } else { subdivisions(n) })?
                .ok_or("Blend mesh limit")?,
            None => return Err("Blend mesh limit".into()),
        };
        Self::weld(mesh, stock)
    }

    fn tessellate(&self, compact: bool, subdivisions: impl Fn(usize) -> usize) -> R<Option<Mesh>> {
        let mut mesh = vec![];
        for face in &self.0 {
            match &face.support {
                Support::Patch(s) => {
                    let (m, n) = (subdivisions(s.net.len()), subdivisions(s.net[0].len()));
                    let at = |i: usize, j: usize| s.at(i as f64 / m as f64, j as f64 / n as f64);
                    let start_pole = point_edge(&s.net[0]);
                    let end_pole = point_edge(s.net.last().unwrap());
                    let first = s
                        .net
                        .iter()
                        .all(|row| norm(sub(xyz(row[0]), xyz(s.net[0][0]))) < 1e-12);
                    let last = s.net[0].len() - 1;
                    let final_pole = s
                        .net
                        .iter()
                        .all(|row| norm(sub(xyz(row[last]), xyz(s.net[0][last]))) < 1e-12);
                    for i in 0..m {
                        for j in 0..n {
                            let (a, b, c, d) =
                                (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                            if (!end_pole || i + 1 < m) && (!first || j > 0) {
                                mesh.push(vec![a, b, c]);
                            }
                            if (!start_pole || i > 0) && (!final_pole || j + 1 < n) {
                                mesh.push(vec![a, c, d]);
                            }
                        }
                    }
                }
                Support::Plane(out) => {
                    let mid = mul(
                        face.edges.iter().fold([0.; 3], |p, e| add(p, xyz(e[0]))),
                        1. / face.edges.len() as f64,
                    );
                    let mut boundary = vec![];
                    for e in &face.edges {
                        let count = subdivisions(e.len());
                        boundary
                            .extend((0..count).map(|i| xyz(fit::eval(e, i as f64 / count as f64))));
                    }
                    let pairs = boundary.iter().zip(boundary.iter().cycle().skip(1));
                    if pairs
                        .clone()
                        .all(|(&a, &b)| dot(cross(sub(a, mid), sub(b, mid)), *out) > 0.)
                    {
                        mesh.extend(pairs.map(|(&a, &b)| vec![mid, a, b]));
                    } else if out[2].abs() == 1. {
                        // A reentrant outline may not admit a central fan.
                        // Ear clipping keeps every shared rim sample.
                        if out[2] < 0. {
                            boundary.reverse()
                        }
                        for f in profiles::cap(&boundary)? {
                            for i in 1..f.len() - 1 {
                                let mut tri = vec![f[0], f[i], f[i + 1]];
                                if out[2] < 0. {
                                    tri.reverse()
                                }
                                mesh.push(tri)
                            }
                        }
                    } else {
                        // Clip in the local plane. Carry the original index through
                        // triangulation to avoid a second floating-point transform.
                        let x = unit(sub(boundary[1], boundary[0]));
                        let y = cross(*out, x);
                        let flat = boundary
                            .iter()
                            .enumerate()
                            .map(|(i, &v)| {
                                let q = sub(v, boundary[0]);
                                [dot(q, x), dot(q, y), i as f64]
                            })
                            .collect();
                        for f in profiles::cap(&flat)? {
                            let pt = |i: usize| boundary[f[i][2] as usize];
                            for i in 1..f.len() - 1 {
                                mesh.push(vec![pt(0), pt(i), pt(i + 1)])
                            }
                        }
                    }
                }
                Support::Sphere { center, radius, .. } => {
                    // Concentric rings on the sphere. The outer ring uses
                    // the exact same rational samples as the cylinders.
                    let rings = if compact {
                        3
                    } else if self.0.len() > 10 {
                        6
                    } else {
                        N
                    };
                    let axis = unit(
                        face.edges
                            .iter()
                            .fold([0.; 3], |p, e| add(p, sub(xyz(e[0]), *center))),
                    );
                    for e in &face.edges {
                        let at = |i: usize, j: usize| {
                            let d = unit(sub(
                                xyz(fit::eval(e, i as f64 / subdivisions(e.len()) as f64)),
                                *center,
                            ));
                            let v = add(mul(axis, (rings - j) as f64), mul(d, j as f64));
                            add(*center, mul(unit(v), *radius))
                        };
                        for i in 0..subdivisions(e.len()) {
                            for j in 0..rings {
                                mesh.push(vec![at(i, j), at(i, j + 1), at(i + 1, j + 1)]);
                                if j > 0 {
                                    mesh.push(vec![at(i, j), at(i + 1, j + 1), at(i + 1, j)])
                                }
                            }
                        }
                    }
                }
            }
            if mesh.len() > 20_000 {
                return Ok(None);
            }
        }
        Ok(Some(mesh))
    }

    fn weld(mut mesh: Mesh, stock: &Solid) -> R<Mesh> {
        let mut points = BTreeMap::<[i64; 3], (usize, P, P)>::new();
        let mut incidence = BTreeMap::new();
        for tri in &mut mesh {
            let mut ids = [0; 3];
            for (i, p) in tri.iter_mut().enumerate() {
                let key = p.map(|v| (v * 1e8).round() as i64);
                // Opposite evaluations of a shared rational rail can land on
                // either side of a quantization boundary. Probe only those
                // neighboring cells and verify the actual local distance.
                let mut found = points.get(&key);
                if found.is_none() {
                    let shift: [i64; 3] = std::array::from_fn(|k| {
                        let delta = p[k] * 1e8 - key[k] as f64;
                        if delta.abs() >= 0.49 {
                            delta.signum() as i64
                        } else {
                            0
                        }
                    });
                    if shift != [0; 3] {
                        let mask =
                            (0..3).fold(0u8, |bits, k| bits | (u8::from(shift[k] != 0) << k));
                        let mut bits = mask;
                        while bits != 0 {
                            let candidate = std::array::from_fn(|k| {
                                key[k] + if bits & (1 << k) != 0 { shift[k] } else { 0 }
                            });
                            if let Some(entry) = points.get(&candidate) {
                                if norm(sub(entry.2, *p)) <= 1e-10 {
                                    found = Some(entry);
                                    break;
                                }
                            }
                            bits = (bits - 1) & mask;
                        }
                    }
                }
                let (id, world, _) = found.copied().unwrap_or_else(|| {
                    let entry = (points.len(), stock.world(*p), *p);
                    points.insert(key, entry);
                    entry
                });
                ids[i] = id;
                *p = world;
            }
            for j in 0..3 {
                let (a, b) = (ids[j], ids[(j + 1) % 3]);
                if a == b || incidence.insert((a, b), ()).is_some() {
                    return Err("Collapsed or overlapping blend edge".into());
                }
            }
        }
        if incidence
            .keys()
            .any(|&(a, b)| !incidence.contains_key(&(b, a)))
        {
            return Err("Open blend seam".into());
        }
        Ok(mesh)
    }
}
