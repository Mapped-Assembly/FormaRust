//! Issue #363. Independent continuous oracle for one rigid box and a spanning plate.
//! Distances in mm. Only this prescribed rotation has the monotonicity proof below.

use std::f64::consts::FRAC_PI_6;

const LENGTH: f64 = 300.0;
const HALF_WIDTH: f64 = 20.0;
const NEAR_X: f64 = 295.0;
pub const REQUIRED_MM: f64 = 2.0;

type Point = [f64; 3];

pub(super) fn box_mesh([x, y, z]: Point, [a, b, c]: Point) -> [[Point; 3]; 12] {
    let v = [
        [x, y, z],
        [a, y, z],
        [a, b, z],
        [x, b, z],
        [x, y, c],
        [a, y, c],
        [a, b, c],
        [x, b, c],
    ];
    [
        [0, 3, 2],
        [0, 2, 1],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [3, 7, 6],
        [3, 6, 2],
        [0, 4, 7],
        [0, 7, 3],
        [1, 2, 6],
        [1, 6, 5],
    ]
    .map(|face| face.map(|i| v[i]))
}

/// The plate covers the entire YZ projection throughout (|y| <= 170, |z| <= 15).
/// The X support gap is therefore exact in separation. Negative values measure
/// overlap along X. This shortcut is specific to the dimensions of this control.
pub fn gap_mm(u: f64, shift_mm: f64) -> f64 {
    assert!((0.0..=1.0).contains(&u));
    let arm = box_mesh([0., -HALF_WIDTH, -15.], [LENGTH, HALF_WIDTH, 15.]);
    let plate = box_mesh([NEAR_X, -200., -40.], [305., 200., 40.]);
    let (s, c) = (-30. + 60. * u).to_radians().sin_cos();
    let tip = arm
        .iter()
        .flatten()
        .map(|[x, y, _]| c * x - s * y)
        .fold(f64::NEG_INFINITY, f64::max);
    let face = plate
        .iter()
        .flatten()
        .map(|p| p[0] + shift_mm)
        .fold(f64::INFINITY, f64::min);
    face - tip
}

#[derive(Debug)]
pub struct Sweep {
    /// Diagnostic samples at u = 0, 1/2, 1.
    pub gaps_mm: [f64; 3],
    pub minimum_mm: f64,
    pub first_minimum_u: f64,
    pub first_limit_u: Option<f64>,
    /// [safe side, violating side] of the first clearance boundary.
    pub bracket: Option<[f64; 2]>,
    pub accepted_u: f64,
}

/// Evaluate a single request from u=0 to u=1 with a fixed outward plate offset.
pub fn evaluate(shift_mm: f64) -> Sweep {
    assert!(shift_mm.is_finite() && shift_mm >= 0.0);
    let gaps_mm = [0., 0.5, 1.].map(|u| gap_mm(u, shift_mm));

    // Continuous X support = R cos(|theta| - phi). The two maxima occur at
    // +/-phi. Support increases strictly from -30 degrees to -phi.
    let radius = LENGTH.hypot(HALF_WIDTH);
    let phi = HALF_WIDTH.atan2(LENGTH);
    let first_minimum_u = 0.5 - phi / (2. * FRAC_PI_6);
    let face = NEAR_X + shift_mm;
    let minimum_mm = face - radius;
    let mut result = Sweep {
        gaps_mm,
        minimum_mm,
        first_minimum_u,
        first_limit_u: None,
        bracket: None,
        accepted_u: 1.,
    };
    if minimum_mm >= REQUIRED_MM {
        return result;
    }

    // Independently bracket on transformed triangles over the first approach.
    // The nearest minimum bounds the search even when the midpoint is clear.
    let (mut safe, mut violating) = (0., first_minimum_u);
    for _ in 0..20 {
        let mid = (safe + violating) / 2.;
        if gap_mm(mid, shift_mm) >= REQUIRED_MM {
            safe = mid;
        } else {
            violating = mid;
        }
    }
    let root = 0.5 - (phi + ((face - REQUIRED_MM) / radius).acos()) / (2. * FRAC_PI_6);
    assert!(safe <= root && root <= violating);
    result.first_limit_u = Some(root);
    result.bracket = Some([safe, violating]);
    result.accepted_u = safe;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_endpoints_miss_the_crossing() {
        let sweep = evaluate(0.);
        let [start, middle, end] = sweep.gaps_mm;
        let endpoint_only_accepts = start >= REQUIRED_MM && end >= REQUIRED_MM;
        assert!(endpoint_only_accepts && sweep.accepted_u < 1.);
        for gap in [start, end] {
            assert!((gap - 25.192379).abs() < 1e-6);
        }
        assert!((middle + 5.).abs() < 1e-10);
        assert!((sweep.minimum_mm + 5.665928).abs() < 1e-6);
        assert!(sweep.minimum_mm < middle);
    }

    #[test]
    fn even_adding_a_midpoint_sample_can_miss_the_limit() {
        let sweep = evaluate(7.5);
        assert!(sweep.gaps_mm.iter().all(|&gap| gap >= REQUIRED_MM));
        assert!(sweep.minimum_mm < REQUIRED_MM);
        assert!(sweep.accepted_u < sweep.first_minimum_u);
        assert!(gap_mm(sweep.first_minimum_u, 7.5) < REQUIRED_MM);
    }

    #[test]
    fn first_limit_brackets_the_reference_and_stops_on_the_safe_side() {
        let expected = 0.2203326066435;
        let sweep = evaluate(0.);
        let [lo, hi] = sweep.bracket.unwrap();
        assert!((sweep.first_limit_u.unwrap() - expected).abs() < 1e-12);
        assert!(lo <= expected && expected <= hi && hi - lo <= 1e-5);
        assert!(gap_mm(lo, 0.) >= REQUIRED_MM && gap_mm(hi, 0.) < REQUIRED_MM);
        assert_eq!(sweep.accepted_u, lo);
    }

    #[test]
    fn shifted_plate_allows_the_entire_sweep() {
        let shifted = evaluate(15.);
        assert_eq!(shifted.accepted_u, 1.);
        assert!(shifted.bracket.is_none() && shifted.first_limit_u.is_none());
        assert!((shifted.minimum_mm - 9.334072).abs() < 1e-6);
        for offset in [0., 15.] {
            let sweep = evaluate(offset);
            for u in [sweep.first_minimum_u, 1. - sweep.first_minimum_u] {
                assert!((gap_mm(u, offset) - sweep.minimum_mm).abs() < 1e-10);
            }
        }
    }
}
