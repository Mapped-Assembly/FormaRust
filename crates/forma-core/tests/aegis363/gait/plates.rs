//! Standing cross sections in mm. The chest, collar and crown travel
//! with the front panels. The belt, lumbar flanks and elbow guards
//! travel with the rear panels. Every strip starts on a source edge.
use crate::{Tri, V};

/// Outermost transverse edge with at least 6 mm of X span. Score the
/// less exposed end, so both ends of the attachment sit near the rim.
fn anchor(mesh: &[Tri], axis: usize, sign: f64) -> [V; 2] {
    let mut best = f64::NEG_INFINITY;
    let mut edge = None;
    for t in mesh {
        for i in 0..3 {
            let [mut a, mut b] = [t[i], t[(i + 1) % 3]];
            if b[0] < a[0] {
                std::mem::swap(&mut a, &mut b);
            }
            if b[0] - a[0] < 6. {
                continue;
            }
            let score = (sign * a[axis]).min(sign * b[axis]);
            if score > best {
                best = score;
                edge = Some([a, b]);
            }
        }
    }
    edge.expect("attachment edge on the fitted panel")
}

fn join(out: &mut Vec<Tri>, [a, b]: [V; 2], [c, d]: [V; 2]) {
    out.extend([[a, b, d], [a, d, c]]);
}

pub(super) fn add(pilot: usize, unit: usize, mesh: &[Tri]) -> Vec<Tri> {
    let mut out = vec![];
    let mm = |a: f64, b: f64| [a, b][pilot];
    // Symmetric sections use half width, world height and depth.
    let rib = |x: f64, y: f64, z: f64| [[-x, y, z], [x, y, z]];
    let mut strip = |axis, dir, sections: &[[V; 2]]| {
        let mut last = anchor(mesh, axis, dir);
        for &row in sections {
            join(&mut out, last, row);
            last = row;
        }
    };
    match unit {
        2 => {
            let y = mm(1318., 1227.);
            let z = mm(282., 328.);
            let center = rib(154., y + 70., z);
            strip(
                2,
                1.,
                &[
                    center,
                    rib(mm(179., 159.), y + 144., z - 4.),
                    rib(105., y + 180., z - 12.),
                ],
            );
            let bottom = rib(141., y + 2., z - 5.);
            join(&mut out, center, bottom);
        }
        3 => {
            let y = mm(1510., 1383.);
            strip(2, 1., &[rib(86., y - 48., 176.), rib(105., y + 24., 185.)]);
        }
        4 => {
            let y = mm(1846., 1737.);
            strip(
                1,
                1.,
                &[
                    rib(99., y, 211.),
                    rib(133., y + 9., 129.),
                    rib(128., y + 4., 36.),
                    rib(86., y - 10., -32.),
                ],
            );
        }
        0 | 1 => {
            let pelvis = unit == 0;
            let y = if pelvis {
                mm(843., 748.)
            } else {
                mm(1017., 903.)
            };
            let back = if pelvis { -135. } else { -190. };
            let r = if pelvis {
                mm(184., 134.)
            } else {
                mm(176., 169.)
            };
            let bottom = rib(r, y + if pelvis { mm(18., 53.) } else { 18. }, back);
            let top = rib(r - 10., y + if pelvis { 138. } else { 116. }, back);
            strip(2, -1., &[bottom, top]);
            // Keep the pelvis sides open for the passing hands.
            if pelvis {
                return out;
            }
            for k in 0..2 {
                let s = if k == 0 { -1. } else { 1. };
                join(
                    &mut out,
                    [bottom[k], top[k]],
                    [[s * (r + 7.), y + 22., -76.], [s * r, top[k][1] - 5., -64.]],
                );
            }
        }
        9 | 15 => {
            let side = if unit < 11 { 1. } else { -1. };
            let row = |x: f64, r: f64, y: f64, z: f64| [[side * x - r, y, z], [side * x + r, y, z]];
            let y = mm(1110., 1010.);
            strip(
                2,
                -1.,
                &[
                    row(mm(348., 309.), 80., y - 55., -112.),
                    row(mm(297., 266.), 68., y + 57., -66.),
                ],
            );
        }
        _ => {}
    }
    out
}
