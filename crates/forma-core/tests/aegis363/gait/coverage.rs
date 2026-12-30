//! The pilot starts in a continuous flexible layer. Its occupied material
//! lies between two distance levels of the complete posed skin S(t).
//! Take the exterior of the inner offset (reachable from infinity without
//! crossing the inner offset). This avoids filling the pilot or double
//! counting overlapping patches near a joint.
//!
//! d(x,S) is 1-Lipschitz. Any ray from outside to any point on S must
//! cross both levels and hence at least OUTER - INNER mm of material.
//! For collision we conservatively charge the entire OUTER dilation, even
//! at folds. A triangle-pair certificate against that larger envelope
//! proves both armor/cover and armor/skin separation throughout the motion.
use super::GAP;
use serde_json::{json, Value};

pub(super) const INNER: f64 = 2.5;
pub(super) const OUTER: f64 = 4.5;
pub(super) const FACES: usize = 26_756;

pub(super) fn spec() -> Value {
    json!({"model":"exterior_skin_offset_v1","inner_mm":INNER,"outer_mm":OUTER,
        "thickness_mm":OUTER-INNER,"faces":FACES})
}

pub(super) fn complete(faces: usize, inner: f64, outer: f64) -> bool {
    faces == FACES && inner.is_finite() && inner > GAP && outer.is_finite() && outer - inner >= 2.
}

#[test]
fn cover_requires_every_face_a_standoff_and_two_mm_of_material() {
    assert!(complete(FACES, INNER, OUTER));
    assert!(!complete(FACES - 1, INNER, OUTER));
    assert!(!complete(FACES, GAP, OUTER));
    assert!(!complete(FACES, INNER, OUTER - 0.01));
    assert!(!complete(FACES, INNER, f64::INFINITY));
}
