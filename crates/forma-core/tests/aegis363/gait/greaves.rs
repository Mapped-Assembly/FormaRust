//! Extra folds on the front halves in standing millimetres. The thigh
//! cheeks taper away from the knee. A medial shin guard and an inner
//! boot guard complement the outer plates. The instep ends below the ankle.
use crate::Tri;

pub(super) fn add(pilot: usize, unit: usize, mesh: &[Tri]) -> Vec<Tri> {
    let sign = if unit < 11 { 1. } else { -1. };
    let mut out = vec![];
    // Three sections per fold, each defined by two XY endpoints and a
    // common depth. Mirror the X coordinates for the opposite leg.
    let mut fold = |axis: usize, side: f64, profile: [[[f64; 5]; 3]; 2]| {
        // Attach at two supporting vertices of the projected hull. The
        // first 4 mm of the flange clear the edge of the source plate.
        let mut prev = super::returns::support(mesh, axis, side);
        if axis == 1 && sign < 0. {
            prev.reverse()
        }
        let mut rim = prev;
        for p in &mut rim {
            p[axis] += side * 4.;
        }
        for next in std::iter::once(rim).chain(
            profile[pilot]
                .iter()
                .map(|&[x0, y0, x1, y1, z]| [[sign * x0, y0, z], [sign * x1, y1, z]]),
        ) {
            out.extend([[prev[0], next[0], next[1]], [prev[0], next[1], prev[1]]]);
            prev = next;
        }
    };
    match unit {
        5 | 11 => {
            fold(
                0,
                sign,
                [
                    [
                        [226., 563., 222., 718., 164.],
                        [229., 578., 218., 717., 70.],
                        [232., 620., 216., 723., -17.],
                    ],
                    [
                        [220., 481., 214., 612., 174.],
                        [221., 506., 214., 614., 78.],
                        [226., 552., 216., 625., -10.],
                    ],
                ],
            );
            fold(
                0,
                -sign,
                [
                    [
                        [62., 546., 64., 692., 166.],
                        [48., 575., 42., 682., 97.],
                        [47., 616., 36., 676., 30.],
                    ],
                    [
                        [54., 488., 55., 610., 176.],
                        [42., 518., 38., 592., 108.],
                        [41., 562., 33., 586., 52.],
                    ],
                ],
            );
        }
        6 | 12 => {
            fold(
                0,
                -sign,
                [
                    [
                        [95., 190., 91., 455., 112.],
                        [99., 198., 91., 444., 38.],
                        [110., 205., 97., 400., -21.],
                    ],
                    [
                        [76., 196., 70., 407., 124.],
                        [76., 198., 63., 402., 60.],
                        [84., 206., 66., 364., 8.],
                    ],
                ],
            );
        }
        7 | 13 => {
            fold(
                0,
                -sign,
                [
                    [
                        [151., 9., 148., 117., 232.],
                        [146., 10., 145., 119., 114.],
                        [152., 14., 148., 98., -22.],
                    ],
                    [
                        [129., 9., 126., 110., 218.],
                        [127., 10., 126., 112., 101.],
                        [130., 14., 125., 108., -16.],
                    ],
                ],
            );
            fold(
                1,
                1.,
                [
                    [
                        [163., 135., 286., 135., 155.],
                        [164., 130., 284., 130., 132.],
                        [169., 114., 275., 114., 98.],
                    ],
                    [
                        [137., 135., 257., 135., 147.],
                        [138., 126., 258., 126., 129.],
                        [141., 115., 246., 115., 112.],
                    ],
                ],
            );
        }
        _ => {}
    }
    out
}
