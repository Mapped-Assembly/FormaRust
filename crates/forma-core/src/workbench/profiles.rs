//! Constrained planar contours and solid constructors.
use super::*;
use std::f64::consts::{PI, TAU};
fn xy(x: f64, y: f64) -> P {
    [x, y, 0.]
}
fn polar(r: f64, a: f64) -> P {
    xy(r * a.cos(), r * a.sin())
}
fn turn(a: P, b: P, c: P) -> f64 {
    cross(sub(b, a), sub(c, b))[2]
}
fn area(p: &[P]) -> f64 {
    (0..p.len())
        .map(|i| cross(p[i], p[(i + 1) % p.len()])[2])
        .sum::<f64>()
        / 2.
}
fn intersects(a: P, b: P, c: P, d: P) -> bool {
    let side = |x: f64| if x.abs() < EPS { 0. } else { x.signum() };
    (0..2).all(|i| a[i].max(b[i]) + EPS >= c[i].min(d[i]) && c[i].max(d[i]) + EPS >= a[i].min(b[i]))
        && side(turn(a, b, c)) * side(turn(a, b, d)) <= 0.
        && side(turn(c, d, a)) * side(turn(c, d, b)) <= 0.
}
fn check(mut p: Face) -> R<Face> {
    let n = p.len();
    if !(3..=256).contains(&n) || area(&p).abs() < EPS {
        return Err("Use a closed profile with 3–256 samples and positive area".into());
    }
    simple(&p)?;
    if area(&p) < 0. {
        p.reverse()
    }
    Ok(p)
}
pub(super) fn simple(p: &[P]) -> R<()> {
    let n = p.len();
    for i in 0..n {
        let j = (i + 1) % n;
        if norm(sub(p[i], p[j])) < EPS {
            return Err("Coincident profile vertices".into());
        }
        for k in i + 1..n {
            let l = (k + 1) % n;
            if k != j && l != i && intersects(p[i], p[j], p[k], p[l]) {
                return Err("Sketch crosses itself".into());
            }
        }
    }
    Ok(())
}
fn arc(p: &mut Face, a: P, b: P, sweep: f64) -> R<()> {
    if sweep.abs() < EPS {
        return Ok(());
    }
    if sweep.abs() > 330. || sweep.abs() < 0.1 {
        return Err("Arc sweep must be between 0.1° and 330° in magnitude".into());
    }
    let theta = sweep.to_radians();
    let [x, y, _] = sub(b, a);
    let centre = add(
        mul(add(a, b), 0.5),
        mul(xy(-y, x), 0.5 / (theta / 2.).tan()),
    );
    let v = sub(a, centre);
    let n = (sweep.abs() / 7.5).ceil().max(2.) as usize;
    for i in 1..n {
        p.push(add(
            centre,
            polar(norm(v), v[1].atan2(v[0]) + theta * i as f64 / n as f64),
        ))
    }
    Ok(())
}
pub(super) fn sketch(k: &Kind) -> R<Face> {
    let p = match *k {
        Kind::Circle { x, y, radius } => {
            positive(radius)?;
            (0..48)
                .map(|i| add(xy(x, y), polar(radius, TAU * i as f64 / 48.)))
                .collect()
        }
        Kind::Rectangle {
            x,
            y,
            width,
            height,
        } => {
            positive(width)?;
            positive(height)?;
            [-1., 1.]
                .into_iter()
                .flat_map(|s| {
                    [
                        xy(x + s * width / 2., y + s * height / 2.),
                        xy(x - s * width / 2., y + s * height / 2.),
                    ]
                })
                .collect()
        }
        Kind::Path {
            x,
            y,
            ref segments,
            closing,
        } => {
            let mut a = xy(x, y);
            let origin = a;
            let mut p = vec![a];
            if segments.len() > 128 {
                return Err("Too many segments".into());
            }
            for seg in segments {
                positive(seg.length)?;
                let b = add(a, polar(seg.length, seg.angle.to_radians()));
                arc(&mut p, a, b, seg.sweep)?;
                p.push(b);
                a = b
            }
            arc(&mut p, a, origin, closing)?;
            p
        }
        _ => return Err("Choose a sketch".into()),
    };
    check(p)
}
// Round or bevel vertical edges by replacing the corresponding sketch vertices.
pub(super) fn corners(p: &Face, size: f64, corner: usize, round: bool) -> R<Face> {
    positive(size)?;
    let mut q = vec![];
    let n = p.len();
    if corner > n {
        return Err("Corner outside profile".into());
    }
    for i in 0..n {
        let b = p[i];
        if corner != 0 && corner != i + 1 {
            q.push(b);
            continue;
        }
        let u = sub(p[(i + n - 1) % n], b);
        let v = sub(p[(i + 1) % n], b);
        let angle = dot(unit(u), unit(v)).clamp(-1., 1.).acos();
        let run = if round {
            size / (angle / 2.).tan()
        } else {
            size
        };
        if angle > PI - EPS || run * if corner == 0 { 2. } else { 1. } >= norm(u).min(norm(v)) - EPS
        {
            return Err("Edge treatment exceeds available straight edge".into());
        }
        let a = add(b, mul(unit(u), run));
        let c = add(b, mul(unit(v), run));
        q.push(a);
        if round {
            arc(
                &mut q,
                a,
                c,
                (PI - angle).to_degrees() * turn(a, b, c).signum(),
            )?
        }
        q.push(c);
    }
    check(q)
}
pub(super) fn cap(p: &Face) -> R<Mesh> {
    let mut q = p.clone();
    let mut faces = vec![];
    while q.len() > 3 {
        let n = q.len();
        if (0..n).all(|i| turn(q[i], q[(i + 1) % n], q[(i + 2) % n]) > EPS) {
            break;
        }
        let Some(i) = (0..n).find(|&i| {
            let (a, b, c) = (q[(i + n - 1) % n], q[i], q[(i + 1) % n]);
            turn(a, b, c) > EPS
                && !q.iter().any(|&v| {
                    v != a
                        && v != b
                        && v != c
                        && turn(a, b, v) >= -EPS
                        && turn(b, c, v) >= -EPS
                        && turn(c, a, v) >= -EPS
                })
        }) else {
            return Err("Cannot triangulate profile".into());
        };
        faces.push(vec![q[(i + n - 1) % n], q[i], q[(i + 1) % n]]);
        q.remove(i);
    }
    faces.push(q);
    Ok(faces)
}
fn wall(m: &mut Mesh, a: P, b: P, c: P, d: P) {
    if norm(sub(a, d)) < EPS {
        m.push(vec![a, b, c])
    } else if norm(sub(b, c)) < EPS {
        m.push(vec![a, b, d])
    } else if dot(unit(cross(sub(b, a), sub(c, a))), sub(d, a)).abs() < EPS {
        m.push(vec![a, b, c, d])
    } else {
        m.extend([vec![a, b, c], vec![a, c, d]])
    }
}
pub(super) fn skin(rings: &[Face]) -> R<Mesh> {
    let mut m = cap(&rings[0])?;
    for f in &mut m {
        f.reverse()
    }
    m.extend(cap(rings.last().unwrap())?);
    for pair in rings.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let n = a.len();
        for i in 0..n {
            let j = (i + 1) % n;
            wall(&mut m, a[i], a[j], b[j], b[i])
        }
    }
    Ok(m)
}
pub(super) fn extrude(p: &Face, h: f64) -> R<Mesh> {
    positive(h)?;
    skin(&[p.clone(), p.iter().map(|&v| add(v, [0., 0., h])).collect()])
}
// A fixed-orientation sweep along a quadratic path, monotone in Z.
pub(super) fn sweep(p: &Face, h: f64, dx: f64, dy: f64, bend: f64) -> R<Mesh> {
    positive(h)?;
    let mut rings = vec![];
    for i in 0..=16 {
        let t = i as f64 / 16.;
        rings.push(
            p.iter()
                .map(|&v| add(v, [dx * t + 4. * t * (1. - t) * bend, dy * t, h * t]))
                .collect(),
        )
    }
    skin(&rings)
}
pub(super) fn loft_rings(p: &Face, q: &Face, h: f64) -> R<[Face; 2]> {
    positive(h)?;
    // Match different vertex counts by splitting edges, retaining every corner.
    fn sample(p: &Face, t: f64) -> P {
        let s = t * p.len() as f64;
        let i = s.floor() as usize;
        add(
            p[i % p.len()],
            mul(sub(p[(i + 1) % p.len()], p[i % p.len()]), s.fract()),
        )
    }
    let mut q = q.clone();
    let centre = |a: &Face| mul(a.iter().copied().fold([0.; 3], add), 1. / a.len() as f64);
    let start = unit(sub(p[0], centre(p)));
    let ctr = centre(&q);
    let j = (0..q.len())
        .max_by(|&a, &b| {
            dot(start, unit(sub(q[a], ctr))).total_cmp(&dot(start, unit(sub(q[b], ctr))))
        })
        .unwrap();
    q.rotate_left(j);
    let mut ts: Vec<_> = [p.len(), q.len()]
        .into_iter()
        .flat_map(|n| (0..n).map(move |i| i as f64 / n as f64))
        .collect();
    ts.sort_by(f64::total_cmp);
    ts.dedup_by(|a, b| (*a - *b).abs() < EPS);
    let a: Face = ts.iter().map(|&t| sample(p, t)).collect();
    let b: Face = ts
        .iter()
        .map(|&t| add(sample(&q, t), [0., 0., h]))
        .collect();
    for i in 1..16 {
        let t = i as f64 / 16.;
        check(
            a.iter()
                .zip(&b)
                .map(|(&x, &y)| add(mul(x, 1. - t), mul(y, t)))
                .collect(),
        )?;
    }
    Ok([a, b])
}
pub(super) fn revolve(p: &Face, offset: f64) -> R<Mesh> {
    if p.iter().any(|v| v[0] + offset < 0.) {
        return Err("Profile crosses axis. Increase radial offset".into());
    }
    let mut m = vec![];
    let pos = |i: usize, j: usize| {
        let [r, z, _] = p[i];
        let [x, y, _] = polar(r + offset, TAU * (j % 48) as f64 / 48.);
        [x, y, z]
    };
    for i in 0..p.len() {
        let k = (i + 1) % p.len();
        if p[i][0] + offset == 0. && p[k][0] + offset == 0. {
            continue;
        }
        for j in 0..48 {
            wall(&mut m, pos(i, j), pos(i, j + 1), pos(k, j + 1), pos(k, j))
        }
    }
    Ok(m)
}
