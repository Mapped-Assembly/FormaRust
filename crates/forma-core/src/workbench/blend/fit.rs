//! Shared degree-six interpolation for non-polynomial contact loci.
//! Every strip interpolates both endpoints and uses identical span cuts
//! on both sides of a contact. Test the gaps between interpolation nodes.
use super::*;
const INV: [[f64; 7]; 4] = [
    [1., 0., 0., 0., 0., 0., 0.],
    [-29. / 20., 6., -7.5, 20. / 3., -3.75, 1.2, -1. / 6.],
    [
        227. / 150.,
        -222. / 25.,
        20.1,
        -308. / 15.,
        12.3,
        -102. / 25.,
        0.58,
    ],
    [-1.135, 7.56, -20.925, 30., -20.925, 7.56, -1.135],
];
pub(super) fn interpolate(data: [Pole; 7]) -> R<Rail> {
    // Preserve a collapsed fan edge exactly. Summing the alternating
    // coefficients below can turn a single apex into a tiny loop.
    let first = data[0];
    if first[3] >= 1e-5 && first.iter().all(|x| x.is_finite()) && data == [first; 7] {
        return Ok(data.to_vec());
    }
    // Inverse of the Bernstein collocation matrix at i/6, mirrored
    // about the middle row. Interpolate rational poles homogeneously.
    let mut rail = vec![];
    for i in 0..7 {
        let mut p = [0.; 4];
        for (j, q) in data.iter().enumerate() {
            let t = if i <= 3 { INV[i][j] } else { INV[6 - i][6 - j] };
            for k in 0..3 {
                p[k] += t * q[k] * q[3]
            }
            p[3] += t * q[3];
        }
        if !p.iter().all(|x| x.is_finite()) || p[3] < 1e-5 {
            return Err("Invalid contact fit".into());
        }
        rail.push(pole(mul(xyz(p), 1. / p[3]), p[3]))
    }
    Ok(rail)
}
pub(super) type Section = Vec<(Rail, P)>;
pub(super) fn strip(shell: &mut Shell, rows: &[Section]) -> R<f64> {
    strip_with_roofs(shell, rows, 0)
}

// Roof::link samples polynomial sections with unit weights. Restore
// their exact weights only after fitting in both directions, before the
// residual check and extraction of shared boundary rails. A tiny weight
// variation near a collapsed edge can distort STEP trim reconstruction.
// The remaining strips include rational fillets and keep their weights.
pub(super) fn strip_with_roofs(shell: &mut Shell, rows: &[Section], roofs: usize) -> R<f64> {
    let mut gap: f64 = 0.;
    for (i, (rail, n)) in rows[6].iter().enumerate() {
        let mut net = vec![vec![]; 7];
        for j in 0..rail.len() {
            let mut controls = interpolate(std::array::from_fn(|k| rows[2 * k][i].0[j]))?;
            if i < roofs {
                for p in &mut controls {
                    p[3] = 1.;
                }
            }
            for (row, p) in net.iter_mut().zip(&controls) {
                row.push(*p)
            }
            for k in (1..12).step_by(2) {
                let expected = rows[k][i].0[j];
                let q = eval(&controls, k as f64 / 12.);
                gap = gap.max(norm(sub(xyz(q), xyz(expected))));
                gap = gap.max(
                    (q[3] - expected[3]).abs() * norm(sub(xyz(expected), xyz(rows[k][i].0[0]))),
                );
            }
        }
        shell.patch(net, *n)
    }
    Ok(gap)
}
pub(super) fn eval(edge: &Rail, t: f64) -> Pole {
    let mut p = [[0.; 4]; 7];
    for (v, &[x, y, z, w]) in p.iter_mut().zip(edge) {
        *v = [x * w, y * w, z * w, w]
    }
    for n in (1..edge.len()).rev() {
        for j in 0..n {
            p[j] = std::array::from_fn(|k| (1. - t) * p[j][k] + t * p[j + 1][k])
        }
    }
    pole(mul(xyz(p[0]), 1. / p[0][3]), p[0][3])
}
