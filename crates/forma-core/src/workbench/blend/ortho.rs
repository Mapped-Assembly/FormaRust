//! Independent radii at trivalent vertices of orthogonal solids. Recover
//! the edge graph from the exact oriented boundary, not triangle edges.
use super::*;
pub(super) const ALL: usize = 400_002;
const FIRST: usize = 430_000;
const BAD: &str = "Independent corner trims collide or disconnect a face";
type Key = [usize; 3];
#[derive(Clone)]
struct Edge {
    ends: [Key; 2],
    axis: usize,
    planes: [usize; 2],
}
#[derive(Clone)]
pub(super) struct Corners {
    axes: [Vec<f64>; 3],
    edges: Vec<Edge>,
    key: String,
}
fn direction(code: usize) -> P {
    mul(
        BASIS[code / 2],
        if code.is_multiple_of(2) { -1. } else { 1. },
    )
}
impl Corners {
    pub fn read(stock: &Solid) -> Option<Self> {
        let mut axes: [Vec<f64>; 3] = Default::default();
        for l in &stock.layers {
            axes[2].extend([l.lo, l.hi]);
            for e in l.loops.iter().flatten() {
                if e.center.is_some()
                    || (e.a[0] - e.b[0]).abs().min((e.a[1] - e.b[1]).abs()) > 1e-10
                {
                    return None;
                }
                axes[0].push(e.a[0]);
                axes[1].push(e.a[1])
            }
        }
        for a in &mut axes {
            a.sort_by(f64::total_cmp);
            a.dedup_by(|x, y| (*x - *y).abs() < EPS)
        }
        if axes.iter().map(Vec::len).product::<usize>() > 32_768 {
            return None;
        }
        let (walls, caps) = stock.boundary().ok()?;
        let mut spans = BTreeMap::<(usize, Key), BTreeSet<usize>>::new();
        let mut add_side = |p: P, q: P, n: P| -> Option<()> {
            let axis = (0..3).find(|&k| (p[k] - q[k]).abs() > EPS)?;
            let code = (0..6).find(|&i| dot(direction(i), n) > 1. - 1e-10)?;
            let mut key = [0; 3];
            for k in 0..3 {
                key[k] = axes[k]
                    .iter()
                    .position(|&x| (x - p[k].min(q[k])).abs() < EPS)?
            }
            let end = p[axis].max(q[axis]);
            while axes[axis][key[axis]] < end - EPS {
                spans.entry((axis, key)).or_default().insert(code);
                key[axis] += 1;
            }
            Some(())
        };
        for l in walls {
            for e in l.loops.iter().flatten() {
                let n = unit(cross(sub(e.b, e.a), BASIS[2]));
                let [a, b] = [e.a, e.b].map(|[x, y, _]| [x, y, l.lo]);
                for v in [a, b] {
                    add_side(v, [v[0], v[1], l.hi], n)?
                }
                for z in [l.lo, l.hi] {
                    add_side([a[0], a[1], z], [b[0], b[1], z], n)?
                }
            }
        }
        for c in caps {
            for e in c.wires.iter().flatten() {
                add_side(
                    [e.a[0], e.a[1], c.z],
                    [e.b[0], e.b[1], c.z],
                    direction(4 + usize::from(c.up)),
                )?
            }
        }
        let mut edges = vec![];
        for (&(axis, start), ns) in &spans {
            if ns.len() == 1 {
                continue;
            }
            let planes: [usize; 2] = ns.iter().copied().collect::<Vec<_>>().try_into().ok()?;
            if planes[0] / 2 == planes[1] / 2 {
                return None;
            }
            if start[axis] > 0 {
                let mut prev = start;
                prev[axis] -= 1;
                if spans.get(&(axis, prev)) == Some(ns) {
                    continue;
                }
            }
            let mut end = start;
            while spans.get(&(axis, end)) == Some(ns) {
                end[axis] += 1
            }
            edges.push(Edge {
                axis,
                ends: [start, end],
                planes,
            });
        }
        let mut vertices = BTreeMap::<Key, BTreeSet<usize>>::new();
        let mut key = String::new();
        for e in &edges {
            for k in e.ends {
                if !vertices.entry(k).or_default().insert(e.axis) {
                    return None;
                }
            }
            // Rank in the support grid survives resizing and rigid placement.
            key.push_str(&format!("{:?}{:?}", e.ends, e.planes));
        }
        if edges.is_empty() || vertices.values().any(|v| v.len() != 3) {
            return None;
        }
        Some(Self { axes, edges, key })
    }
    fn at(&self, key: Key) -> P {
        std::array::from_fn(|i| self.axes[i][key[i]])
    }
    // Match complete boundary spans only. A short segment of a longer
    // edge must not acquire the identity of the entire span.
    pub fn stock_key(&self) -> impl Fn(P, P) -> Option<String> + '_ {
        use sha2::{Digest, Sha256};
        // Share the same ordered incidence signature as the corner network
        // without repeating the entire graph in every serialized handle.
        let graph = format!("{:x}", Sha256::digest(&self.key));
        let spans: BTreeSet<_> = self.edges.iter().map(|e| e.ends).collect();
        let rank = |p: P| {
            let mut key = [0; 3];
            for (i, axis) in self.axes.iter().enumerate() {
                let j = axis.partition_point(|&x| x < p[i] - EPS);
                if (axis.get(j)? - p[i]).abs() >= EPS
                    || axis.get(j + 1).is_some_and(|x| (*x - p[i]).abs() < EPS)
                {
                    return None;
                }
                key[i] = j;
            }
            Some(key)
        };
        move |p, q| {
            let mut ends = [rank(p)?, rank(q)?];
            ends.sort_unstable();
            spans
                .contains(&ends)
                .then(|| format!("edge/grid/{graph}/{ends:?}"))
        }
    }
    pub fn targets(&self, s: &Solid, picks: &mut Picks, individual: bool) {
        for (i, e) in self.edges.iter().enumerate() {
            let (index, role) = if individual {
                (FIRST + i, format!("independent/{i}"))
            } else {
                (ALL, format!("corners/{}", self.edges.len()))
            };
            picks.push(
                index,
                format!("{role}/{}", self.key),
                &e.ends.map(|p| s.world(self.at(p))),
            )
        }
    }
    pub fn blend(&self, r: f64, laws: &Laws) -> R<Shell> {
        let mut shell = Shell::default();
        let mut vertices = BTreeMap::<Key, Vec<(usize, usize)>>::new();
        let mut faces = BTreeMap::<(usize, usize), Vec<Rail>>::new();
        let mut stops = BTreeMap::new();
        let radius = |i| laws.get(&(FIRST + i)).copied().unwrap_or([r, r]);
        for (i, e) in self.edges.iter().enumerate() {
            for (j, p) in e.ends.iter().enumerate() {
                vertices.entry(*p).or_default().push((i, j))
            }
        }
        for (key, incident) in vertices {
            let origin = self.at(key);
            let mut normals = [0; 3];
            let mut dirs = [[0.; 3]; 3];
            let mut radii = [0.; 3];
            for &(i, j) in &incident {
                let e = &self.edges[i];
                dirs[e.axis] = mul(BASIS[e.axis], if j == 0 { 1. } else { -1. });
                radii[e.axis] = radius(i)[j];
                for plane in e.planes {
                    normals[plane / 2] = plane
                }
            }
            let signs: [bool; 3] =
                std::array::from_fn(|k| dot(direction(normals[k]), dirs[k]) > 0.);
            let reentrant = signs.iter().any(|s| s != &signs[0]);
            let z = if reentrant {
                (0..3)
                    .find(|&k| signs[k] != signs[(k + 1) % 3] && signs[k] != signs[(k + 2) % 3])
                    .unwrap()
            } else {
                (0..3)
                    .min_by(|&a, &b| radii[a].total_cmp(&radii[b]))
                    .unwrap()
            };
            let (x, y) = ((z + 1) % 3, (z + 2) % 3);
            let (a, b, c) = (radii[x], radii[y], radii[z]);
            // Two rational quarter turns. At the horizontal pole all directions
            // have zero normal derivative. At a reflex corner the pole opens into
            // a planar arc instead. The sin² interpolation has zero endpoint slope.
            let net = surface(|(co, si), (h, v)| {
                let q = b * co * co + a * si * si;
                let [dx, dy] = if reentrant {
                    [c - (c + q * (1. - h)) * co, c - (c + q * (1. - h)) * si]
                } else {
                    [
                        c * (1. - co) * h + b * (1. - h),
                        c * (1. - si) * h + a * (1. - h),
                    ]
                };
                add(
                    origin,
                    add(
                        add(mul(dirs[x], dx), mul(dirs[y], dy)),
                        mul(dirs[z], q * (1. - v)),
                    ),
                )
            })?;
            if reentrant {
                faces
                    .entry((normals[z], key[z]))
                    .or_default()
                    .push(net.iter().map(|r| r[6]).collect())
            }
            for (axis, first, mut arc) in [
                (x, y, net[6].clone()),
                (y, x, net[0].clone()),
                (z, x, net.iter().map(|r| r[0]).collect()),
            ] {
                let &(i, j) = incident
                    .iter()
                    .find(|&&(i, _)| self.edges[i].axis == axis)
                    .ok_or(BAD)?;
                let e = &self.edges[i];
                if e.planes[0] / 2 != first {
                    arc.reverse()
                }
                stops.insert((i, j), arc);
            }
            shell.patch(net, normals.map(direction).into_iter().fold([0.; 3], add))
        }
        for (i, e) in self.edges.iter().enumerate() {
            let [p, q] = [0, 1].map(|j| stops.remove(&(i, j)).unwrap());
            let axis = e.axis;
            let length = p
                .iter()
                .zip(&q)
                .map(|(a, b)| b[axis] - a[axis])
                .fold(f64::INFINITY, f64::min);
            if length <= EPS {
                return Err(format!("Edge {} has no remaining straight run", FIRST + i));
            }
            let net = if radius(i)[0] == radius(i)[1] {
                vec![p, q]
            } else {
                let shift = |r: &Rail, d: f64| {
                    r.iter()
                        .map(|&v| pole(add(xyz(v), mul(BASIS[axis], d)), v[3]))
                        .collect()
                };
                let l = shift(&p, length / 3.);
                let h = shift(&q, -length / 3.);
                vec![p, l, h, q]
            };
            for (j, n) in e.planes.into_iter().enumerate() {
                let edge = net.iter().map(|r| r[j * 6]).collect();
                faces.entry((n, e.ends[0][n / 2])).or_default().push(edge)
            }
            let [a, b] = e.planes.map(direction);
            shell.patch(net, add(a, b))
        }
        for ((plane, _), rails) in faces {
            close(&mut shell, rails, direction(plane))?
        }
        if shell.0.len() != self.edges.len() + 2 * self.edges.len() / 3 + 2 + self.edges.len() / 3 {
            return Err(BAD.into());
        }
        Ok(shell)
    }
}
// Elevate every rational section to the same homogeneous basis. The
// coordinate polynomials have degree <=6 with denominator D(u)^3 D(v)^3.
// This makes opposite stops compatible even when the polar axis changes.
fn quarter(t: usize) -> ((f64, f64), f64) {
    let t = t as f64 / 6.;
    let l = 1. - t;
    let m = 2. * W * t * l;
    let d = l * l + m + t * t;
    (((l * l + m) / d, (m + t * t) / d), d * d * d)
}
fn surface(f: impl Fn((f64, f64), (f64, f64)) -> P) -> R<Vec<Rail>> {
    let rows = (0..7)
        .map(|i| {
            let (u, w) = quarter(i);
            fit::interpolate(std::array::from_fn(|j| {
                let (v, t) = quarter(j);
                pole(f(u, v), w * t)
            }))
        })
        .collect::<R<Vec<_>>>()?;
    let mut net = vec![vec![]; 7];
    for (j, _) in rows[0].iter().enumerate() {
        let col = fit::interpolate(std::array::from_fn(|i| rows[i][j]))?;
        for (row, p) in net.iter_mut().zip(col) {
            row.push(p)
        }
    }
    Ok(net)
}
fn close(shell: &mut Shell, mut rails: Vec<Rail>, out: P) -> R<()> {
    let a = if out[0].abs() > 0.5 {
        BASIS[1]
    } else {
        BASIS[0]
    };
    let b = cross(out, a);
    while let Some(first) = rails.pop() {
        let mut loop_edges = vec![first];
        loop {
            let start = xyz(loop_edges[0][0]);
            let end = xyz(*loop_edges.last().unwrap().last().unwrap());
            if norm(sub(start, end)) < EPS {
                break;
            }
            let i = rails
                .iter()
                .position(|r| {
                    norm(sub(xyz(r[0]), end)) < EPS || norm(sub(xyz(*r.last().unwrap()), end)) < EPS
                })
                .ok_or(BAD)?;
            let mut edge = rails.swap_remove(i);
            if norm(sub(xyz(edge[0]), end)) > EPS {
                edge.reverse()
            }
            loop_edges.push(edge)
        }
        let points: Vec<_> = loop_edges
            .iter()
            .flat_map(|r| (0..steps(r.len())).map(move |i| sample(r, i)))
            .map(|p| [dot(a, p), dot(b, p), 0.])
            .collect();
        profiles::simple(&points).map_err(|_| BAD)?;
        shell.plane(loop_edges, out)
    }
    Ok(())
}
