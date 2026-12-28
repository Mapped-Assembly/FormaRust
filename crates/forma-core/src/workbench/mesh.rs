//! Convex face splitting. All distances in mm. Model with outward winding.
use super::*;
pub(super) const EPS: f64 = 1e-7;
pub(super) type P = [f64; 3];
pub(super) type Face = Vec<P>;
pub(super) type Mesh = Vec<Face>;
pub(super) fn sub(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] - b[i])
}
pub(super) fn add(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] + b[i])
}
pub(super) fn mul(a: P, t: f64) -> P {
    a.map(|x| x * t)
}
pub(super) fn dot(a: P, b: P) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
pub(super) fn cross([x, y, z]: P, [a, b, c]: P) -> P {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}
pub(super) fn norm(a: P) -> f64 {
    dot(a, a).sqrt()
}
pub(super) fn unit(a: P) -> P {
    mul(a, 1. / norm(a))
}
pub(super) fn normal(f: &Face) -> P {
    face_normal(f)
}
pub(super) fn face_normal(f: &[P]) -> P {
    unit(f.windows(2).fold([0.; 3], |n, p| {
        add(n, cross(sub(p[0], f[0]), sub(p[1], f[0])))
    }))
}
pub(super) fn face_volume(f: &[P]) -> f64 {
    f.windows(2)
        .map(|e| dot(f[0], cross(e[0], e[1])) / 6.)
        .sum()
}
pub(super) fn volume(m: &Mesh) -> f64 {
    m.iter().map(|f| face_volume(f)).sum()
}
pub(super) fn bounds(m: &Mesh) -> [P; 2] {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in m.iter().flatten() {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    [lo, hi]
}
pub(super) fn overlap(a: [P; 2], b: [P; 2]) -> bool {
    (0..3).all(|i| a[1][i].min(b[1][i]) - a[0][i].max(b[0][i]) > EPS)
}
// A splitter classifies coplanar polygons by orientation. Clipping A against B
// and B against A must retain only one copy of a shared boundary.
struct Plane(P, f64);
impl Plane {
    fn from(f: &Face) -> Self {
        let n = normal(f);
        Self(n, dot(n, f[0]))
    }
    fn split(&self, f: Face, front: &mut Mesh, back: &mut Mesh, cop: [bool; 2]) {
        let d: Vec<_> = f.iter().map(|p| dot(*p, self.0) - self.1).collect();
        let pos = d.iter().any(|&t| t > EPS);
        let neg = d.iter().any(|&t| t < -EPS);
        if !pos && !neg {
            if cop[usize::from(dot(normal(&f), self.0) > 0.)] {
                front.push(f)
            } else {
                back.push(f)
            }
            return;
        }
        if !pos {
            back.push(f);
            return;
        }
        if !neg {
            front.push(f);
            return;
        }
        let (mut a, mut b) = (vec![], vec![]);
        for i in 0..f.len() {
            let j = (i + 1) % f.len();
            if d[i] >= -EPS {
                a.push(f[i])
            }
            if d[i] <= EPS {
                b.push(f[i])
            }
            if (d[i] > EPS && d[j] < -EPS) || (d[i] < -EPS && d[j] > EPS) {
                let x = add(f[i], mul(sub(f[j], f[i]), d[i] / (d[i] - d[j])));
                a.push(x);
                b.push(x);
            }
        }
        front.push(a);
        back.push(b);
    }
}
fn invert(m: &mut Mesh) {
    for f in m {
        f.reverse()
    }
}
// Iterative BSP traversal avoids a stack frame per facet for convex surfaces.
// Outside is the positive half-space at a front leaf, inside at a back leaf.
fn clip(input: Mesh, solid: &Mesh, inside: bool, cop: [bool; 2]) -> R<Mesh> {
    let mut queue = vec![(input, solid.clone())];
    let mut out = vec![];
    let mut budget = 2_500_000i64;
    while let Some((mut faces, mut planes)) = queue.pop() {
        budget -= (faces.len() + planes.len()) as i64;
        if budget < 0 {
            return Err("Boolean too complex. Simplify the profiles.".into());
        }
        let s = Plane::from(&planes.pop().unwrap());
        let (mut a, mut b, mut c, mut d) = (vec![], vec![], vec![], vec![]);
        for f in faces.drain(..) {
            s.split(f, &mut a, &mut b, cop)
        }
        for f in planes {
            if f.iter().any(|p| (dot(*p, s.0) - s.1).abs() > EPS) {
                s.split(f, &mut c, &mut d, [false, true])
            }
        }
        for (x, y, keep) in [(a, c, !inside), (b, d, inside)] {
            if x.is_empty() {
                continue;
            }
            if !y.is_empty() {
                queue.push((x, y))
            } else if keep {
                out.extend(x)
            }
        }
    }
    Ok(out)
}
pub(super) fn boolean(a: &Mesh, b: &Mesh, op: Mode) -> R<Mesh> {
    let cut = op == Mode::Cut;
    let inside = op == Mode::Intersect;
    // For subtraction A outside B, keep opposing coplanar faces. B inside A
    // supplies the reversed cut wall, excluding all coincident patches.
    let mut x = clip(
        a.clone(),
        b,
        inside,
        if cut {
            [true, false]
        } else {
            [inside, !inside]
        },
    )?;
    let mut y = if cut {
        let mut rev = b.clone();
        invert(&mut rev);
        clip(rev, a, true, [true, true])?
    } else {
        clip(b.clone(), a, inside, [inside, inside])?
    };
    x.append(&mut y);
    Ok(x)
}
