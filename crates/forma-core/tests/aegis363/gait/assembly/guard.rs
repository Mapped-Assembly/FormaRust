//! The scene guard owns the panel/obstacle decision. Check the accepted
//! motion against the rest of the cell and independently verify every pair.
use super::super::{independent::rigid_gap, GAP};
use crate::{
    geometry::{area, sub},
    Tri, V,
};
use forma_core::non_penetration::sweep::{verify_shell_sweep, ShellRule, ShellSegment, Stats};
use serde_json::{json, Value};
use std::{array::from_fn, collections::BTreeMap};

type Track<'a> = [&'a [Tri]; 2];

const ROUNDING: f64 = 1e-7;

struct Sweep {
    axes: [[f64; 2]; 3],
    travel: f64,
}

fn norm(p: V) -> f64 {
    p.into_iter().map(|x| x * x).sum::<f64>().sqrt()
}

impl Sweep {
    /// This fixture issues translations only. Validate even the shells that
    /// never enter the narrow phase. Every vertex must have the same motion
    /// within rounding. Neither an empty shell nor a collapsed face is clear.
    fn new([a, b]: Track<'_>) -> Result<Self, String> {
        if a.is_empty() || a.len() != b.len() || a.len() > 32768 {
            return Err("invalid shell size".into());
        }
        let translation = sub(b[0][0], a[0][0]);
        let mut axes = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
        let mut travel = 0.0_f64;
        for (&start, &end) in a.iter().zip(b) {
            for (p, q) in start.into_iter().zip(end) {
                let d = sub(q, p);
                if !(0.0..=1e6).contains(&norm(p))
                    || !(0.0..=1e6).contains(&norm(q))
                    || norm(sub(d, translation)) > 1e-8
                {
                    return Err("invalid translation or coordinates".into());
                }
                travel = travel.max(norm(d));
                for k in 0..3 {
                    axes[k][0] = axes[k][0].min(p[k]).min(q[k]);
                    axes[k][1] = axes[k][1].max(p[k]).max(q[k]);
                }
            }
            // Each edge varies by <= 2e-8 mm. The extra 1e-6 mm altitude
            // margin covers that variation throughout the linear stroke.
            let edge = (0..3)
                .map(|i| norm(sub(start[i], start[(i + 1) % 3])))
                .fold(0., f64::max);
            if 2. * area(start) <= edge * (3e-6 + edge * 2e-10) {
                return Err("degenerate shell face".into());
            }
        }
        Ok(Self { axes, travel })
    }

    /// The union of endpoint bounds encloses all vertex chords and their
    /// convex combinations. A single separating axis suffices for the
    /// entire stroke, even when intermediate proof spans would be long.
    fn gap(&self, other: &Self, radii: f64) -> f64 {
        self.axes
            .iter()
            .zip(other.axes)
            .map(|(a, b)| (a[0] - b[1]).max(b[0] - a[1]))
            .fold(0., f64::max)
            - radii
            - ROUNDING
    }
}

fn sample([a, b]: Track<'_>, u: f64) -> Vec<Tri> {
    a.iter()
        .zip(b)
        .map(|(p, q)| from_fn(|i| from_fn(|j| p[i][j] + u * (q[i][j] - p[i][j]))))
        .collect()
}

pub(super) fn check(
    stationary: &[(String, Vec<Tri>, f64)],
    panel: Track<'_>,
    obstacle: Track<'_>,
) -> Result<Value, String> {
    // Retain the shared shell sweep's total endpoint vertex budget.
    let faces = panel[0].len()
        + obstacle[0].len()
        + stationary.iter().map(|(_, t, _)| t.len()).sum::<usize>();
    if stationary.is_empty() || faces > 2_000_000 / 6 {
        return Err("invalid assembly shell set".into());
    }
    let sweeps = [Sweep::new(panel)?, Sweep::new(obstacle)?];
    // Independent proofs cover the original interval, including both ends.
    let panel_obstacle =
        rigid_gap(panel, obstacle, 1.).map_err(|e| format!("panel_obstacle: {e}"))?;
    let moving = [("panel", panel), ("obstacle", obstacle)];
    let mut pairs = Vec::new();
    let mut lower = BTreeMap::new();
    let mut work = BTreeMap::<String, Stats>::new();
    let mut nearby = Vec::new();
    let mut active = [false; 2];
    for (id, triangles, radius) in stationary {
        if id.trim().is_empty()
            || id.len() + "obstacle_".len() > 512
            || matches!(id.as_str(), "panel" | "obstacle")
            || !(0.0..=1e6).contains(radius)
        {
            return Err(format!("invalid stationary shell {id}"));
        }
        let fixed = Sweep::new([triangles; 2]).map_err(|e| format!("{id}: {e}"))?;
        let mut needed = false;
        for (k, (name, track)) in moving.into_iter().enumerate() {
            let key = format!("{name}_{id}");
            let pad = 0.5 + radius;
            let lower_bound = sweeps[k].gap(&fixed, pad);
            let gap = if lower_bound > GAP {
                work.insert(
                    key.clone(),
                    Stats {
                        rules: 1,
                        possible_pairs: (track[0].len() * triangles.len()) as u64,
                        max_vertex_travel_mm: sweeps[k].travel,
                        ..Stats::default()
                    },
                );
                lower_bound
            } else {
                // Inconclusive boxes must pass both continuous checks.
                active[k] = true;
                needed = true;
                pairs.push((key.clone(), name, id));
                rigid_gap(track, [triangles; 2], pad).map_err(|e| format!("{key}: {e}"))?
            };
            if lower.insert(key, gap).is_some() {
                return Err(format!("duplicate stationary shell {id}"));
            }
        }
        if needed {
            nearby.push(ShellSegment {
                id,
                start_mm: triangles,
                end_mm: triangles,
                radius_mm: *radius,
                error_mm: 0.,
            });
        }
    }
    let rules: Vec<_> = pairs
        .iter()
        .map(|(id, a, b)| ShellRule {
            id,
            a,
            b,
            required_gap_mm: GAP,
        })
        .collect();

    // Long translations inflate the swept BVH midpoint balls. Bound each
    // proof span to 160 mm, retaining M2's normal work limits. No substep
    // is a state change. Any failure vetoes the entire command.
    let travel = (0..2)
        .filter(|&k| active[k])
        .map(|k| sweeps[k].travel)
        .fold(0., f64::max);
    let steps = (travel / 160.).ceil().max(1.) as usize;
    let mut start = moving.map(|(_, [a, _])| a.to_vec());
    for i in 1..=steps {
        if rules.is_empty() {
            break;
        }
        let end = moving.map(|(_, track)| {
            if i == steps {
                track[1].to_vec()
            } else {
                sample(track, i as f64 / steps as f64)
            }
        });
        let mut bodies = nearby.clone();
        for (k, (id, _)) in moving.iter().enumerate() {
            if !active[k] {
                continue;
            }
            bodies.push(ShellSegment {
                id,
                start_mm: &start[k],
                end_mm: &end[k],
                radius_mm: 0.5,
                // Only linear motion. Cover rounding at subdivision boundaries.
                error_mm: if steps > 1 { ROUNDING } else { 0. },
            });
        }
        for (id, s) in
            verify_shell_sweep(&bodies, &rules).map_err(|e| format!("span {i}: {e:?}"))?
        {
            let total = work.entry(id).or_default();
            total.max_vertex_travel_mm += s.max_vertex_travel_mm;
            total.rules += s.rules;
            total.possible_pairs += s.possible_pairs;
            total.node_visits += s.node_visits;
            total.candidates += s.candidates;
            total.queries += s.queries;
            total.replay_checks += s.replay_checks;
        }
        start = end;
    }
    if lower.len() != 2 * stationary.len() || !work.keys().eq(lower.keys()) {
        return Err("incomplete cell guard evidence".into());
    }
    Ok(
        json!({"work":work,"substeps":steps,"gap_lower_mm":lower,"panel_obstacle_mm":panel_obstacle}),
    )
}

#[test]
fn a_withdrawing_stop_must_clear_the_pilot_between_clear_endpoints() {
    let face = |y| [[0., y, 0.], [20., y, 0.], [0., y, 20.]];
    let skin = [("skin".into(), vec![face(0.)], 0.)];
    let panel = [face(-500.)];
    let start = [face(-200.)];
    let end = [face(600.)];
    for stop in [&start, &end] {
        check(&skin, [&panel; 2], [stop; 2]).unwrap();
    }
    let err = check(&skin, [&panel; 2], [&start, &end]).unwrap_err();
    assert!(err.contains("obstacle_skin"));
}

#[test]
fn swept_bounds_skip_only_the_pairs_they_certify() {
    let face = |z| [[0., 0., z], [30., 0., z], [0., 30., z]];
    let panel = [face(0.)];
    let stop = [face(100.)];
    let end = [face(4100.)];
    // The skin triangle is disjoint along the diagonal, but the axis
    // bounds overlap. This pair must still enter the shared verifier.
    let skin = [[12., 30., 0.], [30., 12., 0.], [30., 30., 0.]];
    let fixed = [
        ("skin".into(), vec![skin], 0.),
        ("staged".into(), vec![face(-4.), face(-20.)], 0.5),
    ];
    let proof = check(&fixed, [&panel; 2], [&stop, &end]).unwrap();
    let work = &proof["work"];
    assert_eq!(work.as_object().unwrap().len(), 4);
    assert!(work["panel_skin"]["node_visits"].as_u64().unwrap() > 0);
    assert_eq!(work["obstacle_skin"]["node_visits"], 0);
    assert_eq!(work["panel_staged"]["possible_pairs"], 2);
    assert_eq!(work["obstacle_staged"]["max_vertex_travel_mm"], 4000.);
    assert_eq!(proof["substeps"], 1);
    assert_eq!(proof["gap_lower_mm"]["panel_staged"], 3. - ROUNDING);
    // Remove the final millimetre and this axis no longer proves the gap.
    let touching = [("staged".into(), vec![face(-3.)], 0.5)];
    assert!(check(&touching, [&panel; 2], [&stop, &end]).is_err());
}

#[test]
fn distant_invalid_shells_cannot_pass_by_separation() {
    let face = |z| [[0., 0., z], [10., 0., z], [0., 10., z]];
    let panel = [face(0.)];
    let stop = [face(100.)];
    for mesh in [vec![], vec![face(f64::NAN)], vec![[[0., 0., -10.]; 3]]] {
        let invalid = [("skin".into(), mesh, 0.)];
        assert!(check(&invalid, [&panel; 2], [&stop; 2]).is_err());
    }
    let valid = [("skin".into(), vec![face(-10.)], 0.)];
    let mut inverted = stop;
    inverted[0].swap(1, 2);
    assert!(check(&valid, [&panel; 2], [&stop, &inverted]).is_err());
}
