//! Keep replay inputs and non-deterministic performance data out of the
//! decision trace. Only publish results after both pilots have passed.
use super::{
    coverage,
    fit::{scaled, Fit},
    neighbors,
    sequence::Sample,
    visibility, Proof, GAP,
};
use crate::{
    fixture::{DIGESTS, NAMES},
    V,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

#[derive(Default)]
pub(super) struct Evidence {
    pilots: Vec<Value>,
    traces: Vec<Value>,
    metrics: Vec<Value>,
}

pub(super) fn armor_mm(fit: &Fit) -> Vec<Vec<f64>> {
    let mm = 100. * fit.rig.scale;
    fit.armor
        .iter()
        .map(|group| {
            group
                .iter()
                .flatten()
                .flat_map(|&p: &V| scaled(p, mm))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn replay(fit: &Fit, pilot: usize, path: &[Sample], gap: f64, intervals: usize) -> Value {
    let mm = 100. * fit.rig.scale;
    let skin = &fit.rig.skin;
    let points: Vec<_> = skin.points.iter().flat_map(|&p| scaled(p, mm)).collect();
    let indices: Vec<_> = fit.skin.iter().flatten().collect();
    let armor = armor_mm(fit);
    let front = Fit::half(fit.rig, pilot, true);
    let rear = Fit::half(fit.rig, pilot, false);
    let frames: Vec<_> = path
        .iter()
        .map(|s| {
            let bones = s.bones.map(|f| {
                let [x, y, z] = scaled(f.point([0.; 3]), 100.);
                let [i, j, k, w] = f.rotation_xyzw();
                [x, y, z, i, j, k, w]
            });
            json!({"t":s.t,"phase":s.phase,"stage":s.stage,"bones":bones})
        })
        .collect();
    json!({
        "joints":fit.rig.joints.map(|p|scaled(p,mm)),
        "skin":{"positions":points,"weights":skin.weights,"bones":skin.bones,"indices":indices},
        "armor":armor,"front_triangles":front.armor.each_ref().map(Vec::len),
        "return_triangles":front.added,"rear_return_triangles":rear.added,
        "frames":frames,"gap_mm":gap,"intervals":intervals
    })
}

impl Evidence {
    pub fn record(&mut self, fit: &Fit, path: &[Sample], proofs: &[Proof], mut times: Vec<f64>) {
        let pilot = self.metrics.len() + 1;
        let lower = proofs
            .iter()
            .flat_map(|p| p.gaps())
            .fold(f64::INFINITY, f64::min);
        let all = || proofs.iter().flat_map(|p| p.stats());
        times.sort_by(f64::total_cmp);
        let metrics = json!({
            "pilot":pilot,"commands":times.len(),"verified_intervals":proofs.len(),"unresolved":0,
            "gap_lower_mm":lower,
            "possible_pairs":all().map(|w|w.possible_pairs).sum::<u64>(),
            "candidates":all().map(|w|w.candidates).sum::<usize>(),
            "queries":all().map(|w|w.queries).sum::<usize>(),
            "p95_ms":times[(times.len()*95).div_ceil(100)-1],
            "max_ms":times.last().unwrap()
        });
        eprintln!("{metrics}");
        self.metrics.push(metrics);
        // Compare the exact #386 plate streams against the new geometry
        // at every source command, independent of the rendered camera.
        let original = Fit::guarded(fit.rig, pilot - 1);
        let initial = Fit::before_returns(fit.rig, pilot - 1);
        let exposure: Vec<Value> = path
            .iter()
            .map(|s| {
                let audit = visibility::measure(
                    &initial.world(&s.bones),
                    &original.world(&s.bones),
                    &fit.world(&s.bones),
                );
                let mut guard_gain = 0;
                let mut samples = 0;
                let mut gained = 0;
                for (direction, view) in audit["views"].as_object().unwrap() {
                    let count = view["samples"].as_u64().unwrap();
                    let old = view["before_rigid"].as_u64().unwrap();
                    let new = view["after_rigid"].as_u64().unwrap();
                    assert!(
                        new > old && new <= count,
                        "no gain at {} s in {direction}",
                        s.t
                    );
                    assert_eq!(view["uncovered"], 0);
                    let first = view["initial_rigid"].as_u64().unwrap();
                    assert!(first <= old);
                    if matches!(direction.as_str(), "+x" | "-x") {
                        assert!((old - first) * 10 >= count);
                    }
                    samples += count;
                    guard_gain += old - first;
                    gained += new - old;
                }
                assert!(guard_gain * 20 >= samples);
                assert!(
                    gained * 20 >= samples,
                    "less than 5 points gained at {} s",
                    s.t
                );
                audit
            })
            .collect();
        if std::env::var_os("AEGIS363_GAIT_OUT").is_some() {
            self.pilots
                .push(replay(fit, pilot - 1, path, lower, proofs.len()));
            self.traces.push(json!({
                "pilot":pilot,"decision":"verified","scale":fit.rig.scale,
                "triangles":fit.armor.each_ref().map(Vec::len),"skin_triangles":fit.skin.len(),
                "commands":path.iter().map(|s|(s.t,s.stage,s.phase)).collect::<Vec<_>>(),
                "exposure":exposure,"intervals":proofs
            }));
        }
    }

    pub fn save(self) {
        if let Some(dir) = std::env::var_os("AEGIS363_GAIT_OUT") {
            assert_eq!(self.pilots.len(), 2);
            let dir = Path::new(&dir);
            fs::create_dir_all(dir).unwrap();
            let replay =
                serde_json::to_vec(&json!({"pilots":self.pilots,"coverage":coverage::spec()}))
                    .unwrap();
            fs::write(dir.join("gait-replay.json"), &replay).unwrap();
            let trace = json!({
                "replay_sha256":format!("{:x}", Sha256::digest(&replay)),
                "version":"aegis363.gait.v4","baseline":"#386","coverage":coverage::spec(),"digests":DIGESTS,"armor_units":NAMES,"skin_unit":17,
                "gap_order":neighbors::names(),"required_gap_mm":GAP,"armor_thickness_mm":1.,
                "interpolation":"linear pelvis, absolute shortest-arc SLERP, forward kinematics, linear blend skin",
                "pilots":self.traces
            });
            let field = |path: &str, key: &str| {
                fs::read_to_string(path).ok().and_then(|s| {
                    s.lines().find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        (name.trim() == key).then(|| value.trim().to_owned())
                    })
                })
            };
            let metrics = json!({"host":std::env::consts::OS,"arch":std::env::consts::ARCH,
                "cpu":field("/proc/cpuinfo","model name"), "peak_rss":field("/proc/self/status","VmHWM"),
                "pilots":self.metrics});
            for (name, value) in [("gait-trace", trace), ("gait-metrics", metrics)] {
                fs::write(
                    dir.join(format!("{name}.json")),
                    serde_json::to_vec(&value).unwrap(),
                )
                .unwrap();
            }
        }
    }
}
