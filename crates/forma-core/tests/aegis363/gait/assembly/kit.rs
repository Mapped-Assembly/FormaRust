//! Standing rig, staged panels and the accumulated installation state.
//! Everything here is in world millimetres. Only the active panel and
//! stop may move during a stroke; the others stay on carriers or mounts.
use super::{
    super::{fit::scaled, Fit},
    cell::{shift, Workpiece},
    flat, pose,
};
use crate::{Rig, Tri, V};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

// The chest back covers the rear shoulders and collar, so install it last.
pub(super) const UNITS: [(&str, usize); 17] = [
    ("boot-pos", 7),
    ("boot-neg", 13),
    ("shin-pos", 6),
    ("shin-neg", 12),
    ("thigh-pos", 5),
    ("thigh-neg", 11),
    ("pelvis", 0),
    ("glove-pos", 10),
    ("glove-neg", 16),
    ("forearm-pos", 9),
    ("forearm-neg", 15),
    ("shoulder-pos", 8),
    ("shoulder-neg", 14),
    ("helmet", 4),
    ("collar", 3),
    ("spine", 1),
    ("chest", 2),
];
pub(super) const HIGH: f64 = 2100.;

pub(super) struct Kit {
    pub pilot: usize,
    skin: Vec<Tri>,
    whole: BTreeMap<String, Vec<Tri>>,
    panels: BTreeMap<String, Vec<Tri>>,
}

pub(super) struct Rack {
    pub offsets: BTreeMap<String, V>,
    pub seated: BTreeSet<String>,
    pub locks: Vec<String>,
    pub stop: V,
    pub revision: u64,
}

impl Rack {
    pub fn new() -> Self {
        let mut offsets = BTreeMap::new();
        for (unit, _) in UNITS {
            let distance = 850.;
            for (side, sign) in [("front", 1.), ("rear", -1.)] {
                offsets.insert(format!("{unit}-{side}"), [0., 0., sign * distance]);
            }
        }
        Self {
            offsets,
            seated: BTreeSet::new(),
            locks: vec![],
            stop: [0., HIGH, 0.],
            revision: 1,
        }
    }
}

impl Kit {
    pub fn new(rig: &Rig, pilot: usize) -> Self {
        let bones = pose(&rig.joints, pilot, "stand", 0.);
        let fit = Fit::new(rig, pilot);
        let mut full = fit.world(&bones);
        let mut whole = BTreeMap::new();
        let mut panels = BTreeMap::new();
        for (unit, k) in UNITS {
            whole.insert(unit.to_owned(), std::mem::take(&mut full[k]));
        }
        for (side, front) in [("front", true), ("rear", false)] {
            let mut half = Fit::half(rig, pilot, front).world(&bones);
            for (unit, k) in UNITS {
                panels.insert(format!("{unit}-{side}"), std::mem::take(&mut half[k]));
            }
        }
        let skin: Vec<_> = rig
            .skin
            .faces
            .iter()
            .map(|f| f.map(|i| scaled(rig.vertex(&bones, i), 100.)))
            .collect();
        assert_eq!(skin.len(), 26756);
        assert_eq!(
            skin, full[17],
            "installation and gait must use the same skin"
        );
        assert_eq!(panels.len(), 34);
        assert_eq!(whole.len(), 17);
        for (name, _) in UNITS {
            let front = &panels[&format!("{name}-front")];
            let rear = &panels[&format!("{name}-rear")];
            assert!(front.iter().chain(rear).eq(&whole[name]));
        }
        Self {
            pilot: pilot + 1,
            skin,
            whole,
            panels,
        }
    }

    pub fn replay(&self, runs: Vec<Value>) -> Value {
        let panels: BTreeMap<_, _> = self
            .panels
            .iter()
            .map(|(name, t)| (name, flat(t)))
            .collect();
        json!({"skin":flat(&self.skin),"panels":panels,"runs":runs})
    }

    /// Stage a single stroke with all other surfaces present exactly once.
    /// An already seated mate, when present, is last for the join proof.
    pub fn workpiece<'a>(&'a self, rack: &Rack, unit: &str, side: &str) -> Workpiece<'a> {
        let serial = |name: &str| format!("P{:02}-{name}", self.pilot);
        let key = format!("{unit}-{side}");
        let mate = format!("{unit}-{}", if side == "front" { "rear" } else { "front" });
        assert!(!rack.seated.contains(&key));
        let mut stationary = vec![(
            "skin".to_owned(),
            self.skin.clone(),
            super::super::coverage::OUTER,
        )];
        for (u, _) in UNITS {
            if rack.locks.iter().any(|name| name == u) {
                stationary.push((serial(u), self.whole[u].clone(), 0.5));
            } else if u != unit {
                for s in ["front", "rear"] {
                    let name = format!("{u}-{s}");
                    stationary.push((
                        serial(&name),
                        shift(&self.panels[&name], rack.offsets[&name]),
                        0.5,
                    ));
                }
            }
        }
        let second = rack.seated.contains(&mate);
        assert_eq!(second, rack.offsets[&mate] == [0.; 3]);
        stationary.push((
            serial(&mate),
            shift(&self.panels[&mate], rack.offsets[&mate]),
            0.5,
        ));
        assert_eq!(stationary.len(), 34 - rack.locks.len());
        let moving = &self.panels[&key];
        let sign = if side == "front" { 1. } else { -1. };
        let compare = |a: &&V, b: &&V| (sign * a[2]).total_cmp(&(sign * b[2]));
        let points = moving.iter().flatten();
        let &[x, y, z] = points.clone().min_by(compare).unwrap();
        Workpiece {
            panel: serial(&key),
            first: serial(&mate),
            key,
            unit: unit.into(),
            second,
            sign,
            moving,
            locked: &self.whole[unit],
            stationary,
            grip: *points.max_by(compare).unwrap(),
            // The leading vertex projects into the stop at the first limit.
            block: [x, y, z + sign * 350.],
            obstacle: crate::sweep::box_mesh([-40., -32., -10.], [40., 32., 10.]),
        }
    }
}
