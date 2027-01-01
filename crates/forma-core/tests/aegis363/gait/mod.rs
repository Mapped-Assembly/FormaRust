//! Acceptance 01, corrected fit. Every segment needs two positive proofs.
mod assembly;
mod bracers;
mod coverage;
mod evidence;
mod fit;
mod greaves;
mod independent;
mod limbs;
mod neighbors;
mod plates;
mod returns;
mod sequence;
mod visibility;

use crate::{inputs, pose::interpolate};
use fit::{Fit, Mesh};
use forma_core::non_penetration::sweep::Stats;
use neighbors::verify;
use sequence::{score, sequence, Bones};
use serde::Serialize;
use std::{collections::BTreeMap, time::Instant};

const GAP: f64 = 2.;

#[derive(Serialize)]
struct Proof {
    interval_s: [f64; 2],
    error_mm: [f64; 18],
    gap_lower_mm: Vec<f64>,
    skin_gap_lower_mm: [f64; 17],
    work: BTreeMap<String, Stats>,
}

impl Proof {
    fn gaps(&self) -> impl Iterator<Item = f64> + '_ {
        self.gap_lower_mm.iter().copied()
    }

    fn stats(&self) -> impl Iterator<Item = &Stats> {
        self.work.values()
    }
}

struct Endpoint {
    t: f64,
    bones: Bones,
    mesh: Mesh,
    source_faces: [usize; 18],
}
impl Endpoint {
    fn new(t: f64, bones: Bones, fit: &Fit) -> Self {
        Self {
            t,
            bones,
            mesh: fit.world(&bones),
            source_faces: std::array::from_fn(|i| {
                if i == 17 {
                    fit.skin.len()
                } else {
                    fit.armor[i].len()
                }
            }),
        }
    }
}

/// Subdivide the *same* root-linear / shortest-arc FK path when a chord
/// bound is too coarse. A failed child aborts the entire command.
fn certify(fit: &Fit, a: &Endpoint, b: &Endpoint, depth: usize, out: &mut Vec<Proof>) {
    let error = fit.bounds(&a.bones, &b.bones);
    match verify(a, b, error) {
        Ok(proof) => out.push(proof),
        Err(reason) if depth == 8 => panic!("Unproven at {}..{} s: {}", a.t, b.t, reason),
        Err(_) => {
            let bones = interpolate(&fit.rig.joints, &a.bones, &b.bones, 0.5);
            let mid = Endpoint::new((a.t + b.t) * 0.5, bones, fit);
            certify(fit, a, &mid, depth + 1, out);
            certify(fit, &mid, b, depth + 1, out);
        }
    }
}

#[test]
fn corrected_fit_clears_the_original_crossing_phases() {
    for (pilot, rig) in inputs().rigs.iter().enumerate() {
        let fit = Fit::new(rig, pilot);
        score(&rig.joints, pilot, &sequence(&rig.joints, pilot));
        let skin = (pilot == 1).then_some(&inputs().skin);
        for case in inputs().cases[pilot].iter().chain(skin) {
            let bones = crate::pose(&rig.joints, pilot, &case.mode, case.phase);
            let pose = Endpoint::new(0., bones, &fit);
            verify(&pose, &pose, [0.; 18]).unwrap();
        }
    }
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "run explicitly in Rust core CI with optimizations"
)]
fn corrected_both_pilots() {
    let mut evidence = evidence::Evidence::default();
    for (pilot, rig) in inputs().rigs.iter().enumerate() {
        let fit = Fit::new(rig, pilot);
        let path = sequence(&rig.joints, pilot);
        let (proofs, times) = verify_path(&fit, pilot, &path);
        evidence.record(&fit, &path, &proofs, times);
    }
    evidence.save();
}

fn verify_path(fit: &Fit, pilot: usize, path: &[sequence::Sample]) -> (Vec<Proof>, Vec<f64>) {
    score(&fit.rig.joints, pilot, path);
    let first = Endpoint::new(path[0].t, path[0].bones, fit);
    verify(&first, &first, [0.; 18]).expect("initial fit");
    // The prescribed commands are immutable. Verify disjoint ranges in
    // parallel and join in time order before publishing either pilot.
    let mut proofs = Vec::new();
    let mut times = Vec::new();
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let chunk = (path.len() - 1).div_ceil(workers);
    std::thread::scope(|scope| {
        let jobs: Vec<_> = path[1..]
            .chunks(chunk)
            .enumerate()
            .map(|(i, commands)| {
                scope.spawn(move || {
                    let start = &path[i * chunk];
                    let mut a = Endpoint::new(start.t, start.bones, fit);
                    let mut proofs = Vec::new();
                    let mut times = Vec::new();
                    for sample in commands {
                        let start = Instant::now();
                        let b = Endpoint::new(sample.t, sample.bones, fit);
                        certify(fit, &a, &b, 0, &mut proofs);
                        times.push(start.elapsed().as_secs_f64() * 1000.);
                        a = b;
                    }
                    (proofs, times)
                })
            })
            .collect();
        for job in jobs {
            let (segments, costs) = job.join().unwrap();
            proofs.extend(segments);
            times.extend(costs);
        }
    });
    assert_eq!(times.len(), path.len() - 1);
    assert_eq!(proofs[0].interval_s[0], 0.);
    assert_eq!(proofs.last().unwrap().interval_s[1], path.last().unwrap().t);
    assert!(proofs
        .windows(2)
        .all(|w| w[0].interval_s[1] == w[1].interval_s[0]));
    (proofs, times)
}

#[test]
fn curved_world_points_stay_in_the_sweep_envelope() {
    for (pilot, rig) in inputs().rigs.iter().enumerate() {
        let fit = Fit::new(rig, pilot);
        // A fast arm swing and a pitched torso exercise ancestor terms and
        // the mixed shoulder vertices. The analytic bound covers all times.
        for (mode, phase, step) in [("run", 0.22, 1. / 33.3), ("squat", 0.25, 1. / 90.)] {
            let a = crate::pose(&rig.joints, pilot, mode, phase);
            let b = crate::pose(&rig.joints, pilot, mode, phase + step);
            let error = fit.bounds(&a, &b);
            let start = fit.world(&a);
            let end = fit.world(&b);
            for u in [0.25, 0.5, 0.75] {
                let mid = fit.world(&interpolate(&rig.joints, &a, &b, u));
                for k in 0..18 {
                    assert_eq!(start[k].len(), mid[k].len());
                    for (i, p) in mid[k].iter().flatten().enumerate() {
                        let q = start[k][i / 3][i % 3];
                        let r = end[k][i / 3][i % 3];
                        let deviation = (0..3)
                            .map(|d| (p[d] - (q[d] + u * (r[d] - q[d]))).powi(2))
                            .sum::<f64>()
                            .sqrt();
                        assert!(deviation <= error[k], "unit {k}, vertex {i}");
                    }
                }
            }
        }
    }
}

/// Keep the previous fitted geometry as an independent negative control.
/// These are transverse intersections at rest, before adding any thickness.
#[test]
fn previous_torso_fit_crossed_at_rest() {
    use crate::geometry::crossing;
    for (pilot, rig) in inputs().rigs.iter().enumerate() {
        let fit = Fit::previous(rig, pilot);
        let bones = crate::pose(&rig.joints, pilot, "stand", 0.);
        let old = Endpoint::new(0., bones, &fit);
        // Face offsets in the #381 mounted streams, before any recut.
        let (chest, collar, helmet) = [(230, 1, 225), (231, 13, 224)][pilot];
        let m = &old.mesh;
        assert!(crossing(m[0][80], m[1][0]).is_some());
        assert!(crossing(m[2][chest], m[3][collar]).is_some());
        assert!(crossing(m[3][0], m[4][helmet]).is_some());
        if pilot == 0 {
            assert!(crossing(m[1][168], m[2][4]).is_some());
        }
        assert!(verify(&old, &old, [0.; 18]).is_err());
    }
}
