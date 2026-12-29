//! Check the locked torso against itself and adjacent surfaces throughout gait.
use super::{
    fit::scaled, independent, verify_shell_sweep, Bones, Endpoint, Fit, ShellRule, ShellSegment,
    Stats, GAP, TORSO,
};
use crate::Tri;
use serde::Serialize;
use std::collections::BTreeMap;

const LINER: usize = 18;
// Pelvis, helmet, left and right thighs, and the central skin surface.
const ADJACENT: [usize; 5] = [0, 4, 5, 11, LINER];

pub(super) fn liner(fit: &Fit, bones: &Bones) -> Vec<Tri> {
    fit.rig
        .liner()
        .map(|face| face.map(|i| scaled(fit.rig.vertex(bones, i), 100.)))
        .collect()
}

#[derive(Serialize)]
pub(super) struct Proof {
    pub gap_lower_mm: BTreeMap<String, f64>,
    pub work: BTreeMap<String, Stats>,
}

pub(super) fn verify(a: &Endpoint, b: &Endpoint, error: &[f64; 18]) -> Result<Proof, String> {
    if a.liner.len() != 3316 || b.liner.len() != 3316 {
        return Err("incomplete torso liner".into());
    }
    let groups = [TORSO.as_slice(), &ADJACENT].concat();
    let ids: Vec<_> = groups.iter().map(|k| format!("u{k:02}")).collect();
    let shells: Vec<_> = groups
        .iter()
        .zip(&ids)
        .map(|(&k, id)| {
            // Fit::bounds includes both skin groups in the same LBS envelope.
            let (start, end, radius_mm, error_mm) = if k == LINER {
                (&a.liner, &b.liner, 0., error[17])
            } else {
                (&a.mesh[k], &b.mesh[k], 0.5, error[k])
            };
            ShellSegment {
                id,
                start_mm: start,
                end_mm: end,
                radius_mm,
                error_mm,
            }
        })
        .collect();
    // Each torso/torso combination once, plus every torso/neighbor pair.
    let mut pairs = Vec::new();
    for (i, &s) in shells[..TORSO.len()].iter().enumerate() {
        for &t in &shells[i + 1..] {
            pairs.push((format!("{}_{}", s.id, t.id), s, t));
        }
    }
    let rules: Vec<_> = pairs
        .iter()
        .map(|(id, s, t)| ShellRule {
            id,
            a: s.id,
            b: t.id,
            required_gap_mm: GAP,
        })
        .collect();
    let work = verify_shell_sweep(&shells, &rules).map_err(|e| format!("{e:?}"))?;
    if work.len() != 18 {
        return Err("incomplete torso sweep".into());
    }
    let mut gap_lower_mm = BTreeMap::new();
    for (id, s, t) in pairs {
        let count = (s.start_mm.len() * t.start_mm.len()) as u64;
        if work.get(&id).map(|w| w.possible_pairs) != Some(count) {
            return Err(format!("{id}: missing triangle pairs"));
        }
        let gap = independent::rigid_gap(
            [s.start_mm, s.end_mm],
            [t.start_mm, t.end_mm],
            s.radius_mm + t.radius_mm + s.error_mm + t.error_mm,
        )
        .map_err(|e| format!("{id}: {e}"))?;
        if !gap.is_finite() || gap <= GAP {
            return Err(format!("{id}: unproven material gap"));
        }
        gap_lower_mm.insert(id, gap);
    }
    Ok(Proof { gap_lower_mm, work })
}

#[test]
fn liner_cannot_cross_the_chest_between_clear_endpoints() {
    let face = |x, y: f64| [[x, y, 0.], [x, y + 1., 0.], [x, y, 1.]];
    let at = |x| Endpoint {
        t: x,
        bones: crate::pose(&crate::inputs().rigs[0].joints, 0, "stand", 0.),
        mesh: std::array::from_fn(|k| vec![face(10. * k as f64, 0.)]),
        liner: (0..3316).map(|i| face(x, 3. * i as f64)).collect(),
    };
    let (a, b) = (at(17.), at(23.));
    for endpoint in [&a, &b] {
        let proof = verify(endpoint, endpoint, &[0.; 18]).unwrap();
        assert!(proof.gap_lower_mm["u02_u18"] > GAP);
    }
    assert!(verify(&a, &b, &[0.; 18]).is_err());
    // A 3 mm standoff leaves 2.5 mm beyond the chest material. Charging
    // a 0.6 mm skin deviation must invalidate even the stationary chord.
    let mut error = [0.; 18];
    error[17] = 0.6;
    assert!(verify(&a, &a, &error).is_err());
}
