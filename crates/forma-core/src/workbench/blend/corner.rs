//! Three edge cylinders roll into a common sphere. The outgoing profiles
//! are projected along the cylinder generators onto the actual end planes.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Prism {
    ring: [P; 4],
    z: [f64; 2],
    rect: bool,
}
pub(super) fn block(s: &Solid) -> Option<Prism> {
    let [l] = s.layers.as_slice() else {
        return None;
    };
    let [w] = l.loops.as_slice() else { return None };
    if w.len() != 4 || w.iter().any(|e| e.center.is_some()) {
        return None;
    }
    for i in 0..4 {
        let a = w[i];
        let b = w[(i + 1) % 4];
        if cross(a.dir(a.b), b.dir(b.a))[2] < 1e-5 {
            return None;
        }
    }
    let rect = w.iter().all(|e| e.a[0] == e.b[0] || e.a[1] == e.b[1]);
    let mut ring = std::array::from_fn(|i| w[i].a);
    let first = (0..4).min_by(|&i, &j| {
        ring[i][0]
            .total_cmp(&ring[j][0])
            .then(ring[i][1].total_cmp(&ring[j][1]))
    })?;
    ring.rotate_left(first);
    Some(Prism {
        ring,
        z: [l.lo, l.hi],
        rect,
    })
}
impl Prism {
    // Preserve the box's three side bits. On skew stock use a cyclic
    // base vertex and a cap bit. Local directions disambiguate reordering.
    fn point(&self, mask: usize, bits: usize) -> P {
        let i = if self.rect {
            [0, 1, 3, 2][mask % 4]
        } else {
            mask % 4
        };
        let j = match bits % 4 {
            0 => 0,
            1 => 1,
            2 => 3,
            _ => 2,
        };
        let [x, y, _] = self.ring[(i + j) % 4];
        [x, y, self.z[(mask ^ bits) >> 2]]
    }
}
pub(super) fn targets(stock: &Solid, prism: Prism, picks: &mut Picks) {
    for i in 0..8 {
        let p = prism.point(i, 0);
        let rays = [1, 2, 4].map(|bits| sub(prism.point(i, bits), p));
        let key = if prism.rect {
            format!("ball/{i:03b}")
        } else {
            let directions = [rays[0], rays[1]].map(|d| unit(d).map(|x| (x * 1e8).round() as i64));
            format!("ball/prism/{}/{directions:?}", i >> 2)
        };
        for d in rays {
            picks.push(
                BALL + i,
                key.clone(),
                &[stock.world(p), stock.world(add(p, mul(d, 0.24)))],
            )
        }
    }
}
pub(super) fn circle(center: P, r: f64, a: P, b: P) -> Rail {
    let pt = |n| add(center, mul(n, r));
    let denominator = 1. + dot(a, b);
    let control = pt(mul(add(a, b), 1. / denominator));
    vec![
        pole(pt(a), 1.),
        pole(control, (denominator / 2.).sqrt()),
        pole(pt(b), 1.),
    ]
}
pub(super) fn blend(prism: Prism, mask: usize, r: f64) -> R<Shell> {
    let at = |bits| prism.point(mask, bits);
    let p = at(0);
    let d = [1, 2, 4].map(|i| unit(sub(at(i), p)));
    let outward = |i: usize, far: bool| {
        let start = if far { 1 << i } else { 0 };
        let ray = |j| sub(at(start | (1usize << j)), at(start));
        let n = unit(cross(ray((i + 1) % 3), ray((i + 2) % 3)));
        if (dot(n, d[i]) > 0.) == far {
            n
        } else {
            mul(n, -1.)
        }
    };
    let normals: [P; 3] = std::array::from_fn(|i| outward(i, false));
    let mut center = p;
    for i in 0..3 {
        center = add(center, mul(d[i], -r / dot(normals[i], d[i])));
    }
    let mut near: Vec<Rail> = vec![];
    let mut far: Vec<Rail> = vec![];
    for i in 0..3 {
        let n = outward(i, true);
        let section = circle(center, r, normals[(i + 1) % 3], normals[(i + 2) % 3]);
        let mut projected = vec![];
        for &q in &section {
            let length = dot(n, sub(at(1 << i), xyz(q))) / dot(n, d[i]);
            if length <= EPS {
                return Err("Ball reaches the opposing face".into());
            }
            let end = add(xyz(q), mul(d[i], length));
            for k in 0..3 {
                if k != i && dot(outward(k, true), sub(at(1 << k), end)) <= EPS {
                    return Err("Rolling corner intersects a neighboring face".into());
                }
            }
            projected.push(pole(end, q[3]))
        }
        near.push(section);
        far.push(projected)
    }
    let mut shell = Shell::default();
    shell.spherical_corner(center, normals, r);
    for i in 0..3 {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        shell.patch(
            vec![near[i].clone(), far[i].clone()],
            add(normals[j], normals[k]),
        );
        shell.polygon(
            &[
                xyz(near[j][2]),
                xyz(far[j][2]),
                at((1 << j) | (1 << k)),
                xyz(far[k][0]),
            ],
            normals[i],
        );
        let pts = [
            xyz(far[i][2]),
            at((1 << i) | (1 << j)),
            at(7),
            at((1 << i) | (1 << k)),
            xyz(far[i][0]),
        ];
        let mut edges = vec![far[i].clone()];
        edges.extend(pts.windows(2).map(|v| line(v[0], v[1])));
        shell.plane(edges, outward(i, true));
    }
    Ok(shell)
}
