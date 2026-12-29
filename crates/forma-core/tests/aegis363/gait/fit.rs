//! A second, fixed cut of the installed suit. No change to pilot
//! geometry, commands, skin weights or the original crossing fixtures.
use super::sequence::Bones;
use crate::{geometry::area, half, pose::PARENTS, sub, Rig, Tri, V};
use std::array::from_fn;

pub(super) type Mesh = [Vec<Tri>; 18];

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(v: V) -> f64 {
    dot(v, v).sqrt()
}
pub(super) fn scaled(p: V, k: f64) -> V {
    p.map(|x| x * k)
}

pub(super) struct Fit<'a> {
    pub rig: &'a Rig,
    pub armor: [Vec<Tri>; 17],
    pub skin: Vec<[usize; 3]>,
    radii: [f64; 17],
    influences: [f64; 17],
}

impl<'a> Fit<'a> {
    pub fn new(rig: &'a Rig, pilot: usize) -> Self {
        let mm = 100. * rig.scale;
        let mut armor: [Vec<Tri>; 17] = from_fn(|_| Vec::new());
        let mut source_faces = 0;
        for s in &rig.surfaces {
            let k = s.unit;
            for &face in &s.raw {
                source_faces += 1;
                if k == 2 || k == 3 {
                    // Remount the two physical plates independently, retaining
                    // every fragment once. Distance from the source split along
                    // local +Z (unchanged by these streams' child transforms).
                    let [a, b, c, d] = s.split;
                    assert!(c > 0.);
                    let mut covered = 0.;
                    for front in [true, false] {
                        for piece in half(face, s.split, front) {
                            covered += area(piece);
                            let local = s.bone_local(piece);
                            armor[k].push(from_fn(|v| {
                                let [x, y, _] = local[v];
                                let [u, v, w] = piece[v];
                                let depth = (a * u + b * v + c * w + d) / c;
                                if k == 2 {
                                    // Preserve more coverage on the back, outside
                                    // the forward reach of the crouching pilot.
                                    let (width, seam) = if front {
                                        ([0.60, 0.52][pilot], 195.)
                                    } else {
                                        ([0.90, 0.72][pilot], -145.)
                                    };
                                    [x * width, y, seam / mm + 0.35 * depth]
                                } else {
                                    let seam = if front {
                                        112. / mm - 0.25 * y
                                    } else {
                                        -100. / mm + 0.60 * y
                                    };
                                    [x, y, seam + 0.4 * depth]
                                }
                            }));
                        }
                    }
                    assert!((area(face) - covered).abs() < 1e-10);
                } else {
                    armor[k].push(s.bone_local(face).map(|p| match k {
                        1 => [p[0] * [1., 0.85][pilot], p[1], p[2]],
                        8 | 14 => {
                            // Keep axial reach and tailor only the radial cut.
                            let axis = sub(rig.joints[k + 1], rig.joints[k]);
                            let along = dot(axis, p) / dot(axis, axis);
                            let radial = 0.80;
                            from_fn(|i| radial * p[i] + (1. - radial) * along * axis[i])
                        }
                        _ => p,
                    }));
                }
            }
        }
        assert_eq!(source_faces, 17528);
        assert!(armor.iter().all(|group| !group.is_empty()));
        let radii = from_fn(|k| {
            armor[k]
                .iter()
                .flatten()
                .map(|&p| norm(p))
                .fold(0., f64::max)
        });
        let skin: Vec<_> = rig.arm_skin().map(|(_, face)| face).collect();
        assert_eq!(skin.len(), 9892);
        let mut influences = [0_f64; 17];
        for &i in skin.iter().flatten() {
            let mut total = 0.;
            for k in 4 * i..4 * i + 4 {
                let w = rig.skin.weights[k];
                assert!(w >= 0.);
                total += w;
                if w > 0. {
                    let j = rig.skin.bones[k] as usize;
                    influences[j] = influences[j].max(norm(sub(rig.skin.points[i], rig.joints[j])));
                }
            }
            assert!((total - 1.).abs() < 1e-6);
        }
        Self {
            rig,
            armor,
            skin,
            radii,
            influences,
        }
    }

    pub fn world(&self, bones: &Bones) -> Mesh {
        let mut groups: Mesh = from_fn(|_| Vec::new());
        for (k, group) in self.armor.iter().enumerate() {
            groups[k] = group
                .iter()
                .map(|t| t.map(|p| scaled(bones[k].point(p), 100.)))
                .collect();
        }
        let v: Vec<_> = (0..self.rig.skin.points.len())
            .map(|i| scaled(self.rig.vertex(bones, i), 100.))
            .collect();
        groups[17] = self.skin.iter().map(|t| t.map(|i| v[i])).collect();
        groups
    }

    /// SLERP rotates a vector r with ||p''|| <= ||r|| angle² on [0,1].
    /// Linear interpolation error is bounded by max ||p''|| / 8. Sum the
    /// rotated offsets from the linearly moving pelvis, then enclose all
    /// nonnegative LBS combinations (including the source weight tolerance).
    pub fn bounds(&self, a: &Bones, b: &Bones) -> [f64; 18] {
        let mut offset = [0.; 17];
        let factor: [f64; 17] =
            from_fn(|k| 100. * self.rig.scale * a[k].angle_bound(b[k]).powi(2) / 8.);
        let mut error = [0_f64; 18];
        let j = &self.rig.joints;
        for k in 0..17 {
            if k > 0 {
                let p = PARENTS[k] as usize;
                offset[k] = offset[p] + factor[p] * norm(sub(j[k], j[p]));
            }
            error[k] = offset[k] + factor[k] * self.radii[k];
            if self.influences[k] > 0. {
                error[17] = error[17].max((offset[k] + factor[k] * self.influences[k]) * 1.000001);
            }
        }
        error.map(|x| x + 1e-7)
    }
}
