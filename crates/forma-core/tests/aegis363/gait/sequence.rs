use crate::pose::{check_cycle, check_squat, interpolate, pose, Frame};
use crate::V;

const HZ: f64 = 45.;
const BLEND: usize = 18;

pub(super) type Bones = [Frame; 17];

#[derive(Clone)]
pub(super) struct Sample {
    pub t: f64,
    pub stage: &'static str,
    pub phase: f64,
    pub bones: Bones,
}

pub(super) fn sequence(j: &[V; 17], pilot: usize) -> Vec<Sample> {
    let at = |mode, phase| pose(j, pilot, mode, phase);
    let mut out = vec![Sample {
        t: 0.,
        stage: "Stand",
        phase: 0.,
        bones: at("stand", 0.),
    }];
    for (transition, stage, mode, period) in [
        ("Start", "Walk", "walk", 1.16),
        ("Accelerate", "Sprint", "run", 0.74),
        ("Stop", "Rest", "stand", 0.),
    ] {
        let from = out.last().unwrap().clone();
        let to = at(mode, 0.);
        let start = from.t + BLEND as f64 / HZ;
        for i in 1..BLEND {
            let u = i as f64 / BLEND as f64;
            out.push(Sample {
                t: from.t + i as f64 / HZ,
                stage: transition,
                phase: u,
                bones: interpolate(j, &from.bones, &to, u * u * (3. - 2. * u)),
            });
        }
        if mode == "stand" {
            for i in 0..9 {
                out.push(Sample {
                    t: start + i as f64 / HZ,
                    stage,
                    phase: 0.,
                    bones: to,
                });
            }
            break;
        }
        // Preserve the source's phase grid. Neither two-cycle period is a whole
        // number of ticks. Close exactly at phase zero with one shorter interval.
        let ticks = HZ * period;
        for i in 0..(2. * ticks).ceil() as usize {
            let phase = (i as f64 / ticks).fract();
            out.push(Sample {
                t: start + i as f64 / HZ,
                stage,
                phase,
                bones: at(mode, phase),
            });
        }
        out.push(Sample {
            t: start + 2. * period,
            stage,
            phase: 0.,
            bones: to,
        });
    }
    let start = out.last().unwrap().t + 1. / HZ;
    for i in 0..=90 {
        let phase = i as f64 / 90.;
        out.push(Sample {
            t: start + i as f64 / HZ,
            stage: if i == 90 { "Stand" } else { "Squat" },
            phase,
            bones: at("squat", phase),
        });
    }
    out
}

/// Score the same endpoints that the clearance proofs used, including the
/// fractional closing ticks. This also catches clipping or freezing an arm.
pub(super) fn score(j: &[V; 17], pilot: usize, path: &[Sample]) {
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-10);
    assert_eq!(path.len(), 326);
    near(path[0].t, 0.);
    near(path.last().unwrap().t, 7.2);
    for w in path.windows(2) {
        let dt = w[1].t - w[0].t;
        assert!(dt > 0. && dt <= 1. / HZ + 1e-12);
    }
    // Joint limits are the original command envelope, not inferred anatomy.
    // Check every link (including the two legs) against the source on each
    // steady gait and at the stop. Transitions must not teleport a joint.
    for sample in path {
        let mode = match sample.stage {
            "Stand" | "Rest" => "stand",
            "Walk" => "walk",
            "Sprint" => "run",
            "Squat" => "squat",
            "Start" | "Accelerate" | "Stop" => continue,
            _ => panic!("unknown command"),
        };
        for (actual, expected) in sample.bones.iter().zip(pose(j, pilot, mode, sample.phase)) {
            crate::near(actual.point([0.; 3]), expected.point([0.; 3]));
            assert!(actual
                .rotation_xyzw()
                .iter()
                .zip(expected.rotation_xyzw())
                .all(|(x, y)| (x - y).abs() < 1e-8));
        }
    }
    for (stage, mode, period) in [("Walk", "walk", 1.16), ("Sprint", "run", 0.74)] {
        let samples: Vec<_> = path.iter().filter(|s| s.stage == stage).collect();
        let (last, ticks) = samples.split_last().unwrap();
        near(last.t - ticks[0].t, 2. * period);
        near(last.phase, 0.);
        let mut frames = Vec::new();
        for (i, s) in ticks.iter().enumerate() {
            near(s.t - ticks[0].t, i as f64 / HZ);
            near(s.phase, (i as f64 / (period * HZ)).fract());
            frames.push(s.bones);
        }
        check_cycle(j, pilot, mode, &frames);
    }
    for w in path.windows(2) {
        for (k, bone) in w[0].bones.iter().enumerate() {
            let limit = match k {
                0..=4 => 0.025,
                8..=10 | 14..=16 => 0.18,
                _ => 0.32,
            };
            assert!(bone.angle_bound(w[1].bones[k]) < limit);
        }
    }
    let squat: Vec<_> = path.iter().filter(|s| s.stage == "Squat").collect();
    assert_eq!(squat.len(), 90);
    for (i, s) in squat.iter().enumerate() {
        near(s.phase, i as f64 / 90.);
        near(s.t - squat[0].t, i as f64 / HZ);
    }
    assert_eq!(path.iter().filter(|s| s.stage == "Rest").count(), 9);
    check_squat(
        pilot,
        &path[0].bones,
        &squat[45].bones,
        &path.last().unwrap().bones,
    );
}

#[test]
#[should_panic]
fn frozen_arm_fails_even_with_the_right_clock() {
    let j = &crate::inputs().rigs[0].joints;
    let mut path = sequence(j, 0);
    score(j, 0, &path);
    let frozen = path.iter().find(|s| s.stage == "Walk").unwrap().bones;
    for s in path.iter_mut().filter(|s| s.stage == "Walk") {
        s.bones[8..11].copy_from_slice(&frozen[8..11]);
    }
    score(j, 0, &path);
}
