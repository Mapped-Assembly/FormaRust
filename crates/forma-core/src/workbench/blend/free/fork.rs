//! A triple point of three quadratic height graphs with the same Hessian.
//! Intersect three signed offsets for the junction ball. Transport each
//! great-circle section to its exit wall in a pencil of cutting planes.
use super::*;

const BAD_FORK: &str = "Fork lost a roof contact or reached another wall";

#[derive(Clone, Copy)]
struct Roof {
    origin: P,
    slope: P,
    curvature: P,
}
impl Roof {
    fn read(p: &Patch, lo: P, hi: P) -> Option<Self> {
        for s in [&p.u, &p.v] {
            if s.degree != 2 || s.knots != [0., 0., 0., 1., 1., 1.] {
                return None;
            }
        }
        let [dx, dy, _] = sub(hi, lo);
        let z = |i: usize, j: usize| p.net[i][j][2];
        let origin = xyz(p.net[0][0]);
        let slope = [
            2. * (z(1, 0) - z(0, 0)) / dx,
            2. * (z(0, 1) - z(0, 0)) / dy,
            0.,
        ];
        let curvature = [
            (z(2, 0) - 2. * z(1, 0) + z(0, 0)) / (dx * dx),
            (z(0, 2) - 2. * z(0, 1) + z(0, 0)) / (dy * dy),
            4. * (z(1, 1) - z(1, 0) - z(0, 1) + z(0, 0)) / (dx * dy),
        ];
        let roof = Self {
            origin,
            slope,
            curvature,
        };
        for i in 0..3 {
            for j in 0..3 {
                let a = i as f64 / 2.;
                let b = j as f64 / 2.;
                let q = [lo[0] + a * dx, lo[1] + b * dy, 0.];
                let [x, y, _, w] = p.net[i][j];
                if w != 1. || x != q[0] || y != q[1] || norm(sub(roof.at(q), p.at(a, b))) > 1e-9 {
                    return None;
                }
            }
        }
        Some(roof)
    }
    fn at(self, mut p: P) -> P {
        let [x, y, _] = sub(p, self.origin);
        let [a, b, c] = self.curvature;
        let linear = self.origin[2] + self.slope[0] * x + self.slope[1] * y;
        p[2] = linear + a * x * x + b * y * y + c * x * y;
        p
    }
    fn normal(self, p: P) -> P {
        let [x, y, _] = sub(p, self.origin);
        let [a, b, c] = self.curvature;
        unit([
            -self.slope[0] - 2. * a * x - c * y,
            -self.slope[1] - 2. * b * y - c * x,
            1.,
        ])
    }
    // Exact quadratic restriction along a line in the footprint.
    fn link(self, p: P, q: P) -> Rail {
        let a = self.at(p);
        let b = self.at(q);
        let m = mul(add(a, b), 0.5);
        vec![
            pole(a, 1.),
            pole(sub(mul(self.at(m), 2.), m), 1.),
            pole(b, 1.),
        ]
    }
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
    roofs: [Roof; 3],
    node: P,
    corners: [P; 4],
    // Each side runs counterclockwise. Its endpoints name the exposed roofs.
    owners: [usize; 4],
    exits: [P; 4],
}
impl Fork {
    pub(super) fn read(p: &Pair) -> Option<Self> {
        let [a, b, c] = p.faces.as_slice() else {
            return None;
        };
        let read = |q| Roof::read(q, p.lo, p.hi);
        let roofs = [read(a)?, read(b)?, read(c)?];
        let [x, y, z] = roofs;
        for r in [y, z] {
            if norm(sub(x.curvature, r.curvature)) * dot(sub(p.hi, p.lo), sub(p.hi, p.lo)) > 1e-9 {
                return None;
            }
        }
        let rows = [sub(x.slope, y.slope), sub(x.slope, z.slope), BASIS[2]];
        let h = [y.origin[2] - x.origin[2], z.origin[2] - x.origin[2], 0.];
        let node = x.at(add(p.lo, meet(rows, h)?));
        for i in [0, 1] {
            if node[i] <= p.lo[i] + EPS || node[i] >= p.hi[i] - EPS {
                return None;
            }
        }
        let corners = [p.lo, [p.hi[0], p.lo[1], 0.], p.hi, [p.lo[0], p.hi[1], 0.]];
        let mut owners = [0; 4];
        for (i, q) in corners.iter().enumerate() {
            let values = roofs.map(|r| r.at(*q)[2] * p.sign);
            owners[i] = (0..3).find(|&a| (0..3).all(|b| a == b || values[a] > values[b] + EPS))?;
        }
        if !(0..3).all(|i| owners.contains(&i)) {
            return None;
        }
        let mut exits = corners;
        for i in 0..4 {
            let j = (i + 1) % 4;
            let (a, b) = (owners[i], owners[j]);
            if a == b {
                continue;
            }
            let diff = |q| roofs[a].at(q)[2] - roofs[b].at(q)[2];
            let t = diff(corners[i]) / (diff(corners[i]) - diff(corners[j]));
            let q = add(corners[i], mul(sub(corners[j], corners[i]), t));
            exits[i] = roofs[a].at(q);
            if (exits[i][2] - roofs[3 - a - b].at(q)[2]) * p.sign < EPS {
                return None;
            }
        }
        Some(Self {
            roofs,
            node,
            corners,
            owners,
            exits,
        })
    }
    pub(super) fn targets(&self, p: &Pair, s: &Solid, picks: &mut Picks) {
        let ids = self.owners.map(|i| p.ids[i]);
        let key = format!("free/fork/{}/{ids:?}", p.sign);
        // All three branches are one selection. A lone branch has no
        // tangent end condition at the common ball.
        let mut path = vec![];
        for i in 0..4 {
            if self.owners[i] == self.owners[(i + 1) % 4] {
                continue;
            }
            for j in (0..=16).chain((0..16).rev()) {
                let q = add(
                    self.node,
                    mul(sub(self.exits[i], self.node), j as f64 / 16.),
                );
                path.push(s.world(self.roofs[self.owners[i]].at(q)));
            }
        }
        picks.push(FREE, key, &path)
    }
    fn ball(&self, r: f64) -> R<(P, [P; 3])> {
        let mut contact = [self.node; 3];
        for _ in 0..32 {
            let mut normals = [BASIS[2]; 3];
            let mut heights = [0.; 3];
            for (i, roof) in self.roofs.iter().enumerate() {
                normals[i] = roof.normal(contact[i]);
                heights[i] = dot(normals[i], roof.at(contact[i])) + r;
            }
            let center = meet(normals, heights).ok_or(BAD_FORK)?;
            let next = normals.map(|n| sub(center, mul(n, r)));
            if (0..3).all(|i| norm(sub(contact[i], next[i])) < 1e-12) {
                return Ok((center, normals));
            }
            contact = next;
        }
        Err(BAD_FORK.into())
    }

    pub(super) fn blend(&self, laws: &Laws, sign: f64) -> R<Shell> {
        let [start, end] = laws.get(&FREE).copied().unwrap_or_default();
        if laws.keys().any(|&k| k != FREE) {
            return Err("Reselect the three-arm fork".into());
        }
        let r = start * sign;
        let (center, normals) = self.ball(r)?;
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
            let [left, right] = [self.roofs[a], self.roofs[b]];
            let out = unit(cross(sub(y, x), BASIS[2]));
            let mut wall = vec![];
            if a == b {
                let top = left.link(x, y);
                let link = |&p| left.link(xyz(p), points[a]);
                // A straight footprint edge gives a quadratic triangle.
                let mut net: Vec<Rail> = top.iter().map(link).collect();
                let mid = left.link(mul(add(x, y), 0.5), points[a]);
                for (k, q) in mid.iter().enumerate() {
                    let avg = mul(add(xyz(net[0][k]), xyz(net[2][k])), 0.5);
                    net[1][k] = pole(sub(mul(xyz(*q), 2.), avg), 1.);
                }
                shell.patch(net, BASIS[2]);
                wall.push(top);
            } else {
                let mut axis = unit(cross(normals[a], normals[b]));
                if dot(axis, out) < 0. {
                    axis = mul(axis, -1.);
                }
                if dot(axis, out) < 0.4 || dot(sub(x, center), out) <= EPS {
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
                let edge = arm.build(&mut shell)?;
                wall.push(left.link(x, xyz(edge[0])));
                if r != 0. {
                    wall.push(edge.clone());
                }
                wall.push(right.link(xyz(edge[2]), y));
            }
            wall.extend([line(right.at(y), y), line(y, x), line(x, left.at(x))]);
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

struct Arm {
    roofs: [Roof; 2],
    corners: [P; 2],
    axis: P,
    out: P,
    center: P,
    exit: P,
    r: f64,
    end: f64,
}
impl Arm {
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
                let n = self.roofs[i].normal(q[i]);
                let d = unit(sub(n, mul(axis, dot(axis, n))));
                rows[i] = n;
                rhs[i] = dot(n, self.roofs[i].at(q[i])) + radius * dot(n, d);
                dirs[i] = d;
            }
            let center = meet(rows, rhs).ok_or(BAD_FORK)?;
            let next = dirs.map(|d| sub(center, mul(d, radius)));
            if (0..2).all(|i| norm(sub(q[i], next[i])) < 1e-12) {
                return Ok(corner::circle(center, -radius, dirs[0], dirs[1]));
            }
            q = next;
        }
        Err(BAD_FORK.into())
    }

    fn build(&self, shell: &mut Shell) -> R<Rail> {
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
                        row.push((self.roofs[i].link(q, target), BASIS[2]));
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
