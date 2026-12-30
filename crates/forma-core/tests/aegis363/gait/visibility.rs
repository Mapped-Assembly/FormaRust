//! Sample projected skin exposure at one recorded pose. The six directions
//! count rays, not surface area. Continuous clearance is verified separately.
use super::{
    coverage::{INNER, OUTER},
    fit::Mesh,
};
use crate::Tri;
use serde_json::{json, Value};

const PITCH: f64 = 8.;
const SKIN: usize = 17;

/// A fixed world lattice, cropped to the skin's projected bounding box.
/// Each line serves both viewing directions with one triangle traversal.
struct Grid {
    axes: [usize; 3],
    origin: [f64; 2],
    size: [usize; 2],
}

impl Grid {
    fn depths<'a>(&self, faces: impl Iterator<Item = &'a Tri>) -> Vec<[f64; 2]> {
        let [x, y, z] = self.axes;
        let [width, height] = self.size;
        let mut out = vec![[f64::NEG_INFINITY; 2]; width * height];
        for &[a, b, c] in faces {
            let dx = b[x] - a[x];
            let dy = b[y] - a[y];
            let ex = c[x] - a[x];
            let ey = c[y] - a[y];
            let det = dx * ey - dy * ex;
            if det.abs() < 1e-12 {
                continue; // Edge-on faces have no projected area.
            }
            let range = |k: usize, axis: usize| {
                let min = (a[k].min(b[k]).min(c[k]) - self.origin[axis]) / PITCH;
                let max = (a[k].max(b[k]).max(c[k]) - self.origin[axis]) / PITCH;
                min.ceil().max(0.) as usize
                    ..((max.floor() + 1.).max(0.) as usize).min(self.size[axis])
            };
            let columns = range(x, 0);
            for row in range(y, 1) {
                let q = self.origin[1] + row as f64 * PITCH - a[y];
                for col in columns.clone() {
                    let p = self.origin[0] + col as f64 * PITCH - a[x];
                    let u = (p * ey - q * ex) / det;
                    let v = (q * dx - p * dy) / det;
                    if u >= 0. && v >= 0. && u + v <= 1. {
                        let depth = a[z] + u * (b[z] - a[z]) + v * (c[z] - a[z]);
                        let hit = &mut out[row * width + col];
                        hit[0] = hit[0].max(depth);
                        hit[1] = hit[1].max(-depth);
                    }
                }
            }
        }
        out
    }
}

/// At the eye plane the distance to *every* skin triangle exceeds OUTER.
/// On the same ray, half an inner radius in front of the skin hit, the
/// distance to that hit is below INNER. The distance to the triangle union
/// is continuous and 1-Lipschitz, so the ray crosses both boundaries, even
/// when a different triangle is nearest in a fold.
fn crosses_layer(eye: f64, skin_limit: f64, hit: f64) -> bool {
    let near = hit + INNER * 0.5;
    eye - skin_limit > OUTER && eye > near && near > hit && near - hit < INNER && INNER < OUTER
}

/// Count center-surface armor hits in front of the first skin hit. Ignoring
/// shell thickness avoids crediting extra coverage along the cut edges.
/// Use the same skin lattice for #385, #386 and the extended panels.
/// A new face can occlude a previous face, but must never uncover a ray.
pub(super) fn measure(initial: &Mesh, bare: &Mesh, guarded: &Mesh) -> Value {
    let skin = &bare[SKIN];
    assert!(!skin.is_empty() && skin == &guarded[SKIN]);
    assert_eq!(&initial[SKIN], skin);
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for point in skin.iter().flatten() {
        for k in 0..3 {
            assert!(point[k].is_finite());
            lo[k] = lo[k].min(point[k]);
            hi[k] = hi[k].max(point[k]);
        }
    }
    let mut views = json!({});
    for ([x, y, z], names) in [
        ([0, 1, 2], ["front", "back"]),
        ([2, 1, 0], ["+x", "-x"]),
        ([0, 2, 1], ["top", "bottom"]),
    ] {
        let grid = Grid {
            axes: [x, y, z],
            origin: [x, y].map(|k| ((lo[k] / PITCH).floor() + 0.5) * PITCH),
            size: [x, y].map(|k| ((hi[k] / PITCH).floor() - (lo[k] / PITCH).floor()) as usize + 1),
        };
        let body = grid.depths(skin.iter());
        let first = grid.depths(initial[..SKIN].iter().flatten());
        let before = grid.depths(bare[..SKIN].iter().flatten());
        let after = grid.depths(guarded[..SKIN].iter().flatten());
        for (side, name) in names.into_iter().enumerate() {
            let limit = [hi[z], -lo[z]][side];
            let eye = limit + OUTER + PITCH;
            let (mut samples, mut old, mut new, mut backed) = (0, 0, 0, 0);
            let mut original = 0;
            for (i, s) in body.iter().enumerate() {
                let hit = s[side];
                if !hit.is_finite() {
                    continue;
                }
                samples += 1;
                let [a, b, c] = [first[i][side], before[i][side], after[i][side]];
                assert!(a <= b && b <= c, "a previous plate disappeared in {name}");
                original += usize::from(a > hit);
                old += usize::from(b > hit);
                if c > hit {
                    new += 1;
                } else if crosses_layer(eye, limit, hit) {
                    backed += 1;
                }
            }
            views[name] = json!({
                "samples":samples, "initial_rigid":original, "before_rigid":old, "after_rigid":new,
                "before_exposed":samples-old, "after_exposed":samples-new,
                "backed":backed, "uncovered":samples-new-backed
            });
        }
    }
    json!({"pitch_mm":PITCH,"views":views})
}

#[test]
fn front_and_back_use_the_nearest_skin_and_ignore_internal_plates() {
    // Six samples per side. The two triangles share an edge and the two
    // skin sheets bracket an internal plate invisible from both sides.
    let rectangle = |width, z| {
        let [a, b, c, d] = [[0., 0., z], [width, 0., z], [width, 16., z], [0., 16., z]];
        [[a, b, c], [c, a, d]]
    };
    let mut bare: Mesh = std::array::from_fn(|_| Vec::new());
    bare[SKIN].extend(rectangle(24., -10.));
    bare[SKIN].extend(rectangle(24., 10.));
    bare[0].extend(rectangle(24., 0.));
    bare[1].extend(rectangle(8., 20.));
    let mut guarded = bare.clone();
    guarded[1] = rectangle(16., 20.).to_vec();
    let views = &measure(&bare, &bare, &guarded)["views"];
    assert_eq!(
        views["front"],
        json!({"samples":6,"initial_rigid":2,"before_rigid":2,"after_rigid":4,
        "before_exposed":4,"after_exposed":2,"backed":2,"uncovered":0})
    );
    assert_eq!(views["back"]["after_exposed"], 6);
    assert_eq!(views["back"]["backed"], 6);
    assert_eq!(views["+x"]["samples"], 0);
    assert!(!crosses_layer(10. + INNER, 10., 10.));
}

#[test]
#[should_panic(expected = "a previous plate disappeared in front")]
fn shifting_a_guard_cannot_trade_one_set_of_skin_hits_for_another() {
    // Either guard intercepts one ray. Counting only hits per view would
    // miss the hole left at x = 4 when the plate moves to x = 12.
    let face = |x, z| [[x, 0., z], [x + 11., 0., z], [x, 11., z]];
    let mut prior: Mesh = std::array::from_fn(|_| Vec::new());
    prior[SKIN].extend([face(0., 0.), face(8., 0.)]);
    prior[0].push(face(0., 20.));
    let mut shifted = prior.clone();
    shifted[0][0] = face(8., 20.);
    measure(&prior, &prior, &shifted);
}
