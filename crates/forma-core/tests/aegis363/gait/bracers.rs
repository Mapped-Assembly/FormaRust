//! Extend the original arm returns along their free edges. The profiles
//! are in standing millimetres for the +X arm, reflected for the other arm.
use crate::{Tri, V};

/// Join two equal-length contours with a strip of rigid quads.
fn strip<const N: usize>(out: &mut Vec<Tri>, a: [V; N], b: [V; N], reverse: bool) {
    for i in 0..N - 1 {
        let mut faces = [[a[i], a[i + 1], b[i + 1]], [a[i], b[i + 1], b[i]]];
        if reverse {
            for face in &mut faces {
                face.swap(1, 2);
            }
        }
        out.extend(faces);
    }
}

pub(super) fn add(pilot: usize, unit: usize, mesh: &[Tri]) -> Vec<Tri> {
    let arm = match unit {
        8..=10 => unit,
        14..=16 => unit - 6,
        _ => return vec![],
    };
    // Bottom and top contours from the nose through the fold to the rear.
    // Reuse the exact vertices of the last two quads in returns::add.
    let rim = &mesh[mesh.len() - 4..];
    let bottom = [rim[0][0], rim[0][1], rim[2][1]];
    let top = [rim[1][2], rim[0][2], rim[2][2]];
    let mirror = |[x, y, z]: V| [if unit == arm { x } else { -x }, y, z];
    let [low, high] = match (arm, pilot) {
        (8, 0) => [
            [[416., 1320., 130.], [428., 1250., 15.], [420., 1220., -61.]],
            [[409., 1560., 146.], [412., 1575., 35.], [405., 1550., -60.]],
        ],
        (8, 1) => [
            [[406., 1214., 125.], [414., 1160., 15.], [402., 1120., -54.]],
            [[396., 1440., 142.], [400., 1456., 35.], [397., 1432., -50.]],
        ],
        (9, 0) => [
            [[450., 944., 108.], [454., 942., 49.], [448., 944., -13.]],
            [[460., 1060., 74.], [469., 1105., 26.], [459., 1100., -43.]],
        ],
        (9, 1) => [
            [[421., 893., 100.], [426., 891., 45.], [417., 895., -10.]],
            [[435., 977., 70.], [440., 1004., 25.], [431., 1012., -40.]],
        ],
        (10, 0) => [
            [[465., 716., 164.], [470., 710., 85.], [463., 716., 3.]],
            [[465., 914., 165.], [470., 931., 85.], [465., 913., 3.]],
        ],
        (10, 1) => [
            [[421., 674., 157.], [427., 664., 82.], [418., 672., 3.]],
            [[421., 859., 160.], [427., 863., 85.], [419., 856., 3.]],
        ],
        _ => unreachable!(),
    }
    .map(|contour| contour.map(mirror));
    let mut out = Vec::with_capacity(12);
    strip(&mut out, bottom, low, true);
    strip(&mut out, top, high, false);
    match arm {
        8 => {
            // Turn over the top of the shoulder, clear of the collar.
            let cap = [
                [[219., 1610., 110.], [222., 1622., 28.], [219., 1608., -53.]],
                [[209., 1480., 103.], [214., 1488., 28.], [209., 1470., -42.]],
            ][pilot];
            strip(&mut out, high, cap.map(mirror), false);
        }
        9 => {
            // Fold toward the rear along the outside of the forearm.
            // Leave the inside of the elbow open for sprint flexion.
            let [crease, end] = [
                [
                    [[454., 1068., -38.], [451., 959., -38.]],
                    [[456., 1130., -88.], [448., 956., -85.]],
                ],
                [
                    [[427., 968., -36.], [423., 901., -35.]],
                    [[430., 1025., -77.], [420., 904., -73.]],
                ],
            ][pilot]
                .map(|edge| edge.map(mirror));
            strip(&mut out, [top[2], bottom[2]], crease, false);
            strip(&mut out, crease, end, false);
        }
        10 => {
            // Fold beneath the glove, leaving the thigh swing path free.
            let cap = [
                [[352., 655., 159.], [345., 649., 84.], [352., 655., 3.]],
                [[330., 620., 157.], [326., 611., 81.], [330., 620., 3.]],
            ][pilot];
            strip(&mut out, low, cap.map(mirror), true);
        }
        _ => unreachable!(),
    }
    out
}
