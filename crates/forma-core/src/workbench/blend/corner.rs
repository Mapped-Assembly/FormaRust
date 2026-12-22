//! Three orthogonal rolling cylinders sharing one spherical octant.
use super::*;

pub(super) fn block(s: &Solid) -> Option<[P; 2]> {
    let [l] = s.layers.as_slice() else {
        return None;
    };
    let [w] = l.loops.as_slice() else { return None };
    if w.len() != 4
        || w.iter()
            .any(|e| e.center.is_some() || (e.a[0] != e.b[0] && e.a[1] != e.b[1]))
    {
        return None;
    }
    let [mut a, mut b] = bounds(&vec![w.iter().map(|e| e.a).collect()]);
    a[2] = l.lo;
    b[2] = l.hi;
    Some([a, b])
}
fn frame(limits: [P; 2], mask: usize) -> (P, [P; 3]) {
    let high = |i| (mask >> i) & 1usize;
    let point = std::array::from_fn(|i| limits[high(i)][i]);
    let axes = std::array::from_fn(|i| mul(BASIS[i], if high(i) == 1 { -1. } else { 1. }));
    (point, axes)
}
pub(super) fn targets(stock: &Solid, limits: [P; 2], picks: &mut Picks) {
    for i in 0..8 {
        let (p, axes) = frame(limits, i);
        for (k, d) in axes.iter().enumerate() {
            let q = add(p, mul(*d, 0.24 * (limits[1][k] - limits[0][k])));
            picks.push(
                BALL + i,
                format!("ball/{i:03b}"),
                &[stock.world(p), stock.world(q)],
            )
        }
    }
}
pub(super) fn blend(limits: [P; 2], mask: usize, r: f64) -> R<Shell> {
    let (p, d) = frame(limits, mask);
    let length = sub(limits[1], limits[0]);
    if length.iter().any(|&l| l <= r + EPS) {
        return Err("Ball reaches the opposing face".into());
    }
    let mut shell = Shell::default();
    let center = d.iter().fold(p, |a, &u| add(a, mul(u, r)));
    shell.octant(center, d.map(|v| mul(v, -1.)), r);
    for i in 0..3 {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        let at = |x, y, z| add(p, add(mul(d[i], x), add(mul(d[j], y), mul(d[k], z))));
        let (x, y, z) = (length[i], length[j], length[k]);
        let profile = |t| arc(at(t, r, 0.), at(t, 0., 0.), at(t, 0., r));
        shell.patch(vec![profile(r), profile(x)], mul(add(d[j], d[k]), -1.));
        shell.polygon(
            &[at(0., r, r), at(0., y, r), at(0., y, z), at(0., r, z)],
            mul(d[i], -1.),
        );
        let pts = [
            at(x, 0., r),
            at(x, 0., z),
            at(x, y, z),
            at(x, y, 0.),
            at(x, r, 0.),
        ];
        let mut edges = vec![profile(x)];
        edges.extend(pts.windows(2).map(|v| line(v[0], v[1])));
        shell.plane(edges, d[i]);
    }
    Ok(shell)
}
