//! Rigid side returns belong to the front panels, including during
//! insertion. Each one folds back toward its mate in the standing frame.
//! The hip, collar and thighs rely on the continuous flexible layer at
//! their margins to preserve clearance during deep flexion.
use crate::{Tri, V};
pub(super) fn add(pilot: usize, unit: usize, mesh: &[Tri]) -> Vec<Tri> {
    let k = if unit >= 11 { unit - 6 } else { unit };
    // Standing mm per pilot. The section profile gives lower and upper Y,
    // leading and trailing Z, and lateral flare beyond the mounted edge.
    let [low, high, nose, end, flare]: [f64; 5] = match k {
        1 => [
            [1240., 1288., 215., 176., 12.],
            [1128., 1180., 215., 184., 9.],
        ][pilot],
        2 => [
            [1318., 1460., 219., 144., 33.],
            [1227., 1370., 270., 202., 43.],
        ][pilot],
        4 => [
            [1620., 1790., 211., -28., 5.],
            [1524., 1670., 210., -28., 5.],
        ][pilot],
        6 => [[214., 392., 149., -22., 17.], [213., 335., 165., -16., 17.]][pilot],
        7 => [[10., 113., 235., -22., 9.], [10., 113., 225., -22., 9.]][pilot],
        8 => [
            [1365., 1515., 145., -49., 11.],
            [1250., 1400., 135., -40., 11.],
        ][pilot],
        9 => [[965., 1050., 90., 4., 9.], [903., 956., 88., 5., 9.]][pilot],
        10 => [[750., 894., 160., 13., 12.], [712., 850., 155., 12., 12.]][pilot],
        _ => return vec![],
    };
    let mut out = vec![];
    for sign in [1., -1.] {
        if k > 4 && (unit < 11) != (sign > 0.) {
            continue;
        }
        // Pick an outboard supporting edge of the XY convex hull. Extrude
        // that edge laterally before folding in Z to clear the source relief.
        let center = *mesh
            .iter()
            .flatten()
            .max_by(|a, b| (sign * a[0]).total_cmp(&(sign * b[0])))
            .unwrap();
        let x = sign * center[0] + flare;
        let edge = |side: f64| {
            let slope = |p: &V| sign * (center[0] - p[0]) / (side * (p[1] - center[1]));
            mesh.iter()
                .flatten()
                .filter(|p| side * (p[1] - center[1]) > 1e-5)
                .min_by(|a, b| slope(a).total_cmp(&slope(b)))
                .copied()
        };
        let (bottom, top) = (edge(-1.), edge(1.));
        let mut prev =
            if top.map_or(0., |p| p[1] - center[1]) > bottom.map_or(0., |p| center[1] - p[1]) {
                [center, top.expect("upper rim")]
            } else {
                [bottom.expect("lower rim"), center]
            };
        let rim = prev.map(|[_, y, z]| [sign * (x - 4.), y, z]);
        out.extend([[prev[0], rim[0], rim[1]], [prev[0], rim[1], prev[1]]]);
        prev = rim;
        for (w, bottom, top, z) in [
            (x, low, high, nose),
            (x + 5., low + 5., high - 6., 0.5 * (nose + end)),
            (x - 3., low + 15., high - 22., end),
        ] {
            let next = [[sign * w, bottom, z], [sign * w, top, z]];
            out.extend([[prev[0], next[0], next[1]], [prev[0], next[1], prev[1]]]);
            prev = next;
        }
    }
    out
}
