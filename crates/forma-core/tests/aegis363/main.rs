//! #363 M0 regression oracles and M1 static fit checks. Never issue a motion approval for Aegis.
mod continuous;
mod controls;
mod fixture;
mod geometry;
mod pose;
mod rules;
mod sweep;

use fixture::{inputs, Case, Rig, ARMS, TORSO};
use geometry::{area, crossing, first, half, sub, Hit, Tri, V};
use pose::{pose, Frame};
use serde::Serialize;
use serde_json::{json, Value};

fn near(actual: V, expected: V) {
    assert!(
        sub(actual, expected).iter().all(|d| d.abs() < 1e-8),
        "{actual:?} vs {expected:?}"
    );
}

#[test]
fn live_pose_matches_unmasked_source_and_full_speed_targets() {
    for (pilot, rig) in inputs().rigs.iter().enumerate() {
        pose::check_motion_targets(&rig.joints, pilot);
        assert_eq!((rig.base, rig.scale), [(8.192, 1.), (8.186, 1.055)][pilot]);
        for check in &inputs().checks[pilot] {
            let frames = pose(&rig.joints, pilot, &check.mode, check.phase);
            for (frame, expected) in frames.iter().zip(check.joints) {
                near(frame.point([0.; 3]), expected);
            }
            for &(id, expected) in &check.skin_points {
                near(rig.vertex(&frames, id), expected);
            }
        }
    }
}

#[test]
fn physical_halves_partition_all_installed_surfaces_once() {
    for rig in &inputs().rigs {
        assert_eq!(rig.decals.len(), 6);
        let mut areas = [[0.; 2]; 17];
        let mut total = 0;
        for s in &rig.surfaces {
            total += s.raw.len();
            for &tri in &s.raw {
                let mut sum = 0.;
                for (i, front) in [true, false].into_iter().enumerate() {
                    let piece = half(tri, s.split, front).into_iter().map(area).sum::<f64>();
                    areas[s.unit][i] += piece;
                    sum += piece;
                }
                assert!((area(tri) - sum).abs() < 1e-10);
            }
        }
        assert_eq!(total, 17528);
        assert!(areas.iter().flatten().all(|&a| a > 0.));
    }
}

#[test]
fn unmasked_hand_crosses_spine_even_under_the_installed_glove() {
    let case = &inputs().skin;
    let rig = &inputs().rigs[1];
    let frames = pose(&rig.joints, 1, &case.mode, case.phase);
    let meshes = rig.mesh(&frames);
    let [a, b] = [case.a, case.b].map(|[unit, id]| {
        meshes[unit]
            .iter()
            .find(|f| f.id == [unit, 0, id])
            .unwrap()
            .tri
    });
    verify_hit([a, b], case);
}

fn verify_hit([a, b]: [Tri; 2], case: &Case) -> Hit {
    for (p, q) in [a, b].iter().flatten().zip(case.world.iter().flatten()) {
        near(*p, *q);
    }
    let hit = crossing(a, b).expect("lost the saved transverse crossing");
    assert_eq!((hit.side, hit.edge), (case.side, case.edge));
    assert!((hit.fraction - case.fraction).abs() < 1e-8);
    near(hit.bary, case.bary);
    near(hit.point, case.point);
    hit
}

fn check_witness(rig: &Rig, frames: &[Frame; 17], case: &Case) -> Value {
    let links = [case.a, case.b].map(|[unit, face]| {
        let s = rig
            .surfaces
            .iter()
            .find(|s| s.unit == unit && s.child == 0)
            .unwrap();
        (s, s.raw[face])
    });
    let world = links.map(|(s, t)| s.world(frames, t));
    let hit = verify_hit(world, case);
    let mut regions = Vec::new();
    for (idx, (surface, tri)) in links.iter().enumerate() {
        let front = half(*tri, surface.split, true);
        let rear = half(*tri, surface.split, false);
        let mut found = Vec::new();
        for (name, fragments) in [("front", front), ("rear", rear)] {
            if fragments
                .iter()
                .any(|&f| crossing(surface.world(frames, f), world[1 - idx]).is_some())
            {
                found.push(name);
            }
        }
        assert!(!found.is_empty());
        regions.push(found);
    }
    let expected = if case.b[0] == 1 { "rear" } else { "front" };
    assert_eq!(regions, [vec!["front"], vec![expected]]);
    json!({"a":case.a,"b":case.b,"world":world,"hit":hit,"regions":regions,
           "surface_gap_mm":0.0,"required_gap_mm":sweep::REQUIRED_MM})
}

#[derive(Serialize)]
struct Observation {
    pair: [[usize; 3]; 2],
    hit: Hit,
    surface_gap_mm: f64,
}

// A single counterexample blocks the fit. Absence of an open crossing
// is unresolved, never a pass. Probe poses independently on disposable data.
fn probe(rig: &Rig, frames: &[Frame; 17]) -> Vec<Observation> {
    let meshes = rig.mesh(frames);
    assert_eq!(meshes[17].len(), 9892);
    let mut hits = vec![];
    for a in ARMS.into_iter().chain([17]) {
        for b in TORSO {
            if let Some((pair, hit)) = first(&meshes[a], &meshes[b]) {
                hits.push(Observation {
                    pair,
                    hit,
                    surface_gap_mm: 0.,
                });
            }
        }
    }
    hits
}

fn classify_fit(hits: &[Observation]) -> &'static str {
    if hits.is_empty() {
        "unresolved"
    } else {
        "rejected"
    }
}

#[test]
fn missing_evidence_never_qualifies_a_starting_fit() {
    assert_eq!(classify_fit(&[]), "unresolved");
}

fn analytic_trace(shift: f64) -> Value {
    let s = sweep::evaluate(shift);
    json!({"shift_mm":shift,"gaps_mm":s.gaps_mm,"minimum_mm":s.minimum_mm,
        "first_minimum_u":s.first_minimum_u,"first_limit_u":s.first_limit_u,"bracket":s.bracket,
        "accepted_u":s.accepted_u,"required_mm":sweep::REQUIRED_MM})
}

#[test]
fn reject_original_fits_then_replay_all_saved_crossings_for_diagnosis() {
    let mut poses = Vec::new();
    let export = std::env::var_os("AEGIS363_OUT").map(std::path::PathBuf::from);
    if let Some(path) = &export {
        std::fs::create_dir_all(path).unwrap();
    }
    for (pilot, rig) in inputs().rigs.iter().enumerate() {
        let stand = pose(&rig.joints, pilot, "stand", 0.08);
        let initial = probe(rig, &stand);
        let fit = classify_fit(&initial);
        assert_eq!(fit, "rejected");
        let shoulder = initial
            .iter()
            .find(|v| matches!(v.pair[0][0], 8 | 14) && v.pair[1][0] == 2)
            .expect("initial shoulder/chest interference was lost");
        println!("Pilot {} rejected at stand: {}", pilot + 1, json!(shoulder));
        for case in &inputs().cases[pilot] {
            let frames = pose(&rig.joints, pilot, &case.mode, case.phase);
            let hits = probe(rig, &frames);
            assert!(hits
                .iter()
                .any(|v| v.pair[0][0] == case.a[0] && v.pair[1][0] == case.b[0]));
            if pilot == 1 && case.mode == "run" {
                assert!(hits.iter().any(|v| v.pair == [[17, 0, 4646], [1, 0, 125]]));
            }
            let witness = check_witness(rig, &frames, case);
            println!(
                "Pilot {} {} {:.2}: {}",
                pilot + 1,
                case.mode,
                case.phase,
                witness
            );
            if let Some(path) = &export {
                // World-space triangles for display only, rounded to f32 after all tests.
                let mut data = Vec::new();
                for s in &rig.surfaces {
                    for &t in &s.raw {
                        data.push(s.unit as u8);
                        for v in s.world(&frames, t).into_iter().flatten() {
                            data.extend((v as f32).to_le_bytes());
                        }
                    }
                }
                std::fs::write(path.join(format!("pose{}.bin", poses.len())), data).unwrap();
            }
            poses.push(json!({"pilot":pilot+1,"mode":case.mode,"phase":case.phase,
                "fit":fit,"initial":initial,"decision":"diagnostic_only","path_verified":false,
                "first_limit_u":null,"witness":witness,"sampled_crossings":hits}));
        }
    }
    assert_eq!(poses.len(), 4);
    if let Some(path) = export {
        let trace = json!({
            "source_sha256":"8797dd3845e63c187e7933dc7d97f8808c788764cb8c6149cae88e4681f41448",
            "pose_inputs":{"live":true,"root":"identity","hz":45,"stand_phase":0.08,"walk_period_s":1.16,"run_period_s":0.74,"arm_phase_offset":0.5},
            "tested_arm_slots":[8,9,10,14,15,16,17],"tested_torso_slots":TORSO,
            "evidence":"One transverse witness per intersecting slot pair. Absent pairs unresolved. No suit sweep.",
            "fixtures":fixture::DIGESTS,"units":fixture::NAMES,
            "skin_slot":{"index":17,"description":"Unmasked skin with any arm weight, including mixed rings"},
            "mm_per_unit":100,"poses":poses,"sweeps":([0.,7.5,15.].map(analytic_trace))});
        std::fs::write(
            path.join("trace.json"),
            serde_json::to_vec_pretty(&trace).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn published_rounded_pair_is_still_a_crossing_at_zero_gap() {
    let case = &inputs().cases[0][1];
    assert_eq!((case.a, case.b), ([9, 151], [2, 898]));
    let [a, b] = case
        .world
        .map(|t| t.map(|p| p.map(|x| (x * 1e8).round() / 1e8)));
    let hit = crossing(a, b).unwrap();
    assert_eq!((hit.side, hit.edge), (0, 0));
    assert!((hit.fraction - 0.44585489).abs() < 1e-6);
    assert!(sub(hit.bary, [0.23478360, 0.24011268, 0.52510372])
        .iter()
        .all(|x| x.abs() < 1e-6));
    // Moving the actual obstruction away must remove this witness.
    assert!(crossing(a, b.map(|p| sub(p, [0., 0., 2.]))).is_none());
}
