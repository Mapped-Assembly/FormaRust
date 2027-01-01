//! Real native MuJoCo checks for the shared idle wait scheduler (#410).
use super::*;
use forma_core::execution::live::{read_inputs, Cursor, Files};
use sha2::{Digest, Sha256};

fn fixture(dt: f64) -> Files {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/grasp-gantry");
    let mut files = read_inputs(|name| crate::scene_package::read_file(&root, name)).unwrap();
    let xml = std::str::from_utf8(&files["model.xml"])
        .unwrap()
        .replace("timestep=\".002\"", &format!("timestep=\"{dt}\""));
    let mut config: Value = serde_json::from_slice(&files["configuration.json"]).unwrap();
    config["artifacts"][0]["sha256"] = json!(format!("{:x}", Sha256::digest(xml.as_bytes())));
    let config = serde_json::to_vec(&config).unwrap();
    let pin = json!(format!("{:x}", Sha256::digest(&config)));
    let mut package: Value = serde_json::from_slice(&files["machine-package.json"]).unwrap();
    let mut request: Value = serde_json::from_slice(&files["observation.json"]).unwrap();
    package["adapter"]["configuration_sha256"] = pin.clone();
    request["identity"]["configuration_sha256"] = pin;
    files.insert("model.xml".into(), xml.into_bytes());
    files.insert("configuration.json".into(), config);
    files.insert(
        "machine-package.json".into(),
        serde_json::to_vec(&package).unwrap(),
    );
    files.insert(
        "observation.json".into(),
        serde_json::to_vec(&request).unwrap(),
    );
    files
}

struct Counted {
    inner: Engine,
    controls: Vec<BTreeMap<String, f64>>,
}

impl Physics for Counted {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        self.controls.push(controls.clone());
        self.inner.step(controls)
    }
}

#[test]
fn cartesian_wait_recording_is_passive_at_both_timesteps() {
    for (dt, max_ticks) in [(0.002, 1000), (0.003, 666)] {
        let files = fixture(dt);
        for (duration, ticks) in [(dt / 2.0, 1), (6.0 * dt, 6), (2.0, max_ticks)] {
            let (mut plain, engine, _, _) = live::restore(&files, None).unwrap();
            let (mut recorded, other, config, mut request) = live::restore(&files, None).unwrap();
            let mut a = Counted {
                inner: engine,
                controls: Vec::new(),
            };
            let mut b = Counted {
                inner: other,
                controls: Vec::new(),
            };
            plain.wait(duration, &mut a).unwrap();
            let samples = recorded
                .wait_recorded(duration, &mut b, |state| {
                    request.identity.runtime_revision = state.runtime_revision().unwrap();
                    request.project_execution(&config, state).unwrap()
                })
                .unwrap();
            assert_eq!(a.controls.len() as u64, ticks);
            assert_eq!(a.controls, b.controls);
            assert!(a.controls.windows(2).all(|pair| pair[0] == pair[1]));
            assert_eq!(plain.live_tick().unwrap(), ticks);
            assert_eq!(plain.snapshot(), recorded.snapshot());
            assert!((plain.time_s() - ticks as f64 * dt).abs() < 1e-10);
            let state = checkpoint::live_integration(&a.inner).unwrap();
            assert_eq!(state, checkpoint::live_integration(&b.inner).unwrap());
            assert_eq!(samples.last().unwrap().identity.runtime_revision, ticks);
            assert_eq!(samples.last().unwrap().time_s, plain.time_s());
            assert!(samples.windows(2).all(|w| w[0].time_s < w[1].time_s));
            if duration == 2.0 {
                assert_eq!(samples.len(), 100);
                for (i, sample) in samples.iter().enumerate() {
                    assert_eq!(
                        sample.identity.runtime_revision,
                        ((i as u64 + 1) * ticks).div_ceil(100)
                    );
                }
            }
            for run in [&plain, &recorded] {
                let bytes = run.save_live(files.clone(), state.clone(), vec![]).unwrap();
                let (_, cursor) = Cursor::read(&bytes).unwrap();
                assert_eq!(cursor.tick(), ticks);
                cursor.verified_state(&state).unwrap();
            }
            // Rejections must not touch the engine or its accepted cursor.
            let before = plain.snapshot();
            assert!(plain.wait(2.0 + dt, &mut a).is_err());
            assert!(plain.wait_ticks(max_ticks + 1, &mut a).is_err());
            assert_eq!(plain.snapshot(), before);
            assert_eq!(a.controls.len() as u64, ticks);
        }
    }
}
