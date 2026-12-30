//! Fixed standing-frame tailoring of the twelve limb units. Front and
//! rear start as physical cuts in the original child frame. Apply the
//! same transform to a fragment whether alone or part of a locked unit.

/// Dimensions in world millimetres. The two signs of X use mirrored
/// translations. The Y bands leave room at the knee, ankle, elbow and
/// wrist for independent insertion along Z. The depth slopes follow the
/// angled limbs and give the boot a longer toe than cuff.
pub(super) fn mount(pilot: usize, unit: usize, front: bool, mesh: &mut [crate::Tri]) {
    let (width, out, y0, y1, height, z0, depth, front_z, back_z, front_slope, back_slope) =
        match unit {
            5 | 11 => [
                (
                    0.88, 12., 775., 686., 0.55, 38., 0.45, 160., -30., 0.0, -0.16,
                ),
                (
                    0.87, 22., 686., 593., 0.53, 55., 0.45, 170., -24., 0.0, -0.16,
                ),
            ],
            6 | 12 => [
                (0.95, 8., 350., 350., 0.64, 47., 0.48, 104., -33., 0.20, 0.0),
                (0.95, 7., 304., 312., 0.59, 61., 0.48, 115., -22., 0.25, 0.0),
            ],
            7 | 13 => [
                (1., 0., 73., 78., 0.90, 83., 0.42, 178., -60., -0.65, 0.0),
                (1., 0., 74., 78., 0.88, 103., 0.42, 165., -24., -0.65, 0.0),
            ],
            8 | 14 => [
                (
                    0.85, 62., 1368., 1375., 0.95, 8., 0.60, 102., -63., 0.0, 0.0,
                ),
                (
                    0.80, 87., 1262., 1265., 0.93, 21., 0.60, 96., -49., 0.0, 0.0,
                ),
            ],
            9 | 15 => [
                (
                    0.90, 38., 1076., 1059., 0.68, 22., 0.53, 76., -36., -0.19, -0.2,
                ),
                (
                    0.90, 38., 1003., 980., 0.67, 24., 0.53, 70., -33., -0.2, -0.2,
                ),
            ],
            10 | 16 => [
                (1., -9., 855., 827., 0.94, 55., 0.42, 140., 3., 0.0, 0.0),
                (1., -9., 809., 777., 0.87, 55., 0.42, 138., 4., 0.0, 0.0),
            ],
            _ => unreachable!("not a limb unit"),
        }[pilot];
    // Keep the upper anterior rim clear of the spine during deep flexion.
    let depth = if front && matches!(unit, 5 | 11) {
        [0.10, 0.20][pilot]
    } else {
        depth
    };
    let sign = if unit < 11 { 1. } else { -1. };
    let (z, slope) = if front {
        (front_z, front_slope)
    } else {
        (back_z, back_slope)
    };
    for p in mesh.iter_mut().flatten() {
        p[0] = width * p[0] + out * sign;
        p[1] = y1 + height * (p[1] - y0);
        p[2] = z + slope * (p[1] - y1) + depth * (p[2] - z0);
    }
}

/// Fixed adjustment to the standing mounts, also used during installation.
/// The rear leg panels leave a flexion gap at the knee. Scale around each
/// panel centre and mirror the lateral shift across the sagittal plane.
pub(super) fn tailor(pilot: usize, unit: usize, front: bool, mesh: &mut [crate::Tri]) {
    let sign = if unit < 11 { 1. } else { -1. };
    if matches!(unit, 5..=7 | 11..=13) {
        // Front thigh, shin and boot, then the same order for the rear.
        // Translations are in mm and all three scale factors are positive.
        let [width, out, height, lift, depth, stand_off]: [f64; 6] = [
            [
                [0.7, 10.0, 0.69, -20.0, 0.85, 5.0],
                [0.75, 12.0, 0.8, 8.0, 0.9, 8.0],
                [0.74, 21.0, 0.76, -12.0, 0.79, 12.0],
                [0.64, -7.0, 0.38, 72.0, 0.6, -30.0],
                [0.64, 25.0, 0.3, -88.0, 0.6, -1.0],
                [0.68, 20.0, 0.74, -11.0, 0.76, -15.0],
            ],
            [
                [0.69, 10.0, 0.68, -20.0, 0.83, 4.0],
                [0.73, 12.0, 0.75, 12.0, 0.86, 12.0],
                [0.71, 23.0, 0.74, -12.0, 0.75, 15.0],
                [0.58, -18.0, 0.25, 78.0, 0.43, -20.0],
                [0.58, 15.0, 0.25, -79.0, 0.26, 8.0],
                [0.68, 20.0, 0.74, -11.0, 0.76, -15.0],
            ],
        ][pilot][(unit - 5) % 6 + 3 * usize::from(!front)];
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for v in mesh.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        let [cx, cy, cz] = [0, 1, 2].map(|k| 0.5 * (lo[k] + hi[k]));
        for p in mesh.iter_mut().flatten() {
            let dy = p[1] - cy;
            p[0] += sign * out + (width - 1.) * (p[0] - cx);
            p[1] += lift + (height - 1.) * dy;
            p[2] += stand_off + (depth - 1.) * (p[2] - cz);
        }
    } else {
        for p in mesh.iter_mut().flatten() {
            arm_clearance(pilot, unit, front, p);
        }
    }
}

fn arm_clearance(pilot: usize, unit: usize, front: bool, p: &mut crate::V) {
    let sign = if unit < 11 { 1. } else { -1. };
    match unit {
        8 | 14 => {
            // Cut back the front elbow rim where the flexed forearm passes.
            // Follow the tilted upper arm, with the shoulder cap clear of skin.
            let (top, bottom, anterior, posterior) =
                [(1566., 1185., 102., -63.), (1444., 1087., 96., -49.)][pilot];
            let lift = if front { 95. } else { 15. };
            let delta = lift * (top - p[1]) / (top - bottom);
            p[0] += sign * (40. - 0.38 * delta);
            p[1] += delta;
            let seam = if front { anterior } else { posterior };
            p[2] = seam + 0.70 * (p[2] - seam) + if front { 9. } else { -9. };
        }
        9 | 15 => {
            // Shorten at the elbow along the standing forearm, keeping the cuff.
            let (top, bottom) = [(1176., 942.), (1075., 885.)][pilot];
            let delta = 65. * (p[1] - bottom) / (top - bottom);
            p[0] += sign * 0.23 * delta;
            p[1] -= delta;
            p[2] += 0.20 * delta;
        }
        10 | 16 => {
            // Leave room for hip and thigh swing.
            p[0] += sign * 44.;
            p[2] += if front { 7. } else { -7. };
        }
        _ => unreachable!("not an arm unit"),
    }
}
