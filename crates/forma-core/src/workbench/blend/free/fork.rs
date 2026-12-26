//! Junctions of NURBS height graphs. Solve three tangent planes, check
//! every other incident roof and trace the exposed branches in sections.
use super::*;
mod pick;
mod regions;

const BAD_FORK: &str = "Fork lost a roof contact or reached another wall";

fn mix(p: P, q: P, t: f64) -> P {
    add(p, mul(sub(q, p), t))
}

#[derive(Clone, Copy)]
struct Roof<'a>(&'a Patch);

impl Roof<'_> {
    fn triangle(self, shell: &mut Shell, x: P, y: P, tip: P, bands: usize) -> R<()> {
        if cross(sub(y, x), sub(tip, x))[2] <= EPS {
            return Err(BAD_FORK.into());
        }
        for span in 0..bands {
            let mut rows = vec![];
            for k in 0..=12 {
                let q = mix(x, y, (12 * span + k) as f64 / (12 * bands) as f64);
                let links = self.links(q, tip, bands)?;
                rows.push(links.into_iter().map(|e| (e, BASIS[2])).collect());
            }
            if fit::strip_with_roofs(shell, &rows, bands)? > 1e-7 {
                return Err("Fork cap exceeds the fit tolerance".into());
            }
        }
        Ok(())
    }

    fn jet(self, p: P) -> R<(P, P)> {
        let [dx, dy, z] = self.0.height(p)?;
        Ok(([p[0], p[1], z], unit([-dx, -dy, 1.])))
    }

    fn at(self, p: P) -> R<P> {
        Ok(self.jet(p)?.0)
    }

    fn links(self, p: P, q: P, bands: usize) -> R<Vec<Rail>> {
        // Keep the supplied endpoint through both levels of subdivision.
        // p + (q - p) can round differently for each spoke of a fan.
        let at = |i| {
            if i == bands {
                q
            } else {
                mix(p, q, i as f64 / bands as f64)
            }
        };
        (0..bands).map(|i| self.link(at(i), at(i + 1))).collect()
    }

    // Fit the original roof between a trim and a corner. Check stations
    // between the collocation points, including the true rational weights.
    fn link(self, p: P, q: P) -> R<Rail> {
        let mut data = [pole(self.at(q)?, 1.); 7];
        for (i, v) in data[..6].iter_mut().enumerate() {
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
        for (i, roof) in roofs[..3].iter().enumerate() {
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
    corners: Vec<P>,
    polygonal: bool,
    // Each side runs counterclockwise. Its endpoints name the exposed roofs.
    owners: Vec<usize>,
    exits: Vec<P>,
}
fn direction(a: P, b: P, out: P, chord: Option<P>) -> Option<P> {
    let mut axis = unit(cross(a, b));
    if dot(axis, out) < 0. {
        axis = mul(axis, -1.);
    }
    // A curved branch may start almost parallel to a stock wall.
    // For that case require forward travel towards its solved exit.
    // Internal splice planes still use the original alignment bound.
    let alignment = dot(axis, out);
    if alignment >= 0.4 {
        return Some(axis);
    }
    (alignment > EPS && dot(axis, unit(chord?)) >= 0.4).then_some(axis)
}

impl Fork {
    pub(super) fn read(p: &Pair) -> Option<Self> {
        Self::polygon(
            p,
            vec![p.lo, [p.hi[0], p.lo[1], 0.], p.hi, [p.lo[0], p.hi[1], 0.]],
            None,
        )
    }

    fn polygon(p: &Pair, corners: Vec<P>, site: Option<P>) -> Option<Self> {
        let polygonal = site.is_some();
        let roofs: Vec<_> = p.faces.iter().map(Roof).collect();
        let count = roofs.len();
        if count < 3 || (!polygonal && count != 3) {
            return None;
        }
        // A clipped cell already owns a solved site. Restarting at the
        // stock center can select another root of the same roof triple.
        let node = match site {
            Some(q) => q,
            None => junction([roofs[0], roofs[1], roofs[2]], mix(p.lo, p.hi, 0.5)).ok()?,
        };
        for i in [0, 1] {
            if node[i] <= p.lo[i] + EPS || node[i] >= p.hi[i] - EPS {
                return None;
            }
        }
        let mut owners = vec![0; corners.len()];
        let mut h = vec![0.; count];
        let values = |q, heights: &mut [f64]| {
            for (height, roof) in heights.iter_mut().zip(&roofs) {
                *height = roof.at(q).ok()?[2] * p.sign;
            }
            Some(())
        };
        for (i, q) in corners.iter().enumerate() {
            values(*q, &mut h)?;
            owners[i] = (0..count).find(|&a| (0..count).all(|b| a == b || h[a] > h[b] + EPS))?;
        }
        if !(0..count).all(|i| owners.contains(&i)) {
            return None;
        }
        let mut exits = corners.clone();
        let mut paths = vec![];
        for i in 0..corners.len() {
            let j = (i + 1) % corners.len();
            let (a, b) = (owners[i], owners[j]);
            let edge = |t| mix(corners[i], corners[j], t);
            let mut switched = false;
            for k in 1..=64 {
                values(edge(k as f64 / 64.), &mut h)?;
                if h.iter().any(|&v| v > h[a].max(h[b]) + EPS) {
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
                values(edge(t), &mut h)?;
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
            let axis = direction(
                roofs[a].jet(node).ok()?.1,
                roofs[b].jet(node).ok()?.1,
                out,
                (polygonal && exterior(p, x, y)).then(|| sub(exit, node)),
            )?;
            let arm = Arm {
                polygonal,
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
                values(q, &mut h)?;
                if (h[a] - h[b]).abs() > 1e-8
                    || (0..count).any(|k| k != a && k != b && h[a] - h[k] <= EPS)
                {
                    return None;
                }
                path.push(q);
            }
            paths.push(path);
        }
        if paths.len() != count {
            return None;
        }
        Some(Self {
            polygonal,
            node,
            corners,
            owners,
            exits,
            paths,
        })
    }

    pub(super) fn targets(&self, p: &Pair, s: &Solid, picks: &mut Picks) {
        let ids: Vec<_> = self.owners.iter().map(|&i| p.ids[i]).collect();
        let key = format!("free/fork/{}/{ids:?}", p.sign);
        for path in &self.paths {
            let points: Vec<_> = path.iter().map(|&q| s.world(q)).collect();
            picks.push(FREE, key.clone(), &points);
        }
    }

    fn ball(&self, roofs: &[Roof<'_>], ids: &[Id], r: f64) -> R<(P, Vec<P>)> {
        let mut contact = [self.node; 3];
        for _ in 0..32 {
            let mut normals = [BASIS[2]; 3];
            let mut heights = [0.; 3];
            for (i, roof) in roofs[..3].iter().enumerate() {
                let (point, normal) = roof.jet(contact[i])?;
                normals[i] = normal;
                heights[i] = dot(normal, point) + r;
            }
            let center = meet(normals, heights).ok_or(BAD_FORK)?;
            let next = normals.map(|n| sub(center, mul(n, r)));
            if (0..3).all(|i| norm(sub(contact[i], next[i])) < 1e-11) {
                // A fourth tangent plane overdetermines the ball. Project
                // the same center onto every additional offset surface.
                // A coincident sharp vertex alone is insufficient.
                let mut axes = normals.to_vec();
                for (i, roof) in roofs.iter().enumerate().skip(3) {
                    let mut q = self.node;
                    for _ in 0..32 {
                        let (point, normal) = roof.jet(q)?;
                        let next = sub(center, mul(normal, r));
                        if norm(sub(next, point)) < 1e-10 {
                            axes.push(normal);
                            break;
                        }
                        q = next;
                    }
                    if axes.len() != i + 1 {
                        return Err(format!("No common rolling ball at roof #{}", ids[i]));
                    }
                }
                return Ok((center, axes));
            }
            contact = next;
        }
        Err(BAD_FORK.into())
    }

    // Keep the cyclic order of the exposed arms. Each boundary is the
    // same rational arc as the first section of its outgoing strip.
    fn cap(&self, shell: &mut Shell, center: P, axes: &[P], r: f64) -> R<()> {
        let mid = unit(axes.iter().copied().fold([0.; 3], add));
        let mut edges = vec![];
        for (&a, &b) in self.owners.iter().zip(self.owners.iter().cycle().skip(1)) {
            if a == b {
                continue;
            }
            let (u, v) = (axes[a], axes[b]);
            if dot(cross(u, v), mid) <= EPS || dot(u, mid) <= EPS {
                return Err("Ambiguous rolling-ball boundary".into());
            }
            edges.push(corner::circle(center, -r, u, v));
        }
        shell.0.push(Piece {
            edges,
            support: Support::Sphere {
                center,
                radius: r.abs(),
                inward: r > 0.,
                axis: unit(cross(mid, axes[0])),
                reference: mul(mid, r.signum()),
            },
        });
        Ok(())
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

    // A direct fan from a curved contact to a stock corner may fold
    // across the trim. Move its tip inside the neighboring roof sector
    // and close both sides of the corner with separate triangles.
    // Keep the stock perimeter and all paired splice edges unchanged.
    fn anchors(&self, p: &Pair, arms: &[Option<Arm<'_>>]) -> R<Vec<P>> {
        let mut result = self.corners.clone();
        let n = result.len();
        let mut paths = self.paths.iter();
        for (i, arm) in arms.iter().enumerate() {
            let j = (i + 1) % n;
            if self.owners[i] == self.owners[j] {
                continue;
            }
            let path = paths.next().ok_or(BAD_FORK)?;
            // A coarse first chord can hide a reversal right at the site.
            // Orient the exact intersection tangent along the outgoing path.
            let mut tangent = cross(
                Roof(&p.faces[self.owners[i]]).jet(self.node)?.1,
                Roof(&p.faces[self.owners[j]]).jet(self.node)?.1,
            );
            if dot(tangent, sub(path[1], self.node)) < 0. {
                tangent = mul(tangent, -1.);
            }
            for (k, sign, other) in [(i, -1., (i + n - 1) % n), (j, 1., j)] {
                let corner = self.corners[k];
                let stock_corner = (0..2).all(|d| {
                    (p.lo[d] - corner[d]).abs() < EPS || (p.hi[d] - corner[d]).abs() < EPS
                });
                let outer = exterior(p, self.corners[i], self.corners[j]);
                if !stock_corner && !outer {
                    continue;
                }
                let clearance = |q| sign * cross(tangent, sub(q, self.node))[2];
                let arm = arm.as_ref().ok_or(BAD_FORK)?;
                let right = k == j;
                // Test split wall endpoints even on the sharp Boolean used
                // to build the next roof. A reversal there loses the trim
                // before any finite-radius contacts can be constructed.
                let sharp_fold = clearance(corner) <= 0.
                    || path
                        .windows(2)
                        .any(|w| sign * cross(sub(w[1], w[0]), sub(corner, w[0]))[2] <= 0.);
                if sharp_fold || (arm.r != 0. && arm.reverses(corner, right)?) {
                    let next = if self.owners[other] != self.owners[(other + 1) % n] {
                        self.exits[other]
                    } else {
                        self.corners[if k == i { other } else { (j + 1) % n }]
                    };
                    // Clip the wall interval against the outgoing tangent
                    // if its midpoint would still reverse the first strip.
                    let mut mid = mix(corner, next, 0.5);
                    if clearance(mid) <= 0. {
                        let a = clearance(corner);
                        let b = clearance(next);
                        if b <= 0. {
                            return Err(BAD_FORK.into());
                        }
                        mid = mix(corner, next, (1. + a / (a - b)) * 0.5);
                    }
                    let mut q = arm.anchor(self.node, mid, right)?;
                    q[2] = 0.;
                    if result[k] != corner {
                        return Err(BAD_FORK.into());
                    }
                    result[k] = q;
                }
            }
        }
        Ok(result)
    }

    fn fit(&self, laws: &Laws, p: &Pair, bands: usize) -> R<Shell> {
        let sign = p.sign;
        let roofs: Vec<_> = p.faces.iter().map(Roof).collect();
        let [start, default] = laws.get(&FREE).copied().unwrap_or_default();
        let r = start * sign;
        let (center, normals) = self.ball(&roofs, &p.ids, r)?;
        // Resolve the radius laws before choosing shared fan anchors.
        let mut branch = 0;
        let mut arms = Vec::with_capacity(self.corners.len());
        for i in 0..self.corners.len() {
            let j = (i + 1) % self.corners.len();
            let [a, b] = [self.owners[i], self.owners[j]];
            if a == b {
                arms.push(None);
            } else {
                let [x, y] = [self.corners[i], self.corners[j]];
                let out = unit(cross(sub(y, x), BASIS[2]));
                branch += 1;
                let end = laws.get(&(FREE + branch)).map_or(default, |law| law[1]);
                let axis = direction(
                    normals[a],
                    normals[b],
                    out,
                    (self.polygonal && exterior(p, x, y)).then(|| sub(self.exits[i], center)),
                )
                .ok_or(BAD_FORK)?;
                if dot(sub(x, center), out) <= EPS {
                    return Err(BAD_FORK.into());
                }
                let arm = Arm {
                    polygonal: self.polygonal,
                    roofs: [roofs[a], roofs[b]],
                    corners: [x, y],
                    axis,
                    out,
                    center,
                    exit: self.exits[i],
                    r,
                    end: end * sign,
                };
                arms.push(Some(arm));
            }
        }
        let anchors = if self.polygonal {
            self.anchors(p, &arms)?
        } else {
            self.corners.clone()
        };
        let mut branch = 0;
        let mut shell = Shell::default();
        if let [a, b, c] = normals.as_slice() {
            if r > 0. {
                shell.inward_corner(center, r, [*a, *b, *c]);
            } else if r < 0. {
                shell.spherical_corner(center, [*a, *b, *c], -r);
            }
        } else if r != 0. {
            self.cap(&mut shell, center, &normals, r)?;
        }
        let points: Vec<_> = normals.iter().map(|&n| sub(center, mul(n, r))).collect();
        for (i, arm) in arms.iter().enumerate() {
            let j = (i + 1) % self.corners.len();
            let [a, b] = [self.owners[i], self.owners[j]];
            let [x, y] = [self.corners[i], self.corners[j]];
            let [ax, ay] = [anchors[i], anchors[j]];
            let [left, right] = [roofs[a], roofs[b]];
            let out = unit(cross(sub(y, x), BASIS[2]));
            let mut wall = vec![];
            if a == b {
                // A connector can turn inward. Its roof fan must still
                // face the contact on the solved ball after a radius edit.
                if self.polygonal && dot(sub(x, points[a]), out) <= EPS {
                    return Err(BAD_FORK.into());
                }
                if ax != x {
                    left.triangle(&mut shell, x, y, ax, bands)?;
                }
                // Both exits may turn away from the same stock side.
                // With a common anchor the first triangle fills the entire
                // gap and the two fans already share their radial edge.
                if ax != ay {
                    if ay != y {
                        left.triangle(&mut shell, ax, y, ay, bands)?;
                    }
                    left.triangle(&mut shell, ax, ay, points[a], bands)?;
                }
                wall.extend(left.links(x, y, bands)?);
            } else {
                branch += 1;
                let arm = arm.as_ref().ok_or(BAD_FORK)?;
                let edge = arm
                    .build(&mut shell, bands, [ax, ay])
                    .map_err(|e| format!("Fork arm {branch}: {e}"))?;
                if ax != x {
                    left.triangle(&mut shell, x, xyz(edge[0]), ax, bands)?;
                }
                if ay != y {
                    right.triangle(&mut shell, xyz(edge[2]), y, ay, bands)?;
                }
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
    polygonal: bool,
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
    // Test the outgoing direction of the radius-offset contact before
    // the first fitted strip, including contacts at split wall endpoints.
    fn reverses(&self, corner: P, right: bool) -> R<bool> {
        let index = if right { 2 } else { 0 };
        let a = xyz(self.section(0.)?[index]);
        let b = xyz(self.section(1e-5)?[index]);
        let side = cross(sub(b, a), sub(corner, a))[2];
        Ok(if right { side <= 0. } else { side >= 0. })
    }

    // Clip the radial setback against the actual contact curve. Near a
    // shallow exit even a small radius can move the contact past the
    // sharp trim's tangent. Keep the usual setback whenever it fits.
    fn anchor(&self, node: P, mid: P, right: bool) -> R<P> {
        let start = mix(node, mid, 0.85);
        let index = if right { 2 } else { 0 };
        let sign = if right { 1. } else { -1. };
        let contact = |t| self.section(t).map(|arc| xyz(arc[index]));
        let mut prev = contact(0.)?;
        let mut lo = None::<f64>;
        let mut hi = 1_f64;
        // Include both limiting directions. The chord to the first regular
        // sample can hide a fold immediately next to the ball.
        for t in [1e-5]
            .into_iter()
            .chain((1..32).map(|i| i as f64 / 32.))
            .chain([1. - 1e-5, 1.])
        {
            let q = contact(t)?;
            let side = |p| sign * cross(sub(q, prev), sub(p, q))[2];
            let (a, b) = (side(start), side(mid));
            if a <= 0. {
                if b <= 0. {
                    return Err(BAD_FORK.into());
                }
                lo = Some(lo.unwrap_or(0.).max(a / (a - b)));
            } else if b <= 0. {
                hi = hi.min(a / (a - b));
            }
            prev = q;
        }
        match lo {
            None => Ok(start),
            Some(t) if t < hi => Ok(mix(start, mid, (t + hi) * 0.5)),
            _ => Err(BAD_FORK.into()),
        }
    }

    fn radius(&self, t: f64) -> f64 {
        // Zero end derivatives keep the shared ball tangent at all three arcs.
        self.r + (self.end - self.r) * t * t * (3. - 2. * t)
    }

    // Small errors in the poles of a shallow arc can move its center
    // appreciably. Measure the actual fitted sections between fit nodes.
    fn radii_fit(&self, patch: &Patch, start: P, span: usize, count: usize) -> bool {
        // The shell may reverse the longitudinal direction to face outward.
        let reversed = norm(sub(xyz(patch.net[0][0]), start))
            > norm(sub(xyz(patch.net.last().unwrap()[0]), start));
        (1..16).all(|i| {
            let u = i as f64 / 16.;
            let t = (span as f64 + u) / count as f64;
            let [a, b, c] = [0., 0.5, 1.].map(|v| patch.at(if reversed { 1. - u } else { u }, v));
            let (ab, ac) = (sub(b, a), sub(c, a));
            let r = norm(ab) * norm(ac) * norm(sub(c, b)) / (2. * norm(cross(ab, ac)));
            (r - self.radius(t).abs()).abs() < 7.5e-8
        })
    }

    // Solve the two offsets within the current section. Project each
    // normal into that plane before offsetting its tangent line.
    fn section(&self, t: f64) -> R<Rail> {
        let radius = self.radius(t);
        let a = mul(self.axis, 1. - t);
        let b = mul(self.out, t);
        let seed = mix(self.center, self.exit, t);
        // At a polygon seam both halves must approach the same family
        // of parallel sections. Stop rotating the plane at the splice
        // while its origin continues advancing through the wall.
        let (plane, h) = if self.polygonal {
            let n = mix(self.axis, self.out, t * t * (3. - 2. * t));
            (n, dot(n, seed))
        } else {
            (add(a, b), dot(a, self.center) + dot(b, self.exit))
        };
        let axis = unit(plane);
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

    fn build(&self, shell: &mut Shell, bands: usize, anchors: [P; 2]) -> R<Rail> {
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
        // A curved arm can need more spans even on an intermediate
        // sharp Boolean. Keep the same residual and radius thresholds.
        'refine: for count in [1, 2, 4, 8, 16, 32] {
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
                        let target = anchors[i];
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
                error = error.max(fit::strip_with_roofs(shell, &rows, 2 * bands)?);
                if self.polygonal && self.r != 0. && error < 1e-8 {
                    // The fillet is the last strip, after both contact fans.
                    let Support::Patch(surface) = &shell.0.last().unwrap().support else {
                        return Err(BAD_FORK.into());
                    };
                    let start = xyz(rows[0].last().unwrap().0[0]);
                    if !self.radii_fit(surface, start, span, count) {
                        continue 'refine;
                    }
                }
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
    straight
        || (symmetric
            && (net[0][0][axis] + net.last().unwrap().last().unwrap()[axis] - 2. * mid).abs()
                < 1e-10)
        || quadratic_station(face, axis, mid)
}

// For a polynomial quadratic with an affine transverse coordinate,
// the vanishing first difference is an exact off-center station.
fn quadratic_station(face: &Patch, axis: usize, mid: f64) -> bool {
    let n = &face.net;
    if [n.len(), n[0].len()][axis] != 3 {
        return false;
    }
    let lo = n[0][0][axis];
    let hi = n.last().unwrap().last().unwrap()[axis];
    let t = (mid - lo) / (hi - lo);
    (0..[n[0].len(), n.len()][axis]).all(|i| {
        let [a, b, c] = [0, 1, 2].map(|j| if axis == 0 { n[j][i] } else { n[i][j] });
        a[axis] == lo
            && c[axis] == hi
            && (b[axis] - (lo + hi) * 0.5).abs() < 1e-11
            && a[3] == b[3]
            && b[3] == c[3]
            && [1 - axis, 2]
                .iter()
                .all(|&k| ((1. - t) * (b[k] - a[k]) + t * (c[k] - b[k])).abs() < 1e-10)
    })
}

// Preserve the saved layout codes for X chains (0), Y chains (1)
// and grids (2). Polygonal cells carry explicit edge adjacency.
const VORONOI: usize = 3;
const REGIONS: usize = 4;
// Mixed valences use the same region construction, with a distinct
// binding so a junction split cannot inherit the old radius order.
const MULTI: usize = 5;
// A different partition can change the correspondence of trim radii.
const CURVED: usize = 6;
// A repeated pair can own several independent arms or splices.
const REPEATED: usize = 7;
type Site = (P, Vec<usize>);
#[derive(Clone)]
pub(super) struct Linked {
    // Preserve the original order and source face indices for a repartition.
    repeated_sites: Vec<Site>,
    axis: usize,
    pub(super) parts: Vec<Pair>,
    // Each internal wall is paired once, including walls without a trim.
    walls: Vec<Wall>,
    arms: Vec<Vec<usize>>,
    pub(super) edge_count: usize,
}

#[derive(Clone)]
struct Wall {
    cells: [usize; 2],
    edges: [usize; 2],
    normal: P,
}

impl Linked {
    // A single Newton solve at the center loses both roots when the
    // center is stationary. Probe independent basins, retaining the
    // center first to keep existing sites and their exact coordinates.
    // This is bounded discovery, not a proof that all roots were found.
    fn sites(p: &Pair) -> Option<Vec<Site>> {
        let mut nodes: Vec<Site> = Vec::new();
        let seeds = [0.5, 1. / 6., 5. / 6.];
        for c in 2..p.faces.len() {
            for b in 1..c {
                for a in 0..b {
                    let ids = [a, b, c];
                    let roofs = ids.map(|i| Roof(&p.faces[i]));
                    for u in seeds {
                        for v in seeds {
                            let mut seed = mix(p.lo, p.hi, u);
                            seed[1] = mix(p.lo, p.hi, v)[1];
                            let Ok(q) = junction(roofs, seed) else {
                                continue;
                            };
                            if (0..2).any(|k| q[k] <= p.lo[k] + EPS || q[k] >= p.hi[k] - EPS)
                                || nodes.iter().any(|(r, owners)| {
                                    norm(sub(q, *r)) < EPS
                                        && ids.iter().all(|id| owners.contains(id))
                                })
                            {
                                continue;
                            }
                            // Keep all exposed owners of the same point. Each
                            // independent triple may find it, but it contributes
                            // just one ball and one vertex radius.
                            let mut owners = vec![];
                            for (i, f) in p.faces.iter().enumerate() {
                                let gap = (q[2] - Roof(f).at(q).ok()?[2]) * p.sign;
                                if ids.contains(&i) || gap.abs() < 1e-9 {
                                    owners.push(i);
                                } else if gap <= EPS {
                                    owners.clear();
                                    break;
                                }
                            }
                            if !owners.is_empty() {
                                nodes.push((q, owners));
                                if nodes.len() > 12 {
                                    return None;
                                }
                            }
                        }
                    }
                }
            }
        }
        Some(nodes)
    }

    pub(super) fn read(p: &Pair) -> Option<Self> {
        let mut nodes = Self::sites(p)?;
        // A lone three-way site can also require a polygon during a
        // Boolean chain if two arms exit through the same stock wall.
        let multi = nodes.iter().any(|(_, ids)| ids.len() > 3);
        if multi || (nodes.len() == 1 && p.faces.len() == 3) {
            nodes.sort_by(|a, b| a.1.cmp(&b.1));
            return Self::regions(p, &nodes, if multi { MULTI } else { REGIONS });
        }
        if !(2..=12).contains(&nodes.len()) {
            return None;
        }
        for axis in 0..2 {
            nodes.sort_by(|a, b| a.0[axis].total_cmp(&b.0[axis]));
            let mut cuts = vec![p.lo[axis]];
            for pair in nodes.windows(2) {
                cuts.push((pair[0].0[axis] + pair[1].0[axis]) * 0.5);
            }
            cuts.push(p.hi[axis]);
            // Preserve legacy midpoint partitions on previously saved pairs.
            if nodes.len() == 2 {
                let mid = (p.lo[axis] + p.hi[axis]) * 0.5;
                if let Some(link) = Self::partition(p, axis, &nodes, &[p.lo[axis], mid, p.hi[axis]])
                {
                    return Some(link);
                }
            }
            if let Some(link) = Self::partition(p, axis, &nodes, &cuts) {
                return Some(link);
            }
        }
        // Try a two-dimensional arrangement. A cell can connect to
        // three neighbors and cycles need no artificial terminal arm.
        for cols in 2..=nodes.len() / 2 {
            if !nodes.len().is_multiple_of(cols) {
                continue;
            }
            nodes.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
            for row in nodes.chunks_mut(cols) {
                row.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
            }
            let cuts = |axis: usize, count: usize| {
                let mut cuts = vec![p.lo[axis]];
                for k in 1..count {
                    let mut low = f64::NEG_INFINITY;
                    let mut high = f64::INFINITY;
                    for (i, (q, _)) in nodes.iter().enumerate() {
                        if [i % cols, i / cols][axis] < k {
                            low = low.max(q[axis]);
                        } else {
                            high = high.min(q[axis]);
                        }
                    }
                    cuts.push((low + high) * 0.5);
                }
                cuts.push(p.hi[axis]);
                cuts
            };
            if let Some(link) =
                Self::cells(p, 2, &nodes, &cuts(0, cols), &cuts(1, nodes.len() / cols))
            {
                return Some(link);
            }
        }
        nodes.sort_by(|a, b| a.1.cmp(&b.1));
        Self::polygons(p, &nodes, VORONOI, |index| {
            cell(p, nodes[index].0, &nodes, index)
        })
        .or_else(|| Self::regions(p, &nodes, REGIONS))
    }

    fn regions(p: &Pair, nodes: &[Site], layout: usize) -> Option<Self> {
        if let Some((mut polys, curved)) = regions::polygons(p, nodes) {
            let layout = if curved { CURVED } else { layout };
            return Self::polygons(p, nodes, layout, |i| Some(std::mem::take(&mut polys[i])));
        }
        // A tuple of owners need not identify a unique site. Use a
        // reproducible spatial order within each repeated tuple.
        let mut ordered = nodes.to_vec();
        ordered.sort_by(|a, b| a.1.cmp(&b.1));
        for group in ordered.chunk_by_mut(|a, b| a.1 == b.1) {
            let spread = |axis: usize| {
                let values = group.iter().map(|(q, _)| q[axis]);
                values.clone().fold(f64::NEG_INFINITY, f64::max)
                    - values.fold(f64::INFINITY, f64::min)
            };
            let axis = usize::from(spread(1) >= spread(0));
            group.sort_by(|(a, _), (b, _)| {
                a[axis]
                    .total_cmp(&b[axis])
                    .then_with(|| a[1 - axis].total_cmp(&b[1 - axis]))
            });
        }
        let mut linked = Self::repartition(p, &ordered, 1.)?;
        linked.repeated_sites = ordered;
        Some(linked)
    }

    fn repartition(p: &Pair, sites: &[Site], scale: f64) -> Option<Self> {
        let mut polys = regions::repeated(p, sites, scale)?;
        Self::polygons(p, sites, REPEATED, |i| Some(std::mem::take(&mut polys[i])))
    }

    fn partition(p: &Pair, axis: usize, nodes: &[Site], cuts: &[f64]) -> Option<Self> {
        if axis == 0 {
            Self::cells(p, axis, nodes, cuts, &[p.lo[1], p.hi[1]])
        } else {
            Self::cells(p, axis, nodes, &[p.lo[0], p.hi[0]], cuts)
        }
    }

    fn cells(p: &Pair, axis: usize, nodes: &[Site], xs: &[f64], ys: &[f64]) -> Option<Self> {
        let cols = xs.len() - 1;
        let mut parts = vec![];
        let mut walls = vec![];
        for (index, &(node, ref ids)) in nodes.iter().enumerate() {
            let mut part = p.clone();
            let col = index % cols;
            let row = index / cols;
            for (k, cut, i) in [(0, xs, col), (1, ys, row)] {
                part.lo[k] = cut[i];
                part.hi[k] = cut[i + 1];
                if node[k] <= part.lo[k] + EPS || node[k] >= part.hi[k] - EPS {
                    return None;
                }
            }
            if col > 0 {
                walls.push(Wall {
                    cells: [index - 1, index],
                    edges: [1, 3],
                    normal: BASIS[0],
                });
            }
            if row > 0 {
                walls.push(Wall {
                    cells: [index - cols, index],
                    edges: [2, 0],
                    normal: BASIS[1],
                });
            }
            part.faces = ids.iter().map(|&i| p.faces[i].clone()).collect();
            part.ids = ids.iter().map(|&i| p.ids[i]).collect();
            let fork = Fork::read(&part)?;
            if norm(sub(fork.node, node)) > 1e-7 {
                return None;
            }
            // Reject a fourth graph becoming visible within this cell.
            for i in 0..=16 {
                for j in 0..=16 {
                    let mut q = mix(part.lo, part.hi, i as f64 / 16.);
                    q[1] = mix(part.lo, part.hi, j as f64 / 16.)[1];
                    let mut top = f64::NEG_INFINITY;
                    for face in &part.faces {
                        top = top.max(Roof(face).at(q).ok()?[2] * p.sign);
                    }
                    for (k, face) in p.faces.iter().enumerate() {
                        if !ids.contains(&k) && Roof(face).at(q).ok()?[2] * p.sign + EPS >= top {
                            return None;
                        }
                    }
                }
            }
            part.fork = Some(Box::new(fork));
            parts.push(part);
        }
        Self::connect(axis, parts, walls)
    }

    fn connect(axis: usize, parts: Vec<Pair>, walls: Vec<Wall>) -> Option<Self> {
        let mut arms: Vec<_> = parts
            .iter()
            .map(|part| vec![0; part.fork.as_ref().unwrap().owners.len()])
            .collect();
        let mut bridges = vec![];
        for wall in &walls {
            let [a, b] = wall.cells;
            let [i, j] = wall.edges;
            let owners = |cell: usize, edge: usize| {
                let f = parts[cell].fork.as_ref().unwrap();
                [f.owners[edge], f.owners[(edge + 1) % f.owners.len()]]
            };
            let left = owners(a, i);
            let right = owners(b, j);
            if left.map(|v| parts[a].ids[v]) != [right[1], right[0]].map(|v| parts[b].ids[v]) {
                return None;
            }
            if left[0] != left[1] {
                let k = usize::from(i == 2);
                if axis < VORONOI
                    && !left
                        .iter()
                        .all(|&v| stationary(&parts[a].faces[v], k, parts[a].hi[k]))
                {
                    return None;
                }
                arms[a][i] = usize::MAX;
                arms[b][j] = usize::MAX;
                bridges.push((a, i, b, j));
            }
        }
        let mut edge_count = 0;
        for (part, slots) in parts.iter().zip(&mut arms) {
            let owners = &part.fork.as_ref()?.owners;
            for (i, slot) in slots.iter_mut().enumerate() {
                if *slot == 0 && owners[i] != owners[(i + 1) % owners.len()] {
                    edge_count += 1;
                    *slot = edge_count;
                }
            }
        }
        for (a, i, b, j) in bridges {
            edge_count += 1;
            arms[a][i] = edge_count;
            arms[b][j] = edge_count;
        }
        Some(Self {
            repeated_sites: Vec::new(),
            axis,
            parts,
            walls,
            arms,
            edge_count,
        })
    }

    fn owner_ids(&self) -> Vec<Vec<Id>> {
        self.parts
            .iter()
            .map(|part| {
                part.fork
                    .as_ref()
                    .unwrap()
                    .owners
                    .iter()
                    .map(|&i| part.ids[i])
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    pub(super) fn targets(&self, p: &Pair, s: &Solid, picks: &mut Picks) {
        let ids = self.owner_ids();
        let mut key = format!("free/linked/{}/{}/{ids:?}", p.sign, self.axis);
        if self.axis >= 2 {
            key.push_str(&format!("/{projection:?}", projection = self.arms));
        }
        for part in &self.parts {
            for path in &part.fork.as_ref().unwrap().paths {
                let points: Vec<_> = path.iter().map(|&q| s.world(q)).collect();
                picks.push(FREE, key.clone(), &points);
            }
        }
    }

    pub(super) fn blend(&self, laws: &Laws, parent: &Pair) -> R<Shell> {
        let result = self.assemble(laws);
        if self.axis != REPEATED || !matches!(&result,Err(e) if e.ends_with(BAD_FORK)) {
            return result;
        }
        // Shorten the artificial splice walls about their solved crossings.
        // Rebuild both sides together and require the same ordered owners
        // and radius slots as the saved pick before fitting the new cells.
        let mut source = parent.clone();
        source.linked = None;
        let owners = self.owner_ids();
        for scale in [0.75, 0.5] {
            let Some(candidate) = Self::repartition(&source, &self.repeated_sites, scale) else {
                continue;
            };
            if self.arms != candidate.arms || owners != candidate.owner_ids() {
                continue;
            }
            if let Ok(shell) = candidate.assemble(laws) {
                return Ok(shell);
            }
        }
        // Preserve the diagnostic from the original partition.
        result
    }

    fn assemble(&self, laws: &Laws) -> R<Shell> {
        let mut shell = Shell::default();
        let mut shells = vec![];
        for (side, part) in self.parts.iter().enumerate() {
            let fork = part.fork.as_ref().unwrap();

            let mut local = Laws::new();
            if let Some(&[r, end]) = laws.get(&FREE) {
                let ball = laws
                    .get(&(FREE + self.edge_count + 1 + side))
                    .map_or(r, |v| v[0]);
                local.insert(FREE, [ball, ball]);
                for i in 0..fork.owners.len() {
                    if fork.owners[i] == fork.owners[(i + 1) % fork.owners.len()] {
                        continue;
                    }
                    let k = self.arms[side][i];
                    let tip = laws.get(&(FREE + k)).map_or(end, |x| x[0]);
                    local.insert(FREE + local.len(), [ball, tip]);
                }
            }
            shells.push(
                fork.blend(&local, part)
                    .map_err(|e| format!("Junction {}: {e}", side + 1))?,
            );
        }
        for seam_wall in &self.walls {
            let [a, b] = seam_wall.cells;
            // A polygon can have parallel or collinear cuts. Identify the
            // wall by its own base segment as well as the outward normal.
            let fork = self.parts[a].fork.as_ref().unwrap();
            let i = seam_wall.edges[0];
            let x = fork.corners[i];
            let y = fork.corners[(i + 1) % fork.corners.len()];
            let wall = |half: &mut Shell, out: P| -> R<Vec<Rail>> {
                let wall = half
                    .0
                    .iter()
                    .position(|p| {
                        matches!(p.support, Support::Plane(n) if norm(sub(n,out)) < 1e-12)
                            && p.edges.iter().any(|e| {
                                e.len() == 2
                                    && ((norm(sub(xyz(e[0]), x)) < 1e-9
                                        && norm(sub(xyz(e[1]), y)) < 1e-9)
                                        || (norm(sub(xyz(e[0]), y)) < 1e-9
                                            && norm(sub(xyz(e[1]), x)) < 1e-9))
                            })
                    })
                    .ok_or(BAD_FORK)?;
                Ok(half.0.remove(wall).edges)
            };
            let mut seam = wall(&mut shells[a], seam_wall.normal)?;
            let edges = wall(&mut shells[b], mul(seam_wall.normal, -1.))?;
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
        for half in shells {
            shell.0.extend(half.0);
        }
        Ok(shell)
    }
}

// Intersect the stock with the closer half-plane for every other
// junction. All comparisons here are in the stock's XY chart.
fn cell(p: &Pair, site: P, nodes: &[Site], index: usize) -> Option<Vec<P>> {
    let mut poly = vec![p.lo, [p.hi[0], p.lo[1], 0.], p.hi, [p.lo[0], p.hi[1], 0.]];
    for (i, &(other, _)) in nodes.iter().enumerate() {
        if i == index {
            continue;
        }
        let mut delta = sub(other, site);
        delta[2] = 0.;
        if norm(delta) < EPS {
            return None;
        }
        let normal = unit(delta);
        let mid = mix(site, other, 0.5);
        let distance = |q| dot(sub(q, mid), normal);
        let mut clipped = vec![];
        for (&a, &b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
            let (u, v) = (distance(a), distance(b));
            if u <= 1e-11 {
                clipped.push(a);
            }
            if (u > 1e-11 && v < -1e-11) || (v > 1e-11 && u < -1e-11) {
                clipped.push(mix(a, b, u / (u - v)));
            }
        }
        if clipped.len() < 3 {
            return None;
        }
        poly = clipped;
    }
    Some(poly)
}

fn exterior(p: &Pair, a: P, b: P) -> bool {
    (0..2).any(|k| {
        [p.lo[k], p.hi[k]]
            .iter()
            .any(|&h| (a[k] - h).abs() < 1e-10 && (b[k] - h).abs() < 1e-10)
    })
}

// Two arms of a peripheral junction can exit through one stock side.
// Insert a vertex inside the intervening owner's interval so each fan
// ends at one transition. Internal walls always retain paired vertices.
fn split_exits(p: &Pair, poly: &[P]) -> Option<Vec<P>> {
    let owner = |q| {
        let mut best = (0, f64::NEG_INFINITY);
        for (i, f) in p.faces.iter().enumerate() {
            let z = Roof(f).at(q).ok()?[2] * p.sign;
            if z > best.1 {
                best = (i, z);
            }
        }
        Some(best.0)
    };
    let mut result = vec![];
    for (&a, &b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        result.push(a);
        if !exterior(p, a, b) {
            continue;
        }
        let ends = [owner(a)?, owner(b)?];
        let mut interval = None;
        for j in 1..64 {
            let t = j as f64 / 64.;
            if !ends.contains(&owner(mix(a, b, t))?) {
                let range = interval.get_or_insert((t, t));
                range.1 = t;
            }
        }
        if let Some((l, h)) = interval {
            result.push(mix(a, b, (l + h) * 0.5));
        }
    }
    Some(result)
}

impl Linked {
    fn polygons(
        p: &Pair,
        nodes: &[Site],
        layout: usize,
        mut polygon: impl FnMut(usize) -> Option<Vec<P>>,
    ) -> Option<Self> {
        let mut parts = vec![];
        let mut walls = vec![];
        let mut pending: Vec<(usize, usize, P, P)> = vec![];
        for (index, &(site, ref ids)) in nodes.iter().enumerate() {
            let poly = polygon(index)?;
            let mut part = p.clone();
            part.faces = ids.iter().map(|&i| p.faces[i].clone()).collect();
            part.ids = ids.iter().map(|&i| p.ids[i]).collect();
            let poly = if layout == VORONOI {
                split_exits(&part, &poly)?
            } else {
                poly
            };
            for (i, (&a, &b)) in poly.iter().zip(poly.iter().cycle().skip(1)).enumerate() {
                if norm(sub(a, b)) < EPS {
                    return None;
                }
                // Sample each triangle from the junction to a wall. A
                // missing owner invalidates this decomposition.
                for j in 1..=16 {
                    for k in 0..=j {
                        let q = mix(site, mix(a, b, k as f64 / j as f64), j as f64 / 16.);
                        let mut top = f64::NEG_INFINITY;
                        let mut hidden = f64::NEG_INFINITY;
                        for (l, face) in p.faces.iter().enumerate() {
                            let h = Roof(face).at(q).ok()?[2] * p.sign;
                            if ids.contains(&l) {
                                top = top.max(h);
                            } else {
                                hidden = hidden.max(h);
                            }
                        }
                        if hidden + EPS >= top {
                            return None;
                        }
                    }
                }
                if exterior(p, a, b) {
                    continue;
                }
                if let Some(pos) = pending
                    .iter()
                    .position(|&(_, _, x, y)| norm(sub(x, b)) < 1e-9 && norm(sub(y, a)) < 1e-9)
                {
                    let (other, j, x, y) = pending.swap_remove(pos);
                    walls.push(Wall {
                        cells: [other, index],
                        edges: [j, i],
                        normal: unit(cross(sub(y, x), BASIS[2])),
                    });
                } else {
                    pending.push((index, i, a, b));
                }
            }
            let fork = Fork::polygon(&part, poly, Some(site))?;
            part.fork = Some(Box::new(fork));
            parts.push(part);
        }
        if !pending.is_empty() {
            return None;
        }
        Self::connect(layout, parts, walls)
    }
}
