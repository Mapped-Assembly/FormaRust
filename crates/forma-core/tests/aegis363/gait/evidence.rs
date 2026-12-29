//! Keep replay inputs and non-deterministic performance data out of the
//! decision trace. Only publish results after both pilots have passed.
use super::{
    fit::{scaled, Fit},
    sequence::Sample,
    Proof, GAP, PROTECTED,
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

fn replay(fit: &Fit, path: &[Sample], gap: f64, intervals: usize) -> Value {
    let mm = 100. * fit.rig.scale;
    let skin = &fit.rig.skin;
    // Remap only recorded vertices. The central liner is context, disjoint
    // from the complete set of arm-influenced faces used for clearance.
    let mut remap = vec![None; skin.points.len()];
    let mut points = Vec::new();
    let mut bones = Vec::new();
    let mut weights = Vec::new();
    let mut remap_vertex = |&v: &usize| {
        *remap[v].get_or_insert_with(|| {
            let id = points.len() / 3;
            points.extend(scaled(skin.points[v], mm));
            bones.extend_from_slice(&skin.bones[4 * v..4 * v + 4]);
            weights.extend_from_slice(&skin.weights[4 * v..4 * v + 4]);
            id
        })
    };
    let indices: Vec<_> = fit.skin.iter().flatten().map(&mut remap_vertex).collect();
    let mut protected = vec![false; skin.faces.len()];
    for (i, _) in fit.rig.arm_skin() {
        protected[i] = true;
    }
    let torso: Vec<_> = skin
        .faces
        .iter()
        .enumerate()
        .filter(|(i, f)| {
            !protected[*i]
                && f.iter().any(|&v| {
                    (4 * v..4 * v + 4)
                        .any(|k| skin.weights[k] > 0. && (1..=3).contains(&skin.bones[k]))
                })
        })
        .flat_map(|(_, f)| f)
        .map(remap_vertex)
        .collect();
    let armor: Vec<_> = fit
        .armor
        .iter()
        .map(|group| {
            group
                .iter()
                .flatten()
                .flat_map(|&p: &V| scaled(p, mm))
                .collect::<Vec<_>>()
        })
        .collect();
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
        "skin":{"positions":points,"weights":weights,"bones":bones,"indices":indices,"torso":torso},
        "armor":armor,"frames":frames,"gap_mm":gap,"intervals":intervals
    })
}

impl Evidence {
    pub fn record(&mut self, fit: &Fit, path: &[Sample], proofs: &[Proof], mut times: Vec<f64>) {
        let pilot = self.metrics.len() + 1;
        let lower = proofs
            .iter()
            .flat_map(|p| p.gap_lower_mm)
            .fold(f64::INFINITY, f64::min);
        let all = || proofs.iter().flat_map(|p| p.work.values());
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
        if std::env::var_os("AEGIS363_GAIT_OUT").is_some() {
            self.pilots.push(replay(fit, path, lower, proofs.len()));
            self.traces.push(json!({
                "pilot":pilot,"decision":"verified","scale":fit.rig.scale,
                "triangles":fit.armor.each_ref().map(Vec::len),"skin_triangles":fit.skin.len(),
                "commands":path.iter().map(|s|(s.t,s.stage,s.phase)).collect::<Vec<_>>(),
                "intervals":proofs
            }));
        }
    }

    pub fn save(self) {
        if let Some(dir) = std::env::var_os("AEGIS363_GAIT_OUT") {
            assert_eq!(self.pilots.len(), 2);
            let dir = Path::new(&dir);
            fs::create_dir_all(dir).unwrap();
            let pairs: Vec<_> = PROTECTED[..7]
                .iter()
                .flat_map(|a| {
                    PROTECTED[7..]
                        .iter()
                        .map(move |b| format!("u{a:02}_u{b:02}"))
                })
                .collect();
            let replay = serde_json::to_vec(&json!({"pilots":self.pilots})).unwrap();
            fs::write(dir.join("gait-replay.json"), &replay).unwrap();
            let trace = json!({
                "replay_sha256":format!("{:x}", Sha256::digest(&replay)),
                "version":"aegis363.gait.v1","digests":DIGESTS,"armor_units":NAMES,"skin_unit":17,
                "gap_order":pairs,"required_gap_mm":GAP,"armor_thickness_mm":1.,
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
