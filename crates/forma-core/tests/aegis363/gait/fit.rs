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

/// Fixed bone-local mounts. Offsets are in millimetres, scales are
/// dimensionless, and depth is measured from the *source* child split.
/// No parameter varies with pose, gait, assembly order or obstruction.
fn mount(unit: usize, pilot: usize, front: bool, [x, y, depth]: V, mm: f64, previous: bool) -> V {
    let spine = [1., 0.85][pilot];
    let chest = if front {
        [0.60, 0.52][pilot]
    } else {
        [0.90, 0.72][pilot]
    };
    if previous {
        // #381 retained a single uncut spine. Its chest and collar
        // mounts remain available for a negative control.
        if unit == 2 {
            let seam = if front { 195. } else { -145. };
            return [x * chest, y, seam / mm + 0.35 * depth];
        }
        assert_eq!(unit, 3);
        let seam = if front {
            112. / mm - 0.25 * y
        } else {
            -100. / mm + 0.60 * y
        };
        return [x, y, seam + 0.4 * depth];
    }

    match (unit, front) {
        // The thighs sweep above the pelvis in a deep squat. Raise only
        // the anterior band and keep the lumbar plate down at the waist.
        (1, true) => [
            x * spine * 0.90,
            0.28 * y + 212. / mm,
            207. / mm + 0.24 * depth,
        ],
        (1, false) => [x * spine, 0.70 * y + 42. / mm, -104. / mm + 0.35 * depth],
        // The outer chest sits above the abdominal band. Its taller back
        // passes behind the collar as the last pair travels to its seat.
        (2, true) => [
            x * chest * 0.90,
            0.38 * y + 185. / mm,
            213. / mm + 0.35 * depth,
        ],
        (2, false) => [x * chest, 0.95 * y + 62. / mm, -183. / mm + 0.35 * depth],
        // Fit beneath the helmet. The canted rear follows the neck and
        // the front offset accounts for each pilot's sternum profile.
        (3, true) => [
            x,
            0.32 * y - 62. / mm,
            [110., 130.][pilot] / mm + 0.24 * depth,
        ],
        (3, false) => [
            0.82 * x,
            0.55 * y - 30. / mm,
            -132. / mm + 0.30 * y + 0.30 * depth,
        ],
        _ => unreachable!(),
    }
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
        Self::build(rig, pilot, None, false)
    }

    /// Locked cut from #381 before correcting the torso intersections.
    pub fn previous(rig: &'a Rig, pilot: usize) -> Self {
        Self::build(rig, pilot, None, true)
    }

    /// A physical panel in the same bone coordinates as its locked unit.
    /// Clip in the source child frame, before tailoring or posing any piece.
    pub fn half(rig: &'a Rig, pilot: usize, front: bool) -> Self {
        Self::build(rig, pilot, Some(front), false)
    }

    fn build(rig: &'a Rig, pilot: usize, side: Option<bool>, previous: bool) -> Self {
        let mm = 100. * rig.scale;
        let mut armor: [Vec<Tri>; 17] = from_fn(|_| Vec::new());
        let mut source_faces = 0;
        for s in &rig.surfaces {
            let k = s.unit;
            for &face in &s.raw {
                source_faces += 1;
                if (1..=3).contains(&k) && !(previous && k == 1) {
                    // Remount the two physical plates independently, retaining
                    // every fragment once. Distance from the source split along
                    // local +Z (unchanged by these streams' child transforms).
                    let [a, b, c, d] = s.split;
                    assert!(c > 0.);
                    let mut covered = 0.;
                    for front in [true, false] {
                        for piece in half(face, s.split, front) {
                            covered += area(piece);
                            if side.is_some_and(|requested| requested != front) {
                                continue;
                            }
                            let local = s.bone_local(piece);
                            armor[k].push(from_fn(|v| {
                                let [x, y, _] = local[v];
                                let [u, v, w] = piece[v];
                                let depth = (a * u + b * v + c * w + d) / c;
                                mount(k, pilot, front, [x, y, depth], mm, previous)
                            }));
                        }
                    }
                    assert!((area(face) - covered).abs() < 1e-10);
                } else {
                    let fit = |piece| {
                        s.bone_local(piece).map(|p| match k {
                            1 => [p[0] * [1., 0.85][pilot], p[1], p[2]],
                            8 | 14 => {
                                // Keep axial reach and tailor only the radial cut.
                                let axis = sub(rig.joints[k + 1], rig.joints[k]);
                                let along = dot(axis, p) / dot(axis, axis);
                                let radial = 0.80;
                                from_fn(|i| radial * p[i] + (1. - radial) * along * axis[i])
                            }
                            _ => p,
                        })
                    };
                    if let Some(front) = side {
                        armor[k].extend(half(face, s.split, front).into_iter().map(fit));
                    } else {
                        // The remaining units lock as the original uncut mesh once.
                        armor[k].push(fit(face));
                    }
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
        // The same skin error bound covers the protected arm faces and
        // the disjoint liner faces transformed with the original weights.
        for &i in skin.iter().flatten().chain(rig.liner().flatten()) {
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

#[test]
fn every_panel_partitions_the_locked_fit_without_masking_skin() {
    for (pilot, rig) in crate::inputs().rigs.iter().enumerate() {
        let locked = Fit::new(rig, pilot);
        let front = Fit::half(rig, pilot, true);
        let rear = Fit::half(rig, pilot, false);
        assert_eq!(front.skin, locked.skin);
        assert_eq!(rear.skin, locked.skin);

        // Track each child-stream face through the split. Comparing only area
        // per unit could miss a duplicated piece replacing a different face.
        let mut f = front.armor.each_ref().map(|v| v.iter());
        let mut r = rear.armor.each_ref().map(|v| v.iter());
        let mut whole = locked.armor.each_ref().map(|v| v.iter());
        for s in &rig.surfaces {
            let k = s.unit;
            for &face in &s.raw {
                let nf = half(face, s.split, true).len();
                let nr = half(face, s.split, false).len();
                assert!(nf + nr > 0);
                let pieces = f[k].by_ref().take(nf).chain(r[k].by_ref().take(nr));
                if (1..=3).contains(&k) {
                    // These plates retain their physical cut at lock. The
                    // front/rear union must match even the ordered triangles.
                    assert!(pieces.eq(whole[k].by_ref().take(nf + nr)));
                } else {
                    let original = whole[k].next().unwrap();
                    let covered = pieces.copied().map(area).sum::<f64>();
                    assert!((area(*original) - covered).abs() < 1e-10);
                }
            }
        }
        for mut stream in f.into_iter().chain(r).chain(whole) {
            assert!(stream.next().is_none());
        }
    }
}
