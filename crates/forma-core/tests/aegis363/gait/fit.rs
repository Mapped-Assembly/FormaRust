//! Fixed mounts shared by installation and motion. No change to pilot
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

/// The pelvis clears the upper thighs and the bottom of the lumbar plate.
/// Lift the helmet rim above the collar, keeping its back inside the pack.
/// Parameters are fixed in the standing Y-up frame, in millimetres.
fn pelvis_or_helmet(pilot: usize, k: usize, front: bool, mesh: &mut [Tri]) {
    let idx = |a: f64, b: f64| [a, b][pilot];
    for [x, y, z] in mesh.iter_mut().flatten() {
        match (k, front) {
            (0, true) => {
                *x *= 0.90;
                *y = (*y - idx(837., 732.)) * 0.90 + idx(850., 748.);
                *z = 162. + (*z - idx(29., 49.)) * 0.44;
            }
            (0, false) => {
                *x *= 0.90;
                *y = (*y - idx(843., 738.)) * 0.62 + idx(854., 752.);
                *z = -90. + (*z - idx(29., 49.)) * 0.32;
            }
            (4, true) => {
                *y = (*y - idx(1519., 1394.)) * 0.90 + idx(1551., 1426.);
                *z = 194. + (*z - 21.) * 0.35;
            }
            (4, false) => {
                *y = (*y - idx(1543., 1420.)) * 0.74 + idx(1624., 1504.);
                *z = -48. + (*z - idx(249., 263.)) * idx(0.17, 0.08);
            }
            _ => unreachable!(),
        }
    }
}

/// Fit a central front guard between the flexing thighs and a wider
/// rear belt below the lumbar plate. All dimensions in standing mm.
fn waist(pilot: usize, front: bool, mesh: &mut [Tri]) {
    let (width, height, top, inner, depth) = match (pilot, front) {
        (0, true) => (0.35, 150., 1140., 200., 39.),
        (1, true) => (0.35, 150., 1035., 200., 39.),
        (0, false) => (0.90, 150., 993., -92., 32.),
        (1, false) => (0.75, 135., 883., -92., 32.),
        _ => unreachable!(),
    };
    let bounds = |k: usize| {
        mesh.iter()
            .flatten()
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], p| {
                [lo.min(p[k]), hi.max(p[k])]
            })
    };
    let [y0, y1] = bounds(1);
    let [z0, z1] = bounds(2);
    let z_ref = if front { z0 } else { z1 };
    for [x, y, z] in mesh.iter_mut().flatten() {
        *x *= width;
        *y = top - height * (y1 - *y) / (y1 - y0);
        *z = inner + depth * (*z - z_ref) / (z1 - z0);
    }
}

pub(super) struct Fit<'a> {
    pub rig: &'a Rig,
    pub armor: [Vec<Tri>; 17],
    pub skin: &'a [[usize; 3]],
    pub added: [usize; 17],
    radii: [f64; 17],
    influences: [f64; 17],
}

impl<'a> Fit<'a> {
    pub fn new(rig: &'a Rig, pilot: usize) -> Self {
        Self::join(Self::half(rig, pilot, true), Self::half(rig, pilot, false))
    }

    /// #385 uses the same mounts and all original triangles.
    pub fn before_returns(rig: &'a Rig, pilot: usize) -> Self {
        Self::join(
            Self::panel(rig, pilot, true, true),
            Self::panel(rig, pilot, false, true),
        )
    }

    /// Reference fit from #386, including its 16 folded side guards.
    pub fn guarded(rig: &'a Rig, pilot: usize) -> Self {
        Self::join(
            Self::baseline(rig, pilot, true),
            Self::baseline(rig, pilot, false),
        )
    }

    fn join(mut locked: Self, rear: Self) -> Self {
        for (k, panels) in rear.armor.into_iter().enumerate() {
            locked.armor[k].extend(panels);
            locked.added[k] += rear.added[k];
            locked.radii[k] = locked.radii[k].max(rear.radii[k]);
        }
        locked
    }

    /// Locked cut from #381 before correcting the torso intersections.
    pub fn previous(rig: &'a Rig, pilot: usize) -> Self {
        Self::build(rig, pilot, None, true)
    }

    /// A physical panel in the same bone coordinates as its locked unit.
    /// Clip in the source child frame, before tailoring or posing any piece.
    pub fn half(rig: &'a Rig, pilot: usize, front: bool) -> Self {
        let mut fit = Self::baseline(rig, pilot, front);
        fit.extend(pilot, |k, plate| match (front, k) {
            (true, 5..=7 | 11..=13) => super::greaves::add(pilot, k, plate),
            (true, 8..=10 | 14..=16) => super::bracers::add(pilot, k, plate),
            (true, 2..=4) | (false, 0 | 1 | 9 | 15) => super::plates::add(pilot, k, plate),
            _ => Vec::new(),
        });
        fit
    }

    fn baseline(rig: &'a Rig, pilot: usize, front: bool) -> Self {
        let mut fit = Self::panel(rig, pilot, front, true);
        if front {
            fit.extend(pilot, |k, plate| super::returns::add(pilot, k, plate));
        }
        fit
    }

    /// Bind each new strip once in standing millimetres. Updating the
    /// radius here includes the new extrema in every SLERP error bound.
    fn extend(&mut self, pilot: usize, make: impl Fn(usize, &[Tri]) -> Vec<Tri>) {
        let bones = crate::pose(&self.rig.joints, pilot, "stand", 0.);
        for (k, plate) in self.armor.iter_mut().enumerate() {
            let bone = bones[k];
            let world: Vec<Tri> = plate
                .iter()
                .map(|t| t.map(|p| scaled(bone.point(p), 100.)))
                .collect();
            let extra = make(k, &world);
            self.added[k] = extra.len();
            for face in extra {
                let local = face.map(|p| bone.local(scaled(p, 0.01)));
                for p in local {
                    self.radii[k] = self.radii[k].max(norm(p));
                }
                plate.push(local);
            }
        }
    }

    fn panel(rig: &'a Rig, pilot: usize, front: bool, motion_fit: bool) -> Self {
        // Start with the actual cut fragments from #382. Fit the remaining
        // units in the standing frame, then bind them to their original bone.
        let mut fit = Self::build(rig, pilot, Some(front), false);
        let bones = crate::pose(&rig.joints, pilot, "stand", 0.);
        for (k, plate) in fit.armor.iter_mut().enumerate() {
            if (1..=3).contains(&k) {
                continue;
            }
            let bone = bones[k];
            for p in plate.iter_mut().flatten() {
                *p = scaled(bone.point(*p), 100.);
            }
            if k == 0 || k == 4 {
                pelvis_or_helmet(pilot, k, front, plate);
                if motion_fit && k == 0 {
                    waist(pilot, front, plate);
                }
            } else {
                super::limbs::mount(pilot, k, front, plate);
                if motion_fit {
                    super::limbs::tailor(pilot, k, front, plate);
                }
            }
            for p in plate.iter_mut().flatten() {
                let local = bone.local(scaled(*p, 0.01));
                crate::near(*p, scaled(bone.point(local), 100.));
                *p = local;
            }
            fit.radii[k] = plate.iter().flatten().map(|&p| norm(p)).fold(0., f64::max);
        }
        fit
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
        let skin = rig.skin.faces.as_slice();
        assert_eq!(skin.len(), 26756);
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
            added: [0; 17],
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
        // Account for every source face before applying the full suit mounts.
        let locked = Fit::build(rig, pilot, None, false);
        let front = Fit::build(rig, pilot, Some(true), false);
        let rear = Fit::build(rig, pilot, Some(false), false);
        assert_eq!(locked.skin, rig.skin.faces);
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

#[test]
fn mounted_halves_lock_once_on_their_original_bones() {
    for (pilot, rig) in crate::inputs().rigs.iter().enumerate() {
        let locked = Fit::new(rig, pilot);
        let front = Fit::half(rig, pilot, true);
        let rear = Fit::half(rig, pilot, false);
        for (side, half) in [(true, &front), (false, &rear)] {
            let source = Fit::baseline(rig, pilot, side);
            assert_eq!(source.skin, half.skin);
            for (k, (before, after)) in source.armor.iter().zip(&half.armor).enumerate() {
                assert_eq!(before.len() + half.added[k], after.len());
                assert!(after.iter().all(|&t| area(t) > 0.));
            }
        }
        for k in 0..17 {
            assert!(front.armor[k]
                .iter()
                .chain(&rear.armor[k])
                .eq(&locked.armor[k]));
        }
    }
}

#[test]
fn previous_pelvis_and_helmet_crossed_unmasked_skin() {
    for (pilot, rig) in crate::inputs().rigs.iter().enumerate() {
        let bones = crate::pose(&rig.joints, pilot, "stand", 0.);
        for front in [true, false] {
            let old = Fit::build(rig, pilot, Some(front), false).world(&bones);
            let witnesses = if front {
                [(0, 2, 21626), [(4, 247, 14284), (4, 249, 1042)][pilot]]
            } else {
                [
                    (0, 0, [21577, 21336][pilot]),
                    (4, 57, [14246, 14250][pilot]),
                ]
            };
            for (unit, face, index) in witnesses {
                let skin = rig.skin.faces[index].map(|i| scaled(rig.vertex(&bones, i), 100.));
                assert!(crate::crossing(old[unit][face], skin).is_some());
            }
        }
    }
}

/// #384 passed standing installation. These unpadded edge/face witnesses
/// must still cross when its original mounts follow the recorded commands.
#[test]
fn standing_fit_crosses_during_walk_sprint_and_squat() {
    for (pilot, rig) in crate::inputs().rigs.iter().enumerate() {
        let old = Fit::join(
            Fit::panel(rig, pilot, true, false),
            Fit::panel(rig, pilot, false, false),
        );
        let path = super::sequence(&rig.joints, pilot);
        for (frame, stage, witnesses) in [
            (40, "Walk", vec![(0, 10, 17, [8277, 13117])]),
            (
                165,
                "Sprint",
                vec![(8, 0, 9, [21, 28]), (8, 7, 17, [19231, 19228])],
            ),
            (
                280,
                "Squat",
                vec![
                    (0, 2, 5, [651, 666]),
                    (5, [633, 648][pilot], 17, [22067, 22080]),
                ],
            ),
        ] {
            let sample = &path[frame];
            assert_eq!(sample.stage, stage);
            let pose = super::Endpoint::new(sample.t, sample.bones, &old);
            for (a, i, b, j) in witnesses {
                assert!(
                    crate::crossing(pose.mesh[a][i], pose.mesh[b][j[pilot]]).is_some(),
                    "pilot {pilot} {stage} pair {a}/{b}"
                );
            }
            assert!(super::verify(&pose, &pose, [0.; 18]).is_err());
        }
    }
}

#[test]
fn rigid_returns_keep_old_plates_and_do_not_cut_through_their_own_panel() {
    for (pilot, rig) in crate::inputs().rigs.iter().enumerate() {
        for front in [true, false] {
            let original = Fit::panel(rig, pilot, front, true);
            let guarded = Fit::baseline(rig, pilot, front);
            let extended = Fit::half(rig, pilot, front);
            assert_eq!(
                guarded.added.iter().sum::<usize>(),
                if front { 128 } else { 0 }
            );
            for (k, mesh) in extended.armor.iter().enumerate() {
                let first = original.armor[k].len();
                assert_eq!(&mesh[..first], original.armor[k]);
                assert_eq!(&mesh[..guarded.armor[k].len()], guarded.armor[k]);
                for i in first..mesh.len() {
                    assert!(
                        mesh[..i]
                            .iter()
                            .all(|&face| crate::crossing(mesh[i], face).is_none()),
                        "pilot {pilot} front {front} unit {k} triangle {i}"
                    );
                }
            }
        }
    }
}

#[test]
fn rigid_extensions_are_attached_on_all_seventeen_units() {
    for (pilot, rig) in crate::inputs().rigs.iter().enumerate() {
        let mut extended = [false; 17];
        for front in [true, false] {
            let fit = Fit::half(rig, pilot, front);
            for (unit, plate) in fit.armor.iter().enumerate() {
                let (base, added) = plate.split_at(plate.len() - fit.added[unit]);
                extended[unit] |= !added.is_empty();
                // Each new quad must start on two existing vertices.
                // Check in bone space to allow only round-trip error.
                let mut mounted: Vec<_> = base.iter().flatten().copied().collect();
                let (strips, remainder) = added.as_chunks::<2>();
                assert!(remainder.is_empty());
                for quad in strips {
                    let mut anchors: Vec<V> = vec![];
                    for &p in quad.iter().flatten() {
                        if mounted.iter().any(|&q| norm(sub(p, q)) < 1e-9) && !anchors.contains(&p)
                        {
                            anchors.push(p);
                        }
                    }
                    assert!(
                        anchors.len() >= 2,
                        "floating guard on pilot {pilot}, unit {unit}"
                    );
                    mounted.extend(quad.iter().flatten().copied());
                }
            }
        }
        assert_eq!(extended, [true; 17]);
    }
}
