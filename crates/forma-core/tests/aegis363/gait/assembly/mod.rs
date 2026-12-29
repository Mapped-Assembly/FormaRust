//! #363 partial assembly. Keep the free arm/torso policy active on the
//! actual fragments. Separately exercise a carrier handing off a chest plate.
use super::{fit::Fit, inputs, sequence, verify, verify_path, Endpoint, GAP};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn save(name: &str, value: Value) -> String {
    let data = serde_json::to_vec(&value).unwrap();
    if let Some(dir) = std::env::var_os("AEGIS363_GAIT_OUT") {
        let dir = Path::new(&dir);
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(name), &data).unwrap();
    }
    format!("{:x}", Sha256::digest(&data))
}

#[test]
fn front_rear_and_locked_stand_with_the_same_unmasked_skin() {
    for (pilot, rig) in inputs().rigs.iter().enumerate() {
        let bones = crate::pose(&rig.joints, pilot, "stand", 0.);
        let locked = Endpoint::new(0., bones, &Fit::new(rig, pilot));
        verify(&locked, &locked, [0.; 18]).unwrap();
        for front in [false, true] {
            let partial = Endpoint::new(0., bones, &Fit::half(rig, pilot, front));
            assert_eq!(partial.mesh[17], locked.mesh[17]);
            verify(&partial, &partial, [0.; 18]).unwrap();
        }
    }
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "run explicitly with the locked gait in Rust core CI"
)]
fn partial_gaits() {
    let mut cases = Vec::new();
    let mut metrics = Vec::new();
    for (pilot, rig) in inputs().rigs.iter().enumerate() {
        let path = sequence(&rig.joints, pilot);
        for (side, front) in [("front", true), ("rear", false)] {
            let fit = Fit::half(rig, pilot, front);
            let (proofs, mut times) = verify_path(&fit, pilot, &path);
            let lower = proofs
                .iter()
                .flat_map(|p| p.gap_lower_mm)
                .fold(f64::INFINITY, f64::min);
            times.sort_by(f64::total_cmp);
            eprintln!("pilot {} {side}: {} steps, {} intervals, lower {lower:.6} mm, p95 {:.2} ms, max {:.2} ms",pilot+1,times.len(),proofs.len(),times[(95*times.len()).div_ceil(100)-1],times.last().unwrap());
            metrics.push(json!({"pilot":pilot+1,"side":side,"p95_ms":times[(95*times.len()).div_ceil(100)-1],
                "worst_ms":times.last(),"queries":proofs.iter().flat_map(|p|p.work.values()).map(|w|w.queries).sum::<usize>(),
                "candidates":proofs.iter().flat_map(|p|p.work.values()).map(|w|w.candidates).sum::<usize>()}));
            let hash = save(
                &format!("partial-{}-{side}.json", pilot + 1),
                json!(super::evidence::armor_mm(&fit)),
            );
            cases.push(json!({"armor_sha256":hash,"pilot":pilot+1,"side":side,"commands":times.len(),"triangles":fit.armor.each_ref().map(Vec::len),
                "skin_triangles":fit.skin.len(),"lower_mm":lower,"intervals":proofs}));
        }
    }
    save("partial-metrics.json", json!(metrics));
    save(
        "partial-trace.json",
        json!({"required_gap_mm":GAP,"cases":cases}),
    );
}

mod cell;
mod guard;

use crate::{pose, Tri};
use cell::Workpiece;
use forma_core::non_penetration::sweep::Decision;

fn flat(triangles: &[Tri]) -> Vec<f64> {
    triangles.iter().flatten().flatten().copied().collect()
}

fn install(cell: Workpiece) -> (Value, Value) {
    let mut state = cell.begin();
    let first = if cell.sign < 0. { "front" } else { "rear" };
    let mut frames = vec![cell.frame(
        &state,
        if first == "front" {
            "Front only"
        } else {
            "Rear only"
        },
    )];
    let ((_, seated, _), rest) = cell.stationary.split_last().unwrap();
    let fixed =
        guard::check(rest, [seated; 2], [&cell.obstacle; 2]).expect("first plate clears pilot");
    let initial = cell.prove(&state, &state).expect("valid starting cell");
    let mut log = Vec::new();

    let approach = cell.advance(&state, 340.);
    let (accepted, proof) = cell.travel(&mut state, &approach).unwrap();
    assert_eq!(accepted.sweep.decision, Decision::Verified);
    log.push(json!({"motion":accepted,"check":proof}));
    frames.push(cell.frame(&state, "Approach"));

    // The opposite endpoint is clear. A sampled-only gate would seat now.
    let target = cell.advance(&state, 0.);
    state
        .scene
        .sample_sweep(&target, 1.)
        .unwrap()
        .validate()
        .unwrap();
    let mut exhausted = target.clone();
    exhausted.max_queries = 0;
    let mut stale = state.clone();
    stale.scene.non_penetration.as_mut().unwrap().surfaces[0].features[0].triangles[0][0][0] += 1.;
    let untouched = stale.clone();
    assert!(cell.travel(&mut stale, &target).is_err());
    assert_eq!(stale, untouched);
    let before = state.clone();
    assert!(cell.travel(&mut state, &exhausted).is_err());
    assert_eq!(before, state);
    let (blocked, proof) = cell.travel(&mut state, &target).unwrap();
    assert_eq!(blocked.sweep.decision, Decision::Blocked, "{blocked:?}");
    let witness = blocked.sweep.witness.as_ref().unwrap();
    assert_eq!(witness.a_feature, cell.panel);
    assert_eq!(witness.b_feature, "stop");
    // A leading vertex projects inside the stop face. The first 2 mm
    // material gap occurs at 200 + 10 + two half thicknesses + 2 = 213 mm.
    let exact = (340. - 213.) / 340.;
    let [lo, hi] = blocked.sweep.bracket.unwrap();
    assert!(lo <= exact && exact <= hi && hi - lo <= 1e-5);
    assert_eq!(blocked.accepted_fraction, lo);
    assert!(blocked.recheck.as_ref().unwrap().path_verified);
    let held = state.position(&cell.panel);
    assert!((213.0..213.004).contains(&held[2].abs()));
    assert_eq!(state.holder(), "carrier");
    assert_eq!(held, state.position("carrier"));
    assert!(state.receipt.is_none());
    frames.push(cell.frame(&state, "Blocked"));
    log.push(json!({"motion":blocked,"check":proof}));

    let saved = state.clone();
    assert!(cell.travel(&mut state, &target).is_err()); // stale revision
    let retry = cell.advance(&state, 0.);
    let (hold, _) = cell.travel(&mut state, &retry).unwrap();
    assert_eq!(hold.sweep.decision, Decision::Blocked);
    assert_eq!(hold.accepted_fraction, 0.);
    assert!(cell.seat(&mut state, &cell.panel).is_err());
    assert!(cell.lock(&mut state).is_err());
    assert_eq!(saved, state);
    log.push(json!({"motion":hold,"held_at":held}));

    let withdraw = cell.withdraw(&state);
    let (cleared, proof) = cell.travel(&mut state, &withdraw).unwrap();
    assert_eq!(cleared.sweep.decision, Decision::Verified);
    assert_eq!(held, state.position(&cell.panel));
    assert_eq!(state.holder(), "carrier");
    frames.push(cell.frame(&state, "Withdraw"));
    log.push(json!({"motion":cleared,"check":proof}));

    let resume = cell.advance(&state, 0.);
    let (arrival, proof) = cell.travel(&mut state, &resume).unwrap();
    assert_eq!(arrival.sweep.decision, Decision::Verified);
    assert_eq!(state.position(&cell.panel), [0.; 3]);
    assert_eq!(state.holder(), "carrier");
    log.push(json!({"motion":arrival,"check":proof}));
    frames.push(cell.frame(&state, "Resume"));

    assert!(cell.lock(&mut state).is_err());
    assert!(cell.seat(&mut state, &cell.first).is_err());
    cell.seat(&mut state, &cell.panel).unwrap();
    assert_eq!(state.holder(), "mount");
    assert!(state.receipt.is_none());
    frames.push(cell.frame(&state, "Seated"));
    let mut detached = state.clone();
    detached.scene.instances[2].parent_id = None;
    let prior = detached.clone();
    assert!(cell.lock(&mut detached).is_err());
    assert_eq!(detached, prior);
    let locked = cell.lock(&mut state).unwrap();
    assert_eq!(state.scene.instances.len(), 2);
    assert_eq!(state.scene.instances[0].id, "chest");
    assert_eq!(
        state.scene.non_penetration.as_ref().unwrap().surfaces[0].features[0].triangles,
        cell.locked
    );
    assert_eq!(state.position("chest"), [0.; 3]);
    assert_eq!(
        state.receipt,
        Some([cell.first.clone(), cell.panel.clone()])
    );
    let done = state.clone();
    assert!(cell.lock(&mut state).is_err());
    assert_eq!(state, done);
    frames.push(cell.frame(&state, "Locked"));
    let run = json!({"first":first,"panel":cell.panel,"grip":cell.grip,
        "obstacle":flat(&cell.obstacle),"frames":frames});
    let trace = json!({"first":first,"panel":cell.panel,"first_seat":fixed,"initial":initial,"requests":log,
        "frames":frames,"locked":locked,"receipt":state.receipt});
    (run, trace)
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "run explicitly with the locked gait in Rust core CI"
)]
fn chest_installation() {
    let mut pilots = Vec::new();
    let mut traces = Vec::new();
    for (pilot, rig) in inputs().rigs.iter().enumerate() {
        let bones = pose(&rig.joints, pilot, "stand", 0.);
        let full = Fit::new(rig, pilot).world(&bones);
        let [front, rear] = [true, false]
            .map(|side| std::mem::take(&mut Fit::half(rig, pilot, side).world(&bones)[2]));
        let liner: Vec<Tri> = rig
            .liner()
            .map(|f| f.map(|v| rig.vertex(&bones, v).map(|x| 100. * x)))
            .collect();
        assert_eq!(liner.len(), 3316);
        let mut runs = Vec::new();
        let id = |s: &str| format!("P0{}-chest-{s}", pilot + 1);
        for (sign, first, moving) in [(-1., &front, &rear), (1., &rear, &front)] {
            // Install the chest before the adjacent spine and collar.
            let mut stationary: Vec<_> = (0..18)
                .filter(|k| !(1..=3).contains(k))
                .map(|k| {
                    (
                        format!("unit{k:02}"),
                        full[k].clone(),
                        if k == 17 { 0. } else { 0.5 },
                    )
                })
                .collect();
            stationary.push(("liner".into(), liner.clone(), 0.));
            let first_id = id(if sign > 0. { "rear" } else { "front" });
            stationary.push((first_id.clone(), first.clone(), 0.5));
            let cell = Workpiece::new(
                id(if sign > 0. { "front" } else { "rear" }),
                first_id,
                sign,
                moving,
                &full[2],
                stationary,
            );
            let (run, trace) = install(cell);
            runs.push(run);
            traces.push(trace);
        }
        let armor: Vec<_> = (0..17)
            .map(|k| {
                if (1..=3).contains(&k) {
                    vec![]
                } else {
                    flat(&full[k])
                }
            })
            .collect();
        pilots.push(
            json!({"armor":armor,"liner":flat(&liner),"skin":flat(&full[17]),
            "front":flat(&front),"rear":flat(&rear),"runs":runs}),
        );
    }
    let replay_sha256 = save("assembly-replay.json", json!({"pilots":pilots}));
    save(
        "assembly-trace.json",
        json!({"replay_sha256":replay_sha256,"required_gap_mm":GAP,"trials":traces}),
    );
}
