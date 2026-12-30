//! Every unordered pair of 17 locked units and the complete skin.
//! A partial suit uses the same unit numbers and its actual panel geometry.
use super::{
    coverage::{complete, FACES, INNER, OUTER},
    independent, Endpoint, Proof, GAP,
};
use forma_core::non_penetration::sweep::{verify_complete_shell_sweep, ShellRule, ShellSegment};
use std::array::from_fn;

pub(super) fn pairs() -> impl Iterator<Item = (usize, usize)> {
    (0..17).flat_map(|a| (a + 1..18).map(move |b| (a, b)))
}

pub(super) fn names() -> Vec<String> {
    pairs().map(|(a, b)| format!("u{a:02}_u{b:02}")).collect()
}

pub(super) fn verify(a: &Endpoint, b: &Endpoint, error: [f64; 18]) -> Result<Proof, String> {
    if !complete(a.mesh[17].len(), INNER, OUTER) || b.mesh[17].len() != FACES {
        return Err("incomplete pilot surface".into());
    }
    let ids: [String; 18] = from_fn(|i| format!("unit{i:02}"));
    let shells: [ShellSegment; 18] = from_fn(|i| ShellSegment {
        id: &ids[i],
        start_mm: &a.mesh[i],
        end_mm: &b.mesh[i],
        radius_mm: if i == 17 { OUTER } else { 0.5 },
        error_mm: error[i],
    });
    let names = names();
    let rules: Vec<_> = pairs()
        .zip(&names)
        .map(|((s, t), name)| ShellRule {
            id: name,
            a: &ids[s],
            b: &ids[t],
            required_gap_mm: GAP,
        })
        .collect();
    if a.source_faces != b.source_faces {
        return Err("source inventory changed within the interval".into());
    }
    let inventory: [(&str, usize); 18] = from_fn(|i| (ids[i].as_str(), a.source_faces[i]));
    let work = verify_complete_shell_sweep(&inventory, &shells, &rules, GAP)
        .map_err(|e| format!("{e:?}"))?;
    let gap_lower_mm = independent::verify(&a.mesh, &b.mesh, &error)?;
    assert_eq!(work.len(), 136 + 17);
    assert_eq!(gap_lower_mm.len(), work.len());
    let mut skin_gap_lower_mm = [0.; 17];
    for (((s, t), name), &gap) in pairs().zip(&names).zip(&gap_lower_mm) {
        if t == 17 {
            // Material gap to the original zero-radius skin. Recover the
            // dilation exactly once, retaining the independent rounding pad.
            skin_gap_lower_mm[s] = gap + OUTER;
        }
        assert_eq!(
            work[name].possible_pairs,
            (a.mesh[s].len() * a.mesh[t].len()) as u64
        );
        assert!(
            gap.is_finite() && gap > GAP,
            "{name}: unproven material gap"
        );
    }
    Ok(Proof {
        interval_s: [a.t, b.t],
        error_mm: error,
        gap_lower_mm,
        skin_gap_lower_mm,
        work,
    })
}

/// Move one triangle while every other face stays fixed and clear.
fn moving_face(group: usize, x: f64) -> Endpoint {
    let face = |x, y: f64| [[x, y, 0.], [x, y + 1., 0.], [x, y, 1.]];
    let mut mesh = from_fn(|k| vec![face(20. * k as f64, 0.)]);
    mesh[17] = (1..=26756).map(|i| face(340., 3. * i as f64)).collect();
    *mesh[group].last_mut().unwrap() = face(x, 0.);
    Endpoint {
        t: x,
        source_faces: mesh.each_ref().map(Vec::len),
        bones: crate::pose(&crate::inputs().rigs[0].joints, 0, "stand", 0.),
        mesh,
    }
}

#[test]
fn skin_cannot_cross_the_chest_between_clear_endpoints() {
    let (a, mut b) = (moving_face(17, 32.5), moving_face(17, 47.5));
    for endpoint in [&a, &b] {
        let proof = verify(endpoint, endpoint, [0.; 18]).unwrap();
        assert_eq!(proof.work["u02_u17"].possible_pairs, 26756);
    }
    assert!(verify(&a, &b, [0.; 18]).is_err());
    // 7.5 mm leaves 2.5 mm beyond both material envelopes. Charging
    // a 0.6 mm skin deviation must invalidate even the stationary chord.
    let mut error = [0.; 18];
    error[17] = 0.6;
    assert!(verify(&a, &a, error).is_err());
    b.mesh[17].pop();
    assert!(verify(&b, &b, [0.; 18]).is_err());
}

#[test]
fn boot_cannot_pass_through_opposite_shin_between_ticks() {
    let (a, b) = (moving_face(7, 236.), moving_face(7, 244.));
    for endpoint in [&a, &b] {
        let proof = verify(endpoint, endpoint, [0.; 18]).unwrap();
        assert_eq!(proof.work["u07_u12"].possible_pairs, 1);
    }
    assert!(verify(&a, &b, [0.; 18])
        .err()
        .expect("crossing must fail")
        .contains("u07_u12"));
    assert!(independent::verify(&a.mesh, &b.mesh, &[0.; 18])
        .unwrap_err()
        .contains("pair 7/12"));
}

#[test]
fn armor_clear_of_bare_skin_can_still_hit_the_cover() {
    for x in [37., 33.] {
        let pose = moving_face(17, x);
        // A center spacing of 3 mm passes against the bare skin, while a
        // 7 mm spacing just reaches the strict limit with the layer present.
        assert!(40. - x - 0.5 > GAP);
        assert!(verify(&pose, &pose, [0.; 18]).is_err());
        assert!(independent::verify(&pose.mesh, &pose.mesh, &[0.; 18]).is_err());
    }
    let clear = moving_face(17, 32.9);
    let proof = verify(&clear, &clear, [0.; 18]).unwrap();
    assert!((6.599..6.601).contains(&proof.skin_gap_lower_mm[2]));
}
