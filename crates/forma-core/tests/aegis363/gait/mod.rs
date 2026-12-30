//! Acceptance 01, corrected fit. Every segment needs two positive proofs.
mod assembly;
mod evidence;
mod fit;
mod independent;
mod limbs;
mod neighbors;
mod sequence;

use crate::{inputs, pose::interpolate, ARMS, TORSO};
use fit::{Fit, Mesh};
use forma_core::non_penetration::sweep::{verify_shell_sweep, ShellRule, ShellSegment, Stats};
use sequence::{score, sequence, Bones};
use serde::Serialize;
use std::{array::from_fn, collections::BTreeMap, time::Instant};

const PROTECTED: [usize; 10] = [8, 9, 10, 14, 15, 16, 17, 1, 2, 3];
const GAP: f64 = 2.;

#[derive(Serialize)]
struct Proof {
    interval_s: [f64; 2],
    error_mm: [f64; 18],
    gap_lower_mm: [f64; 21],
    work: BTreeMap<String, Stats>,
    neighbors: neighbors::Proof,
}

impl Proof {
    fn gaps(&self) -> impl Iterator<Item = f64> + '_ {
        self.gap_lower_mm
            .into_iter()
            .chain(self.neighbors.gap_lower_mm.values().copied())
    }

    fn stats(&self) -> impl Iterator<Item = &Stats> {
        self.work.values().chain(self.neighbors.work.values())
    }
}

struct Endpoint {
    t: f64,
    bones: Bones,
    mesh: Mesh,
    liner: Vec<crate::Tri>,
}
impl Endpoint {
    fn new(t: f64, bones: Bones, fit: &Fit) -> Self {
        Self {
            t,
            bones,
            mesh: fit.world(&bones),
            liner: neighbors::liner(fit, &bones),
        }
    }
}

fn verify(a: &Endpoint, b: &Endpoint, error: [f64; 18]) -> Result<Proof, String> {
    let ids: [String; 18] = from_fn(|i| format!("unit{i:02}"));
    let shells = PROTECTED.map(|i| ShellSegment {
        id: &ids[i],
        start_mm: &a.mesh[i],
        end_mm: &b.mesh[i],
        radius_mm: if i == 17 { 0. } else { 0.5 },
        error_mm: error[i],
    });
    let pairs: [(usize, usize); 21] = from_fn(|i| (PROTECTED[i / 3], TORSO[i % 3]));
    let names = pairs.map(|(s, t)| format!("u{s:02}_u{t:02}"));
    let rules: [ShellRule; 21] = from_fn(|i| ShellRule {
        id: &names[i],
        a: &ids[pairs[i].0],
        b: &ids[pairs[i].1],
        required_gap_mm: GAP,
    });
    let work = verify_shell_sweep(&shells, &rules).map_err(|e| format!("{e:?}"))?;
    let gap_lower_mm = independent::verify(&a.mesh, &b.mesh, &error)?;
    assert_eq!(work.len(), 21);
    for (i, (s, t)) in pairs.into_iter().enumerate() {
        let stats = &work[&names[i]];
        assert_eq!(
            stats.possible_pairs,
            (a.mesh[s].len() * a.mesh[t].len()) as u64
        );
        assert!(gap_lower_mm[i] > GAP);
    }
    Ok(Proof {
        interval_s: [a.t, b.t],
        error_mm: error,
        gap_lower_mm,
        work,
        neighbors: neighbors::verify(a, b, &error)?,
    })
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
    assert_eq!(ARMS, PROTECTED[..6]);
    assert_eq!(TORSO, PROTECTED[7..]);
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
    let mut a = Endpoint::new(path[0].t, path[0].bones, fit);
    // Require an explicit static fit before accepting any command.
    verify(&a, &a, [0.; 18]).expect("initial fit");
    let mut proofs = Vec::new();
    let mut times = Vec::new();
    for sample in &path[1..] {
        let start = Instant::now();
        let b = Endpoint::new(sample.t, sample.bones, fit);
        certify(fit, &a, &b, 0, &mut proofs);
        times.push(start.elapsed().as_secs_f64() * 1000.);
        a = b;
    }
    score(&fit.rig.joints, pilot, path);
    assert_eq!(proofs[0].interval_s[0], 0.);
    assert_eq!(proofs.last().unwrap().interval_s[1], a.t);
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
            // Both disjoint skin groups use the same conservative bound.
            let surfaces = |bones: &Bones| {
                let mut mesh = fit.world(bones);
                mesh[17].extend(neighbors::liner(&fit, bones));
                mesh
            };
            let start = surfaces(&a);
            let end = surfaces(&b);
            for u in [0.25, 0.5, 0.75] {
                let mid = surfaces(&interpolate(&rig.joints, &a, &b, u));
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
        assert!(neighbors::verify(&old, &old, &[0.; 18]).is_err());
    }
}
