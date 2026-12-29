//! Synthetic observations exercise rejection edges. CI separately requires both live solves.
use super::*;
use crate::observation::{Capabilities, FrameMapping, ObjectObservation, ObservationIdentity};
use std::f64::consts::FRAC_1_SQRT_2;

fn initial() -> Observation {
    let mut objects = BTreeMap::new();
    for (name, pos, size) in [
        ("bed", [0.245, 0.003, 0.], [0.14, 0.08, 0.016]),
        ("blank", [0.245, 0.022, 0.], [0.038, 0.032, 0.012]),
        ("stop-A", [0.13, 0.026, -0.108], [0.036, 0.052, 0.043]),
        ("stop-B", [0.13, 0.026, 0.108], [0.036, 0.052, 0.043]),
    ] {
        objects.insert(
            name.to_string(),
            ObjectObservation {
                name: name.into(),
                asset_id: format!("{name}-asset"),
                source_digest: name.into(),
                asset_version: None,
                cloud_version_id: None,
                dimensions_xyz_m: size,
                body_origin_scene_m: Some(pos),
                rotation_scene_xyzw: Some([-FRAC_1_SQRT_2, 0., 0., FRAC_1_SQRT_2]),
                linear_speed_m_s: Some(0.),
                angular_speed_rad_s: Some(0.),
            },
        );
    }
    Observation {
        version: 1,
        identity: ObservationIdentity {
            epoch: "gantry".into(),
            runtime_revision: 0,
            scene_revision: 0,
            configuration_sha256: "a".repeat(64),
        },
        scene_id: "twin-stop-locator".into(),
        source: "simulated_feedback",
        time_s: 0.,
        frame: FrameMapping {
            model_frame: "model".into(),
            scene_frame: "scene".into(),
            rotation: [[1., 0., 0.], [0., 0., 1.], [0., -1., 0.]],
            translation_m: [0.; 3],
        },
        axes: BTreeMap::new(),
        objects,
        normal_force_n: BTreeMap::new(),
        tcp_scene_m: Some([0.277, 0.107, 0.]),
        tcp_rotation_scene_xyzw: None,
        gripper: BTreeMap::new(),
        grasped_object: None,
        grasp_hold: None,
        gripper_contact_force_n: BTreeMap::from([
            ("stop-A".into(), Some([0.; 2])),
            ("stop-B".into(), Some([0.; 2])),
        ]),
        contact_pairs: Some(vec![]),
        contact_pair_force_n: Some(vec![]),
        capabilities: Capabilities {
            read_tools: vec![],
            motion_tools: vec![],
        },
    }
}

// Deliberately reverse the nominal assignment. A part name cannot select the loaded stop.
fn trial(change: impl Fn(&mut Observation, usize)) -> Trial {
    let mut frame = initial();
    let mut trial = Trial::new(frame.clone()).unwrap();
    for (op, first, last) in [
        ("set_gripper", 1, 1),
        ("wait", 2, 31),
        ("move_end_effector", 32, 32),
        ("wait", 33, 62),
    ] {
        let auth = json!({"expected_revision":frame.identity.runtime_revision,"epoch":"gantry"});
        let command = if op == "wait" {
            json!({"op":op,"expected_revision":frame.identity.runtime_revision,"epoch":"gantry","seconds":0.6})
        } else {
            json!({"op":op,"action":auth,"position_scene_m":[0.051,0.12,0]})
        };
        let mut samples = vec![];
        for i in first..=last {
            frame.time_s = i as f64 * 0.02;
            frame.identity.runtime_revision = i as u64 * 10;
            for (id, x) in [("stop-A", 0.277), ("stop-B", 0.213)] {
                frame.objects.get_mut(id).unwrap().body_origin_scene_m =
                    Some([x, if i == 1 { 0.095 } else { 0.032 }, 0.]);
                frame
                    .gripper_contact_force_n
                    .insert(id.into(), Some([if i == 1 { 1. } else { 0. }; 2]));
            }
            if i == 2 {
                frame.contact_pairs = Some(vec![
                    ["bed_deck".into(), "stop-A_key".into()],
                    ["bed_deck".into(), "stop-B_key".into()],
                    ["land".into(), "spacer".into()],
                ]);
                frame.contact_pair_force_n = Some(vec![0.3924, 0.3924, 0.19]);
            }
            if i == 32 {
                frame.tcp_scene_m = Some([0.051, 0.12, 0.]);
                frame.objects.get_mut("blank").unwrap().body_origin_scene_m =
                    Some([0.247, 0.022, 0.]);
                frame
                    .contact_pairs
                    .as_mut()
                    .unwrap()
                    .push(["spacer".into(), "stop-A_jaw".into()]);
                frame.contact_pair_force_n.as_mut().unwrap().push(0.55);
            }
            let mut sample = frame.clone();
            change(&mut sample, i);
            samples.push(sample);
        }
        trial.record(&command, &samples);
    }
    trial
}

#[test]
fn locator_uses_measured_assignment_and_expires_at_next_revision() {
    let t = trial(|_, _| {});
    let verdict = t.verdict(620);
    assert_eq!(verdict["status"], "passed", "{verdict}");
    assert_eq!(verdict["loaded_stop"], "stop-A");
    assert_eq!(verdict["samples"], 31);
    assert_eq!(verdict["assembly_evidence"]["samples"], 26);
    assert_eq!(t.verdict(621)["status"], "inconclusive");
}

#[test]
fn locator_rejects_a_single_invalid_release_or_load_frame() {
    type Change = fn(&mut Observation);
    let cases: [(usize, Change); 13] = [
        (1, |s| {
            s.gripper_contact_force_n
                .insert("stop-A".into(), Some([0., 1.]));
        }),
        (15, |s| {
            s.gripper_contact_force_n
                .insert("stop-A".into(), Some([1., 0.]));
        }),
        (12, |s| s.tcp_scene_m = Some([0.277, 0.033, 0.])),
        (12, |s| {
            s.objects.get_mut("stop-A").unwrap().body_origin_scene_m = Some([0.276, 0.032, 0.])
        }),
        (15, |s| s.contact_pair_force_n.as_mut().unwrap()[0] = 0.01),
        (25, |s| {
            s.objects.get_mut("stop-B").unwrap().linear_speed_m_s = Some(0.02)
        }),
        (48, |s| s.identity.runtime_revision -= 10),
        (49, |s| s.time_s += 0.02),
        (51, |s| s.identity.epoch = "replacement".into()),
        (51, |s| {
            s.objects.get_mut("blank").unwrap().source_digest = "substitution".into()
        }),
        (52, |s| {
            s.objects.get_mut("blank").unwrap().rotation_scene_xyzw = Some([0.; 4])
        }),
        (53, |s| s.contact_pair_force_n = None),
        (53, |s| {
            s.contact_pairs.as_mut().unwrap()[0] = ["spacer".into(), "land".into()]
        }),
    ];
    for (i, (index, change)) in cases.into_iter().enumerate() {
        let t = trial(|s, j| {
            if j == index {
                change(s);
            }
        });
        assert_eq!(t.verdict(620)["status"], "inconclusive", "case {i}");
    }
}

#[test]
fn locator_distinguishes_unloaded_cable_from_measured_overtravel() {
    let weak = trial(|s, i| {
        if i >= 32 {
            s.tcp_scene_m = Some([0.13, 0.12, 0.]);
        }
    });
    assert_eq!(weak.verdict(620)["status"], "inconclusive");
    let slipped = trial(|s, i| {
        if i == 47 {
            s.objects.get_mut("blank").unwrap().body_origin_scene_m = Some([0.269, 0.022, 0.]);
        }
    });
    let verdict = slipped.verdict(620);
    assert_eq!(verdict["load_in_band"], false);
    assert_eq!(verdict["status"], "failed");
    assert_eq!(verdict["violations"], json!(["x_error_m"]));
}
