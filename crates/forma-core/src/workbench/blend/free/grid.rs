//! Crossings of two independent families of section fillets. The tensor
//! sum preserves the circular section of each rail through every crossing.
use super::*;

#[derive(Clone)]
pub(super) struct Grid {
    other: Box<Pair>,
    ids: Vec<Id>,
    datum: f64,
}

// Equal knot spaces and separable weights make the identities at the
// control points sufficient over the entire domain (including knot spans).
fn compatible(base: &Patch, p: &Patch, along: usize) -> bool {
    if base.u.knots != p.u.knots
        || base.v.knots != p.v.knots
        || base.u.degree != p.u.degree
        || base.v.degree != p.v.degree
    {
        return false;
    }
    let a = &base.net;
    let b = &p.net;
    let close = |x: f64| x.abs() < 1e-10;
    for (i, row) in b.iter().enumerate() {
        for (j, &[x, y, z, w]) in row.iter().enumerate() {
            let q = a[i][j];
            let (u, v) = if along == 0 { (i, 0) } else { (0, j) };
            if x != q[0]
                || y != q[1]
                || w != q[3]
                || x != b[i][0][0]
                || y != b[0][j][1]
                || !close(w - b[i][0][3] * b[0][j][3] / b[0][0][3])
                || !close(z - b[i][0][2] - b[0][j][2] + b[0][0][2])
                || !close(z - q[2] - b[u][v][2] + a[u][v][2])
            {
                return false;
            }
        }
    }
    true
}

impl Pair {
    // A straight transverse section takes the exact rail path first.
    // Read its original roof pair only while the rail is still sharp.
    fn grid_input(body: &Body) -> Option<(&Pair, &Solid)> {
        if let Some(SupportSet {
            body: Source::Free(pair),
            frame,
        }) = &body.support
        {
            return Some((pair, frame));
        }
        let (Skin::Blend(shell), frame) = body.patch.as_ref()? else {
            return None;
        };
        match shell.1.as_ref()? {
            Chain::Rails(profile, laws) if laws.is_empty() => {
                Some((profile.grid_input.as_deref()?, frame))
            }
            _ => None,
        }
    }

    pub(super) fn grid(a: &Body, b: &Body, mode: Mode) -> Option<(Self, Solid)> {
        let (l, left) = Self::grid_input(a)?;
        let (r, right) = Self::grid_input(b)?;
        let Sweep::Linear(axis) = l.sweep else {
            return None;
        };
        if !matches!(r.sweep,Sweep::Linear(k) if k==axis)
            || l.is_fork()
            || r.is_fork()
            || l.grid.is_some()
            || r.grid.is_some()
            || l.sign != r.sign
            || mode == Mode::Cut
            || (mode == Mode::Union) != (l.sign > 0.)
            || l.lo != r.lo
            || l.hi != r.hi
            || left.axes != right.axes
            || left.origin != right.origin
            || l.faces.len() != r.faces.len()
            || l.owners != r.owners
        {
            return None;
        }
        let seed = l.owners[0];
        let base = &l.faces[seed];
        for (p, q) in l.faces.iter().zip(&r.faces) {
            if !compatible(base, p, 1 - axis)
                || !compatible(&r.faces[seed], q, 1 - axis)
                || !compatible(p, q, axis)
            {
                return None;
            }
            // Every corresponding roof must have exactly the same lift.
            if p.net
                .iter()
                .flatten()
                .zip(q.net.iter().flatten())
                .zip(
                    base.net
                        .iter()
                        .flatten()
                        .zip(r.faces[seed].net.iter().flatten()),
                )
                .any(|((x, y), (u, v))| (x[2] - y[2] - u[2] + v[2]).abs() > 1e-10)
            {
                return None;
            }
        }
        let (first, last) = if l.sign * (base.at(0., 0.)[2] - r.faces[seed].at(0., 0.)[2]) > 0. {
            (l, r)
        } else {
            (r, l)
        };
        let mut p = first.clone();
        let datum = p.faces[seed].at(0., 0.)[2];
        let mut other = Pair {
            faces: vec![p.faces[seed].clone(), last.faces[seed].clone()],
            ids: vec![p.ids[seed], last.ids[seed]],
            owners: vec![],
            paths: vec![],
            fans: vec![],
            sweep: Sweep::Linear(1 - axis),
            lo: p.lo,
            hi: p.hi,
            sign: p.sign,
            linked: None,
            fork: None,
            grid: None,
        };
        other.trace().ok()?;
        // Display both selectable seam families on the exposed envelope.
        for point in p.paths.iter_mut().flatten() {
            let z = last.faces[seed].height(*point).ok()?[2]
                - first.faces[seed].height(*point).ok()?[2];
            if p.sign * z > 0. {
                point[2] += z
            }
        }
        for point in other.paths.iter_mut().flatten() {
            let mut lift = 0_f64;
            for face in &p.faces {
                let dz = face.height(*point).ok()?[2] - p.faces[seed].height(*point).ok()?[2];
                if p.sign * (dz - lift) > 0. {
                    lift = dz
                }
            }
            point[2] += lift
        }
        p.grid = Some(Grid {
            other: Box::new(other),
            ids: last.ids.clone(),
            datum,
        });
        Some((p, left.clone()))
    }

    fn rails(&self, laws: &Laws, offset: usize) -> R<Vec<Rail>> {
        let mut local = Laws::new();
        for i in 0..self.paths.len() {
            if let Some(&[r, end]) = laws.get(&(FREE + i + offset)) {
                if r != end {
                    return Err(
                        "Crossing chains require a constant section radius per chain".into(),
                    );
                }
                local.insert(FREE + i, [r, end]);
            }
        }
        for parts in [1, 2, 4, 8, 16] {
            let (mut row, err) = self.ray(0.).section(&local, 0., parts)?;
            if err <= 1e-7 {
                row.truncate(row.len() - 2);
                return Ok(row.into_iter().skip(1).map(|s| s.0).collect());
            }
        }
        Err("Crossing section tolerance exhausted".into())
    }
}
impl Grid {
    pub(super) fn targets(&self, p: &Pair, s: &Solid, picks: &mut Picks) {
        // Enumerate exposed cells from low to high Y, then low to high X.
        // Regrouping the Boolean pairs can transpose the solver's sweeps,
        // but it must not change a cell's roof or a chain's physical side.
        let first_is_x = matches!(p.sweep, Sweep::Linear(1));
        let (xs, ys) = if first_is_x {
            (&p.owners, &self.other.owners)
        } else {
            (&self.other.owners, &p.owners)
        };
        let roofs = [&p.ids, &self.ids];
        let mut cells = Vec::with_capacity(xs.len() * ys.len());
        for &y in ys {
            for &x in xs {
                cells.push(if first_is_x { roofs[y][x] } else { roofs[x][y] });
            }
        }
        let key = format!(
            "free/grid/xy/{}/{}/{}/{cells:?}",
            p.sign,
            xs.len(),
            ys.len()
        );
        let legacy = format!(
            "grid/{:?}/{}/{:?}/{:?}/{:?}/{:?}",
            p.sweep, p.sign, p.ids, self.ids, p.owners, self.other.owners
        );
        for (i, path) in p.paths.iter().chain(&self.other.paths).enumerate() {
            let points: Vec<_> = path.iter().map(|&q| s.world(q)).collect();
            let (axis, rank) = if i < p.paths.len() {
                (usize::from(!first_is_x), i)
            } else {
                (usize::from(first_is_x), i - p.paths.len())
            };
            picks.legacy.insert(FREE + i, format!("free/{legacy}/{i}"));
            picks.push(FREE + i, format!("{key}/{axis}/{rank}"), &points);
        }
    }
    pub(super) fn blend(&self, p: &Pair, laws: &Laws) -> R<Shell> {
        let mut shell = Shell::default();
        let one = p.rails(laws, 0)?;
        let two = self.other.rails(laws, p.paths.len())?;
        let (xs, ys) = if matches!(p.sweep, Sweep::Linear(1)) {
            (one, two)
        } else {
            (two, one)
        };
        let sum = |x: Pole, y: Pole| [x[0], y[1], x[2] + y[2] - self.datum, x[3] * y[3]];
        if xs.len() * ys.len() > 448 {
            return Err("Too many crossing patches".into());
        }
        for x in &xs {
            for y in &ys {
                let net: Vec<Rail> = x
                    .iter()
                    .map(|&a| y.iter().map(|&b| sum(a, b)).collect())
                    .collect();
                if net.iter().flatten().any(|v| v[2] <= EPS) {
                    return Err("Crossing reaches base".into());
                }
                shell.patch(net, BASIS[2]);
            }
        }
        for (axis, sides, edges) in [(0, &xs, &ys), (1, &ys, &xs)] {
            for (end, sign) in [
                (sides[0][0], -1.),
                (*sides.last().unwrap().last().unwrap(), 1.),
            ] {
                let mut wall: Vec<Rail> = edges
                    .iter()
                    .map(|e| {
                        e.iter()
                            .map(|&a| if axis == 0 { sum(end, a) } else { sum(a, end) })
                            .collect()
                    })
                    .collect();
                let a = xyz(wall[0][0]);
                let b = xyz(*wall.last().unwrap().last().unwrap());
                let down = |[x, y, _]: P| [x, y, 0.];
                wall.extend([line(b, down(b)), line(down(b), down(a)), line(down(a), a)]);
                shell.plane(wall, mul(BASIS[axis], sign));
            }
        }
        shell.polygon(
            &[p.lo, [p.lo[0], p.hi[1], 0.], p.hi, [p.hi[0], p.lo[1], 0.]],
            mul(BASIS[2], -1.),
        );
        Ok(shell)
    }
}
