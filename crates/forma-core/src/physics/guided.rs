//! Shared checks for constrained, axis-aligned contact fixtures.
use super::{axis_aligned, Error, Value};

pub(super) fn vector(m: &Value, field: &str, index: usize, expected: [f64; 3]) -> bool {
    expected
        .iter()
        .enumerate()
        .all(|(i, &v)| m[field][3 * index + i] == v)
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Mask {
    kind: i64,
    affinity: i64,
}

impl Mask {
    pub(super) fn interacts(self, other: Self) -> bool {
        self.kind & other.affinity != 0 || self.affinity & other.kind != 0
    }
}

// MuJoCo tests either direction of the contact mask. Merge each body's
// collision boxes, skipping the unmasked visual geometry entirely.
pub(super) fn masks(m: &Value, count: usize, invalid: fn() -> Error) -> Result<Vec<Mask>, Error> {
    let mut masks = vec![Mask::default(); count];
    let owners = m["geom_bodyid"].as_array().ok_or_else(invalid)?;
    for (i, owner) in owners.iter().enumerate() {
        let kind = m["geom_contype"][i].as_i64().ok_or_else(invalid)?;
        let affinity = m["geom_conaffinity"][i].as_i64().ok_or_else(invalid)?;
        if kind == 0 && affinity == 0 {
            continue;
        }
        if m["geom_type"][i] != 6 || !axis_aligned(m, "geom_quat", i)? {
            return Err(invalid());
        }
        let mask = masks
            .get_mut(owner.as_u64().ok_or_else(invalid)? as usize)
            .ok_or_else(invalid)?;
        mask.kind |= kind;
        mask.affinity |= affinity;
    }
    Ok(masks)
}
