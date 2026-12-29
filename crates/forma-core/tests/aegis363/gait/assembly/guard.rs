//! The scene guard owns the panel/obstacle decision. Check the accepted
//! motion against the rest of the cell and independently verify every pair.
use super::super::{independent::rigid_gap, GAP};
use crate::Tri;
use forma_core::non_penetration::sweep::{verify_shell_sweep, ShellRule, ShellSegment, Stats};
use serde_json::{json, Value};
use std::{array::from_fn, collections::BTreeMap};

type Track<'a> = [&'a [Tri]; 2];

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
    // Independent proofs cover the original interval, including both ends.
    let panel_obstacle =
        rigid_gap(panel, obstacle, 1.).map_err(|e| format!("panel_obstacle: {e}"))?;
    let moving = [("panel", panel), ("obstacle", obstacle)];
    let mut pairs = Vec::new();
    let mut lower = BTreeMap::new();
    for (id, triangles, radius) in stationary {
        for (name, track) in moving {
            let key = format!("{name}_{id}");
            let gap = rigid_gap(track, [triangles; 2], 0.5 + radius)
                .map_err(|e| format!("{key}: {e}"))?;
            lower.insert(key.clone(), gap);
            pairs.push((key, name, id));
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
    let travel = moving
        .iter()
        .flat_map(|(_, [a, b])| a.iter().flatten().zip(b.iter().flatten()))
        .map(|(p, q)| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt())
        .fold(0., f64::max);
    let steps = (travel / 160.).ceil().max(1.) as usize;
    let mut work = BTreeMap::<String, Stats>::new();
    let mut start = moving.map(|(_, [a, _])| a.to_vec());
    for i in 1..=steps {
        let end = moving.map(|(_, track)| {
            if i == steps {
                track[1].to_vec()
            } else {
                sample(track, i as f64 / steps as f64)
            }
        });
        let mut bodies: Vec<_> = stationary
            .iter()
            .map(|(id, t, r)| ShellSegment {
                id,
                start_mm: t,
                end_mm: t,
                radius_mm: *r,
                error_mm: 0.,
            })
            .collect();
        for (k, (id, _)) in moving.iter().enumerate() {
            bodies.push(ShellSegment {
                id,
                start_mm: &start[k],
                end_mm: &end[k],
                radius_mm: 0.5,
                // Only linear motion. Cover rounding at subdivision boundaries.
                error_mm: if steps > 1 { 1e-7 } else { 0. },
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
