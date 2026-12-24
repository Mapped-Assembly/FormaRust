//! Triple points of NURBS height graphs. Solve the three tangent planes
//! simultaneously and trace each exposed branch in a pencil of sections.
use super::*;

const BAD_FORK: &str = "Fork lost a roof contact or reached another wall";

fn mix(p: P, q: P, t: f64) -> P {
    add(p, mul(sub(q, p), t))
}

#[derive(Clone, Copy)]
struct Roof<'a>(&'a Patch);

impl Roof<'_> {
    fn jet(self, p: P) -> R<(P, P)> {
        let [dx, dy, z] = self.0.height(p)?;
        Ok(([p[0], p[1], z], unit([-dx, -dy, 1.])))
    }

    fn at(self, p: P) -> R<P> {
        Ok(self.jet(p)?.0)
    }

    fn links(self, p: P, q: P, bands: usize) -> R<Vec<Rail>> {
        let at = |i| mix(p, q, i as f64 / bands as f64);
        (0..bands).map(|i| self.link(at(i), at(i + 1))).collect()
    }

    // Fit the original roof between a trim and a corner. Check stations
    // between the collocation points, including the true rational weights.
    fn link(self, p: P, q: P) -> R<Rail> {
        let mut data = [[0.; 4]; 7];
        for (i, v) in data.iter_mut().enumerate() {
            *v = pole(self.at(mix(p, q, i as f64 / 6.))?, 1.);
        }
        let rail = fit::interpolate(data)?;
        for i in (1..12).step_by(2) {
            let t = i as f64 / 12.;
            let gap = sub(xyz(fit::eval(&rail, t)), self.at(mix(p, q, t))?);
            if norm(gap) > 1e-7 {
                return Err("Fork roof exceeds the radial fit tolerance".into());
            }
        }
        Ok(rail)
    }
}

fn junction(roofs: [Roof<'_>; 3], mut p: P) -> R<P> {
    for _ in 0..24 {
        let mut normals = [[0.; 3]; 3];
        let mut heights = [0.; 3];
        for (i, roof) in roofs.iter().enumerate() {
            let (point, normal) = roof.jet(p)?;
            normals[i] = normal;
            heights[i] = dot(point, normal);
        }
        let next = meet(normals, heights).ok_or(BAD_FORK)?;
        if norm(sub(next, p)) < 1e-10 {
            return Ok(next);
        }
        p = next;
    }
    Err(BAD_FORK.into())
}

fn meet([a, b, c]: [P; 3], h: P) -> Option<P> {
    let d = dot(a, cross(b, c));
    if d.abs() < 1e-7 {
        return None;
    }
    let x = mul(cross(b, c), h[0]);
    let y = mul(cross(c, a), h[1]);
    let z = mul(cross(a, b), h[2]);
    Some(mul(add(add(x, y), z), 1. / d))
}

#[derive(Clone)]
pub(super) struct Fork {
    paths: Vec<Vec<P>>,
    node: P,
    corners: [P; 4],
    // Each side runs counterclockwise. Its endpoints name the exposed roofs.
    owners: [usize; 4],
    exits: [P; 4],
}
fn direction(a: P, b: P, out: P) -> Option<P> {
    let mut axis = unit(cross(a, b));
    if dot(axis, out) < 0. {
        axis = mul(axis, -1.);
    }
    (dot(axis, out) >= 0.4).then_some(axis)
}

impl Fork {
    pub(super) fn read(p: &Pair) -> Option<Self> {
        let [a, b, c] = p.faces.as_slice() else {
            return None;
        };
        let roofs = [Roof(a), Roof(b), Roof(c)];
        let node = junction(roofs, mix(p.lo, p.hi, 0.5)).ok()?;
        for i in [0, 1] {
            if node[i] <= p.lo[i] + EPS || node[i] >= p.hi[i] - EPS {
                return None;
            }
        }
        let corners = [p.lo, [p.hi[0], p.lo[1], 0.], p.hi, [p.lo[0], p.hi[1], 0.]];
        let mut owners = [0; 4];
        let values = |q| -> Option<P> {
            let [x, y, z] = roofs.map(|r| r.at(q));
            Some(mul([x.ok()?[2], y.ok()?[2], z.ok()?[2]], p.sign))
        };
        for (i, q) in corners.iter().enumerate() {
            let h = values(*q)?;
            owners[i] = (0..3).find(|&a| (0..3).all(|b| a == b || h[a] > h[b] + EPS))?;
        }
        if !(0..3).all(|i| owners.contains(&i)) {
            return None;
        }
        let mut exits = corners;
        let mut paths = vec![];
        for i in 0..4 {
            let j = (i + 1) % 4;
            let (a, b) = (owners[i], owners[j]);
            let edge = |t| mix(corners[i], corners[j], t);
            let mut switched = false;
            for k in 1..=64 {
                let h = values(edge(k as f64 / 64.))?;
                if h.into_iter().any(|v| v > h[a].max(h[b]) + EPS) {
                    return None;
                }
                if switched && h[a] > h[b] + EPS {
                    return None;
                }
                switched |= h[b] > h[a] + EPS;
            }
            if a == b {
                continue;
            }
            let (mut low, mut high) = (0., 1.);
            for _ in 0..48 {
                let t = (low + high) / 2.;
                let h = values(edge(t))?;
                if h[a] > h[b] {
                    low = t;
                } else {
                    high = t;
                }
            }
            let exit = roofs[a].at(edge(low)).ok()?;
            exits[i] = exit;
            let [x, y] = [corners[i], corners[j]];
            let out = unit(cross(sub(y, x), BASIS[2]));
            let axis = direction(roofs[a].jet(node).ok()?.1, roofs[b].jet(node).ok()?.1, out)?;
            let arm = Arm {
                roofs: [roofs[a], roofs[b]],
                corners: [x, y],
                axis,
                out,
                center: node,
                exit,
                r: 0.,
                end: 0.,
            };
            let mut path = vec![node];
            for k in 1..=32 {
                let q = xyz(arm.section(k as f64 / 32.).ok()?[0]);
                let h = values(q)?;
                if h[a] - h[3 - a - b] <= EPS || (h[a] - h[b]).abs() > 1e-8 {
                    return None;
                }
                path.push(q);
            }
            paths.push(path);
        }
        Some(Self {
            node,
            corners,
            owners,
            exits,
            paths,
        })
    }

    pub(super) fn targets(&self, p: &Pair, s: &Solid, picks: &mut Picks) {
        let ids = self.owners.map(|i| p.ids[i]);
        let key = format!("free/fork/{}/{ids:?}", p.sign);
        for path in &self.paths {
            let points: Vec<_> = path.iter().map(|&q| s.world(q)).collect();
            picks.push(FREE, key.clone(), &points);
        }
    }

    fn ball(&self, roofs: [Roof<'_>; 3], r: f64) -> R<(P, [P; 3])> {
        let mut contact = [self.node; 3];
        for _ in 0..32 {
            let mut normals = [BASIS[2]; 3];
            let mut heights = [0.; 3];
            for (i, roof) in roofs.iter().enumerate() {
                let (point, normal) = roof.jet(contact[i])?;
                normals[i] = normal;
                heights[i] = dot(normal, point) + r;
            }
            let center = meet(normals, heights).ok_or(BAD_FORK)?;
            let next = normals.map(|n| sub(center, mul(n, r)));
            if (0..3).all(|i| norm(sub(contact[i], next[i])) < 1e-11) {
                return Ok((center, normals));
            }
            contact = next;
        }
        Err(BAD_FORK.into())
    }

    pub(super) fn blend(&self, laws: &Laws, p: &Pair) -> R<Shell> {
        // Adjacent fans and the wall use the same cuts even when only
        // one radial span needs refinement. Never relax the tolerance.
        for bands in [1, 2, 4, 8] {
            match self.fit(laws, p, bands) {
                Err(e) if e.ends_with("fit tolerance") && bands < 8 => continue,
                result => return result,
            }
        }
        unreachable!()
    }

    fn fit(&self, laws: &Laws, p: &Pair, bands: usize) -> R<Shell> {
        let sign = p.sign;
        let roofs = [Roof(&p.faces[0]), Roof(&p.faces[1]), Roof(&p.faces[2])];
        let [start, default] = laws.get(&FREE).copied().unwrap_or_default();
        let mut branch = 0;
        let r = start * sign;
        let (center, normals) = self.ball(roofs, r)?;
        let mut shell = Shell::default();
        if r > 0. {
            shell.inward_corner(center, r, normals);
        } else if r < 0. {
            shell.spherical_corner(center, normals, -r);
        }
        let points = normals.map(|n| sub(center, mul(n, r)));
        for i in 0..4 {
            let j = (i + 1) % 4;
            let [a, b] = [self.owners[i], self.owners[j]];
            let [x, y] = [self.corners[i], self.corners[j]];
            let [left, right] = [roofs[a], roofs[b]];
            let out = unit(cross(sub(y, x), BASIS[2]));
            let mut wall = vec![];
            if a == b {
                for span in 0..bands {
                    let mut rows = vec![];
                    for k in 0..=12 {
                        let q = mix(x, y, (12 * span + k) as f64 / (12 * bands) as f64);
                        let links = left.links(q, points[a], bands)?;
                        rows.push(links.into_iter().map(|e| (e, BASIS[2])).collect());
                    }
                    if fit::strip(&mut shell, &rows)? > 1e-7 {
                        return Err("Fork cap exceeds the fit tolerance".into());
                    }
                }
                wall.extend(left.links(x, y, bands)?);
            } else {
                branch += 1;
                let end = laws.get(&(FREE + branch)).map_or(default, |law| law[1]);
                let axis = direction(normals[a], normals[b], out).ok_or(BAD_FORK)?;
                if dot(sub(x, center), out) <= EPS {
                    return Err(BAD_FORK.into());
                }
                let arm = Arm {
                    roofs: [left, right],
                    corners: [x, y],
                    axis,
                    out,
                    center,
                    exit: self.exits[i],
                    r,
                    end: end * sign,
                };
                let edge = arm
                    .build(&mut shell, bands)
                    .map_err(|e| format!("Fork arm {branch}: {e}"))?;
                wall.extend(left.links(x, xyz(edge[0]), bands)?);
                if r != 0. {
                    wall.push(edge.clone());
                }
                wall.extend(right.links(xyz(edge[2]), y, bands)?);
            }
            wall.extend([line(right.at(y)?, y), line(y, x), line(x, left.at(x)?)]);
            shell.plane(wall, out);
        }
        shell.polygon(&self.corners, mul(BASIS[2], -1.));
        for piece in &shell.0 {
            if let Support::Patch(surface) = &piece.support {
                if surface.net.iter().flatten().any(|p| p[2] <= EPS) {
                    return Err("Fork reaches the base".into());
                }
            }
        }
        Ok(shell)
    }
}

struct Arm<'a> {
    roofs: [Roof<'a>; 2],
    corners: [P; 2],
    axis: P,
    out: P,
    center: P,
    exit: P,
    r: f64,
    end: f64,
}
impl Arm<'_> {
    // Solve the two offsets within the current section. Project each
    // normal into that plane before offsetting its tangent line.
    fn section(&self, t: f64) -> R<Rail> {
        // Zero end derivatives keep the shared ball tangent at all three arcs.
        let radius = self.r + (self.end - self.r) * t * t * (3. - 2. * t);
        let a = mul(self.axis, 1. - t);
        let b = mul(self.out, t);
        let plane = add(a, b);
        let h = dot(a, self.center) + dot(b, self.exit);
        let axis = unit(plane);
        let seed = add(self.center, mul(sub(self.exit, self.center), t));
        let mut q = [seed; 2];
        for _ in 0..32 {
            let mut rows = [plane; 3];
            let mut rhs = [h; 3];
            let mut dirs = [[0.; 3]; 2];
            for i in 0..2 {
                let (point, n) = self.roofs[i].jet(q[i])?;
                let d = unit(sub(n, mul(axis, dot(axis, n))));
                rows[i] = n;
                rhs[i] = dot(n, point) + radius * dot(n, d);
                dirs[i] = d;
            }
            let center = meet(rows, rhs).ok_or(BAD_FORK)?;
            let next = dirs.map(|d| sub(center, mul(d, radius)));
            if (0..2).all(|i| norm(sub(q[i], next[i])) < 1e-11) {
                return Ok(corner::circle(center, -radius, dirs[0], dirs[1]));
            }
            q = next;
        }
        Err(BAD_FORK.into())
    }

    fn build(&self, shell: &mut Shell, bands: usize) -> R<Rail> {
        let edge = self.section(1.)?;
        let along = sub(self.corners[1], self.corners[0]);
        let mut last = 0.;
        for p in &edge {
            let u = dot(sub(xyz(*p), self.corners[0]), along) / dot(along, along);
            if u <= EPS || u >= 1. - EPS || (self.r != 0. && u <= last) {
                return Err("Fork radius exceeds the available wall".into());
            }
            last = u;
        }
        let keep = shell.0.len();
        for count in [1, 2, 4, 8] {
            shell.0.truncate(keep);
            let mut error = 0_f64;
            for span in 0..count {
                let mut rows = vec![];
                let mut prev: Option<[P; 2]> = None;
                for j in 0..=12 {
                    let t = (12 * span + j) as f64 / (12 * count) as f64;
                    let arc = self.section(t)?;
                    let contact = [xyz(arc[0]), xyz(arc[2])];
                    let mut row = vec![];
                    for (i, &q) in contact.iter().enumerate() {
                        let target = self.corners[i];
                        if let Some(old) = prev {
                            let dir = sub(q, old[i]);
                            let side = cross(dir, sub(target, q))[2];
                            if (i == 0 && side >= 0.) || (i == 1 && side <= 0.) {
                                return Err(BAD_FORK.into());
                            }
                        }
                        for rail in self.roofs[i].links(q, target, bands)? {
                            row.push((rail, BASIS[2]));
                        }
                    }
                    prev = Some(contact);
                    if self.r != 0. {
                        row.push((arc, BASIS[2]));
                    }
                    rows.push(row);
                }
                error = error.max(fit::strip(shell, &rows)?);
            }
            if error < 1e-8 {
                return Ok(edge);
            }
        }
        Err("Fork fit exceeds the contact tolerance".into())
    }
}

// A mirror-symmetric rational chart has zero transverse height slope at
// the mirror plane. Compare weights and knots as well as control positions.
// An extrusion is stationary even with an asymmetric parameterization.
fn stationary(face: &Patch, axis: usize, mid: f64) -> bool {
    let net = &face.net;
    let knots = [&face.u.knots, &face.v.knots][axis];
    let mut symmetric = knots
        .iter()
        .zip(knots.iter().rev())
        .all(|(a, b)| (a + b - 1.).abs() < 1e-13);
    let mut straight = true;
    for (i, row) in net.iter().enumerate() {
        for (j, q) in row.iter().enumerate() {
            let (base, mirror) = if axis == 0 {
                (net[0][j], net[net.len() - 1 - i][j])
            } else {
                (row[0], row[row.len() - 1 - j])
            };
            let same = |t: Pole| q[1 - axis] == t[1 - axis] && q[2..] == t[2..];
            straight &= same(base);
            symmetric &= same(mirror) && (q[axis] + mirror[axis] - 2. * mid).abs() < 1e-11;
        }
    }
    straight || symmetric
}

// Split a pair of triple points across a common transverse section.
// The two shared roofs must be stationary at the partition so that
// the circular sections have the same tangent plane at the splice.
#[derive(Clone)]
pub(super) struct Linked {
    axis: usize,
    parts: [Pair; 2],
}

impl Linked {
    pub(super) fn read(p: &Pair) -> Option<Self> {
        for axis in 0..2 {
            let mid = (p.lo[axis] + p.hi[axis]) * 0.5;
            let half = |side: usize, hidden: usize| -> Option<Pair> {
                let mut part = p.clone();
                if side == 0 {
                    part.hi[axis] = mid;
                } else {
                    part.lo[axis] = mid;
                }
                part.ids.remove(hidden);
                let hidden_face = part.faces.remove(hidden);
                let removed = Roof(&hidden_face);
                let fork = Fork::read(&part)?;
                let edge = [1, 2][axis] + side * 2;
                let [a, b] = [fork.owners[edge % 4], fork.owners[(edge + 1) % 4]];
                if a == b {
                    return None;
                }
                // Check that the fourth chart stays behind the exposed envelope.
                {
                    for i in 0..=16 {
                        for j in 0..=16 {
                            let mut q = mix(part.lo, part.hi, i as f64 / 16.);
                            q[1] = mix(part.lo, part.hi, j as f64 / 16.)[1];
                            let h = removed.at(q).ok()?[2] * p.sign;
                            if !part
                                .faces
                                .iter()
                                .any(|f| Roof(f).at(q).is_ok_and(|v| v[2] * p.sign > h + EPS))
                            {
                                return None;
                            }
                        }
                    }
                }
                if ![a, b]
                    .iter()
                    .all(|&id| stationary(&part.faces[id], axis, mid))
                {
                    return None;
                }
                part.fork = Some(Box::new(fork));
                Some(part)
            };
            let mut parts = vec![];
            for side in 0..2 {
                let Some(part) = (0..4).find_map(|id| half(side, id)) else {
                    break;
                };
                parts.push(part);
            }
            if let Ok(parts) = <[Pair; 2]>::try_from(parts) {
                if parts[0].ids != parts[1].ids {
                    return Some(Self { axis, parts });
                }
            }
        }
        None
    }

    pub(super) fn targets(&self, p: &Pair, s: &Solid, picks: &mut Picks) {
        let ids = self
            .parts
            .each_ref()
            .map(|part| part.fork.as_ref().unwrap().owners.map(|i| part.ids[i]));
        let key = format!("free/linked/{}/{}/{ids:?}", p.sign, self.axis);
        for part in &self.parts {
            for path in &part.fork.as_ref().unwrap().paths {
                let points: Vec<_> = path.iter().map(|&q| s.world(q)).collect();
                picks.push(FREE, key.clone(), &points);
            }
        }
    }

    pub(super) fn blend(&self, laws: &Laws) -> R<Shell> {
        let mut shell = Shell::default();
        let mut seam = vec![];
        let mut exit = 1;
        for (side, part) in self.parts.iter().enumerate() {
            let fork = part.fork.as_ref().unwrap();
            let out = mul(BASIS[self.axis], if side == 0 { 1. } else { -1. });
            let mut local = Laws::new();
            if let Some(&[r, end]) = laws.get(&FREE) {
                let ball = if laws.len() == 1 || side == 0 { r } else { end };
                local.insert(FREE, [ball, ball]);
                for i in 0..4 {
                    if fork.owners[i] == fork.owners[(i + 1) % 4] {
                        continue;
                    }
                    let k = if i == ([1, 2][self.axis] + 2 * side) % 4 {
                        5
                    } else {
                        exit += 1;
                        exit - 1
                    };
                    let tip = laws.get(&(FREE + k)).map_or(end, |x| x[0]);
                    local.insert(FREE + local.len(), [ball, tip]);
                }
            }
            let mut half = fork.blend(&local, part)?;
            let wall = half
                .0
                .iter()
                .position(|p| matches!(p.support, Support::Plane(n) if n == out))
                .ok_or(BAD_FORK)?;
            let edges = half.0.remove(wall).edges;
            if side == 0 {
                seam = edges;
            } else {
                for edge in edges {
                    let i = seam
                        .iter()
                        .position(|other| {
                            other.len() == edge.len()
                                && other.iter().rev().zip(&edge).all(|(a, b)| {
                                    norm(sub(xyz(*a), xyz(*b))) < 1e-9 && (a[3] - b[3]).abs() < 1e-9
                                })
                        })
                        .ok_or("Incompatible junction sections")?;
                    seam.swap_remove(i);
                }
                if !seam.is_empty() {
                    return Err(BAD_FORK.into());
                }
            }
            shell.0.extend(half.0);
        }
        Ok(shell)
    }
}
