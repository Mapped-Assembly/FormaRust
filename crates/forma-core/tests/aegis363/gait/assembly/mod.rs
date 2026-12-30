//! #363 partial assembly. Check all unit pairs and the full skin on the
//! actual fragments. Install all 34 panels, one at a time.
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
                .flat_map(|p| p.gaps())
                .fold(f64::INFINITY, f64::min);
            times.sort_by(f64::total_cmp);
            eprintln!("pilot {} {side}: {} steps, {} intervals, lower {lower:.6} mm, p95 {:.2} ms, max {:.2} ms",pilot+1,times.len(),proofs.len(),times[(95*times.len()).div_ceil(100)-1],times.last().unwrap());
            metrics.push(json!({"pilot":pilot+1,"side":side,"p95_ms":times[(95*times.len()).div_ceil(100)-1],
                "worst_ms":times.last(),"queries":proofs.iter().flat_map(|p|p.stats()).map(|w|w.queries).sum::<usize>(),
                "candidates":proofs.iter().flat_map(|p|p.stats()).map(|w|w.candidates).sum::<usize>()}));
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
        json!({"required_gap_mm":GAP,"coverage":super::coverage::spec(),"cases":cases}),
    );
}

mod cell;
mod guard;
mod kit;
use kit::{Kit, Rack, HIGH, UNITS};

use crate::{pose, Tri};
use cell::Workpiece;
use forma_core::non_penetration::sweep::Decision;

fn flat(triangles: &[Tri]) -> Vec<f64> {
    triangles.iter().flatten().flatten().copied().collect()
}

fn install(cell: &Workpiece, rack: &mut Rack, frames: &mut Vec<Value>) -> Value {
    let mut state = cell.begin(rack);
    let initial = cell.prove(&state, &state).expect("valid starting cell");
    frames.push(cell.frame(&state, rack, "Ready"));
    let mut log = vec![];
    let approach = cell.advance(&state, 480.);
    let (accepted, proof) = cell.travel(&mut state, &approach).unwrap();
    assert_eq!(accepted.sweep.decision, Decision::Verified);
    log.push(json!({"motion":accepted,"check":proof}));
    frames.push(cell.frame(&state, rack, "Approach"));

    {
        // Exercise each first and second half. Move the same obstacle above, then down into, the insertion path.
        let [x, _, z] = cell.block;
        for p in [[x, HIGH, z], cell.block] {
            let entry = cell.move_stop(&state, p);
            let (placed, proof) = cell.travel(&mut state, &entry).unwrap();
            assert_eq!(placed.sweep.decision, Decision::Verified);
            log.push(json!({"motion":placed,"check":proof}));
            frames.push(cell.frame(&state, rack, "Approach"));
        }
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
        stale.scene.non_penetration.as_mut().unwrap().surfaces[0].features[0].triangles[0][0][0] +=
            1.;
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
        // material gap occurs at 350 + 10 + two half thicknesses + 2 = 363 mm.
        let exact = (480. - 363.) / 480.;
        let [lo, hi] = blocked.sweep.bracket.unwrap();
        assert!(lo <= exact && exact <= hi && hi - lo <= 1e-5);
        assert_eq!(blocked.accepted_fraction, lo);
        assert!(blocked.recheck.as_ref().unwrap().path_verified);
        let held = state.position(&cell.panel);
        assert!((363.0..363.005).contains(&held[2].abs()));
        assert_eq!(state.holder(), "carrier");
        assert_eq!(held, state.position("carrier"));
        assert!(state.receipt.is_none());
        frames.push(cell.frame(&state, rack, "Blocked"));
        log.push(json!({"motion":blocked,"check":proof}));

        let saved = state.clone();
        assert!(cell.travel(&mut state, &target).is_err()); // stale revision
        let retry = cell.advance(&state, 0.);
        let (hold, check) = cell.travel(&mut state, &retry).unwrap();
        assert_eq!(hold.sweep.decision, Decision::Blocked);
        assert_eq!(hold.accepted_fraction, 0.);
        assert!(cell.seat(&mut state, &cell.panel).is_err());
        assert!(cell.lock(&mut state).is_err());
        assert_eq!(saved, state);
        log.push(json!({"motion":hold,"check":check,"held_at":held}));

        // Increase the gap while lifting the stop clear of the entire rig.
        let withdraw = cell.move_stop(&state, [x, HIGH, z - 25. * cell.sign]);
        let (cleared, proof) = cell.travel(&mut state, &withdraw).unwrap();
        assert_eq!(cleared.sweep.decision, Decision::Verified);
        assert_eq!(held, state.position(&cell.panel));
        assert_eq!(state.holder(), "carrier");
        frames.push(cell.frame(&state, rack, "Withdraw"));
        log.push(json!({"motion":cleared,"check":proof}));
    }

    let resume = cell.advance(&state, 0.);
    let (arrival, proof) = cell.travel(&mut state, &resume).unwrap();
    assert_eq!(arrival.sweep.decision, Decision::Verified);
    assert_eq!(state.position(&cell.panel), [0.; 3]);
    assert_eq!(state.holder(), "carrier");
    log.push(json!({"motion":arrival,"check":proof}));
    frames.push(cell.frame(&state, rack, "Resume"));

    assert!(cell.lock(&mut state).is_err());
    assert!(cell.seat(&mut state, &cell.first).is_err());
    cell.seat(&mut state, &cell.panel).unwrap();
    assert_eq!(state.holder(), "mount");
    assert!(state.receipt.is_none());
    frames.push(cell.frame(&state, rack, "Seated"));
    let locked = if cell.second {
        let mut detached = state.clone();
        detached.scene.instances[2].parent_id = None;
        let prior = detached.clone();
        assert!(cell.lock(&mut detached).is_err());
        assert_eq!(detached, prior);
        let mut swapped = cell.locked.to_vec();
        swapped.swap(0, 1);
        let wrong = Workpiece {
            locked: &swapped,
            ..cell.clone()
        };
        assert!(wrong.lock(&mut state).is_err());
        let locked = cell.lock(&mut state).unwrap();
        assert_eq!(state.scene.instances.len(), 2);
        assert_eq!(state.scene.instances[0].id, cell.unit);
        assert_eq!(
            state.scene.non_penetration.as_ref().unwrap().surfaces[0].features[0].triangles,
            cell.locked
        );
        assert_eq!(state.position(&cell.unit), [0.; 3]);
        assert_eq!(
            state.receipt,
            Some([cell.first.clone(), cell.panel.clone()])
        );
        let done = state.clone();
        assert!(cell.lock(&mut state).is_err());
        assert_eq!(state, done);
        frames.push(cell.frame(&state, rack, "Locked"));
        locked
    } else {
        let single = state.clone();
        assert!(cell.lock(&mut state).is_err());
        assert_eq!(single, state);
        Value::Null
    };
    cell.finish(&state, rack);
    json!({"panel":cell.key,"initial":initial,"requests":log,"locked":locked,"receipt":state.receipt})
}

fn trial(kit: &Kit, first: &str, second: &str) -> (Value, Value) {
    let mut rack = Rack::new();
    let mut frames = vec![];
    let mut installs = vec![];
    let mut grips = std::collections::BTreeMap::new();
    let mut initial = std::collections::BTreeMap::new();
    // Check all 34 staged panels against the body, stop and one another
    // before accepting any motion. Later only two bodies can change.
    for (unit, _) in UNITS {
        for side in [first, second] {
            let cell = kit.workpiece(&rack, unit, side);
            let state = cell.begin(&rack);
            let proof = cell
                .prove(&state, &state)
                .unwrap_or_else(|e| panic!("{} staged: {e}", cell.panel));
            initial.insert(cell.key.clone(), proof);
            grips.insert(cell.key, cell.grip);
        }
    }
    let obstacle = flat(&kit.workpiece(&rack, UNITS[0].0, first).obstacle);
    for (unit, _) in UNITS {
        for side in [first, second] {
            let cell = kit.workpiece(&rack, unit, side);
            eprintln!("Installing {} ({first} first)", cell.panel);
            installs.push(install(&cell, &mut rack, &mut frames));
        }
    }
    assert_eq!(rack.seated.len(), 34);
    assert_eq!(rack.locks, UNITS.map(|(name, _)| name));
    assert!(rack.offsets.values().all(|&v| v == [0.; 3]));
    let run = json!({"first":first,"frames":frames,"obstacle":obstacle,"grips":grips});
    let trace = json!({"pilot":kit.pilot,"first":first,"frames":frames,"initial":initial,"installs":installs});
    (run, trace)
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "run explicitly with the locked gait in Rust core CI"
)]
fn full_suit_installation() {
    let mut pilots = Vec::new();
    let mut traces = Vec::new();
    // The four cells share immutable input only. Keep each cell sequential,
    // and collect in pilot/side order regardless of host scheduling.
    let kits = [0, 1].map(|pilot| Kit::new(&inputs().rigs[pilot], pilot));
    std::thread::scope(|scope| {
        let jobs = kits.each_ref().map(|kit| {
            [("front", "rear"), ("rear", "front")]
                .map(|(first, second)| scope.spawn(move || trial(kit, first, second)))
        });
        for (kit, orders) in kits.iter().zip(jobs) {
            let mut runs = Vec::new();
            for job in orders {
                let (run, trace) = job.join().unwrap();
                runs.push(run);
                traces.push(trace);
            }
            pilots.push(kit.replay(runs));
        }
    });
    let replay_sha256 = save(
        "assembly-replay.json",
        json!({"pilots":pilots,"coverage":super::coverage::spec()}),
    );
    save(
        "assembly-trace.json",
        json!({"replay_sha256":replay_sha256,"required_gap_mm":GAP,"coverage":super::coverage::spec(),"trials":traces}),
    );
}

#[test]
fn installation_protects_the_flex_layer_before_any_plate_is_seated() {
    use super::coverage::{FACES, OUTER};
    for (pilot, rig) in inputs().rigs.iter().enumerate() {
        let kit = Kit::new(rig, pilot);
        let rack = Rack::new();
        let cell = kit.workpiece(&rack, UNITS[0].0, "front");
        let skin = cell
            .stationary
            .iter()
            .find(|(id, _, _)| id == "skin")
            .unwrap();
        assert_eq!(skin.1.len(), FACES);
        assert_eq!(skin.2, OUTER);
        // A small panel parallel to the highest point is well clear of the
        // bare pilot, but embedded in the layer. The stop must respect it too.
        let &[x, y, z] = skin
            .1
            .iter()
            .flatten()
            .max_by(|a, b| a[1].total_cmp(&b[1]))
            .unwrap();
        let face = |dy| {
            [[
                [x - 2., y + dy, z - 2.],
                [x + 4., y + dy, z - 2.],
                [x - 2., y + dy, z + 4.],
            ]]
        };
        let (near, far) = (face(4.), face(40.));
        let fixed = std::slice::from_ref(skin);
        assert!(guard::check(fixed, [&near; 2], [&far; 2])
            .unwrap_err()
            .contains("panel_skin"));
        assert!(guard::check(fixed, [&far; 2], [&near; 2])
            .unwrap_err()
            .contains("obstacle_skin"));
        let bare = [(skin.0.clone(), skin.1.clone(), 0.)];
        guard::check(&bare, [&near; 2], [&far; 2]).unwrap();
    }
}
