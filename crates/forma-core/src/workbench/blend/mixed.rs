//! Transition from a common corner ball to an independently specified
//! section radius on each edge. All arcs lie in planes normal to the
//! original edge. The setback ramps have zero slope at both ends.
use super::*;

pub(super) const EDGE: usize = 410_000;
pub(super) const PRISM: usize = 420_000;

/// Return both tangent rails in the direction p -> q. Each spatial
/// control section is affine in radius, with the same rational weights.
/// Consequently these cubic strips reproduce the smoothstep law exactly.
pub(super) fn ribbon(
    shell: &mut Shell,
    [p, q]: [P; 2],
    [a, b]: [P; 2],
    ball: f64,
    law: [f64; 2],
) -> [Vec<Rail>; 2] {
    let bisector = mul(add(a, b), 1. / (1. + dot(a, b)));
    let mut sides: [Vec<Rail>; 2] = [vec![], vec![]];
    let radii = [ball, law[0], law[1], ball];
    for (i, w) in radii.windows(2).enumerate() {
        let count = if w[0] == w[1] { 1 } else { 3 };
        let net: Vec<_> = (0..=count)
            .map(|j| {
                let t = (i as f64 + j as f64 / count as f64) / 3.;
                let r = w[usize::from(j * 2 > count)];
                let center = add(add(p, mul(sub(q, p), t)), mul(bisector, ball - r));
                corner::circle(center, r, a, b)
            })
            .collect();
        for k in 0..2 {
            sides[k].push(net.iter().map(|row| row[2 * k]).collect());
        }
        shell.patch(net, add(a, b))
    }
    sides
}

/// Verify the entire control polygon stays in the wedge between this
/// original edge and the face's interior. Adjacent wedges are disjoint.
pub(super) fn clearance(rails: &[Rail], normal: P, inside: P, id: usize) -> R<()> {
    let p = xyz(rails[0][0]);
    let q = xyz(*rails.last().unwrap().last().unwrap());
    let sign = dot(cross(sub(q, p), sub(inside, p)), normal).signum();
    for v in rails.iter().flatten().map(|&p| xyz(p)) {
        let area = |a, b| sign * dot(cross(sub(b, a), sub(v, a)), normal);
        if area(q, inside) < -EPS || area(inside, p) < -EPS || norm(sub(v, inside)) < EPS {
            return Err(format!("Edge {id} reaches an adjacent corner trim"));
        }
    }
    Ok(())
}
