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
