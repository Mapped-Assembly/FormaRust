//! Shared checks for constrained, axis-aligned contact fixtures.
use super::{axis_aligned, number, owned_joints, Binding, Error, Value};

use std::collections::BTreeSet;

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
    contact_masks(m, count, None, invalid)
}

fn contact_masks(
    m: &Value,
    count: usize,
    tip: Option<usize>,
    invalid: fn() -> Error,
) -> Result<Vec<Mask>, Error> {
    let mut masks = vec![Mask::default(); count];
    let owners = m["geom_bodyid"].as_array().ok_or_else(invalid)?;
    for (i, owner) in owners.iter().enumerate() {
        let kind = m["geom_contype"][i].as_i64().ok_or_else(invalid)?;
        let affinity = m["geom_conaffinity"][i].as_i64().ok_or_else(invalid)?;
        if kind == 0 && affinity == 0 {
            continue;
        }
        let kind_expected = if tip.is_some_and(|body| owner == body) {
            2
        } else {
            6
        };
        if m["geom_type"][i] != kind_expected || !axis_aligned(m, "geom_quat", i)? {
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

pub(super) type Axis = [f64; 3];
pub(super) const X: Axis = [1., 0., 0.];
pub(super) const Y: Axis = [0., 1., 0.];
pub(super) const Z: Axis = [0., 0., 1.];
pub(super) const DOWN: Axis = [0., 0., -1.];

pub(super) struct Bank<'a> {
    m: &'a Value,
    names: &'a [Value],
    bindings: &'a [Binding],
    pub(super) masks: Vec<Mask>,
    claimed: BTreeSet<usize>,
    invalid: fn() -> Error,
    spindle: Option<usize>,
}

impl<'a> Bank<'a> {
    pub(super) fn new(
        m: &'a Value,
        bindings: &'a [Binding],
        invalid: fn() -> Error,
    ) -> Result<Self, Error> {
        Self::with_spindle(m, bindings, None, invalid)
    }

    pub(super) fn with_spindle(
        m: &'a Value,
        bindings: &'a [Binding],
        spindle: Option<&Value>,
        invalid: fn() -> Error,
    ) -> Result<Self, Error> {
        let names = m["body_names"].as_array().ok_or_else(invalid)?;
        if ["neq", "ntendon", "nmocap", "npair", "nexclude"]
            .iter()
            .any(|&k| m[k] != 0)
            || !vector(m, "gravity", 0, [0., 0., -9.81])
        {
            return Err(invalid());
        }
        let spindle = spindle
            .map(|id| names.iter().position(|n| n == id).ok_or_else(invalid))
            .transpose()?;
        Ok(Self {
            spindle,
            m,
            names,
            bindings,
            masks: contact_masks(m, names.len(), spindle, invalid)?,
            claimed: BTreeSet::new(),
            invalid,
        })
    }

    pub(super) fn base(&self, reference: &Value) -> Result<usize, Error> {
        let id = number(self.m, "body_parentid", self.body(reference)?)? as usize;
        if id >= self.names.len()
            || self.m["body_parentid"][id] != 0
            || !axis_aligned(self.m, "body_quat", id)?
        {
            return Err((self.invalid)());
        }
        Ok(id)
    }

    pub(super) fn complete(&self) -> bool {
        self.masks.iter().enumerate().all(|(i, &mask)| {
            self.claimed.contains(&i)
                || (mask == Mask::default() && owned_joints(self.m, i).next().is_none())
        })
    }

    pub(super) fn body(&self, name: &Value) -> Result<usize, Error> {
        self.names
            .iter()
            .position(|n| n == name)
            .filter(|i| *i > 0)
            .ok_or_else(self.invalid)
    }

    pub(super) fn targets(&self, id: usize) -> BTreeSet<usize> {
        self.masks
            .iter()
            .enumerate()
            .filter_map(|(i, &mask)| (i != id && self.masks[id].interacts(mask)).then_some(i))
            .collect()
    }

    pub(super) fn claim(
        &mut self,
        id: usize,
        parent: usize,
        axes: &[Axis],
        servo: Option<usize>,
    ) -> Result<(), Error> {
        self.member(id, parent, axes, servo, false)
    }

    // Only a breakaway guide has passive dry friction on its vertical joint.
    pub(super) fn breakaway(
        &mut self,
        id: usize,
        parent: usize,
        axes: &[Axis],
    ) -> Result<(), Error> {
        self.member(id, parent, axes, None, true)
    }

    fn member(
        &mut self,
        id: usize,
        parent: usize,
        axes: &[Axis],
        servo: Option<usize>,
        breakaway: bool,
    ) -> Result<(), Error> {
        let m = self.m;
        let joints = owned_joints(m, id).collect::<Vec<_>>();
        if id >= self.names.len()
            || !self.claimed.insert(id)
            || m["body_parentid"][id] != parent
            || !axis_aligned(m, "body_quat", id)?
            || joints.len() != axes.len()
            || (servo.is_none() && m["body_gravcomp"][id] != 0.)
        {
            return Err((self.invalid)());
        }
        for (j, &axis) in joints.into_iter().zip(axes) {
            let q = number(m, "jnt_qposadr", j)? as usize;
            let d = number(m, "jnt_dofadr", j)? as usize;
            let passive = servo.is_none();
            let piston = passive && axis == DOWN;
            let spring = number(m, "jnt_stiffness", j)?;
            let rest = number(m, "qpos_spring", q)?;
            let kind = if self.spindle == Some(id) { 3 } else { 2 };
            let friction = number(m, "dof_frictionloss", d)?;
            let valid_friction = if breakaway && axis == Z {
                friction > 0.
            } else {
                friction == 0.
            };
            if m["jnt_type"][j] != kind
                || !vector(m, "jnt_axis", j, axis)
                || !vector(m, "jnt_pos", j, [0.; 3])
                || m["qpos0"][q] != 0.
                || m["jnt_stiffnesspoly"][2 * j] != 0.
                || m["jnt_stiffnesspoly"][2 * j + 1] != 0.
                || !valid_friction
                || servo.is_some_and(|i| i != j)
                || (passive && self.bindings.iter().any(|b| b.j == j))
                || if piston {
                    spring <= 0.
                        || rest >= 0.
                        || m["jnt_limited"][j] != 1
                        || m["jnt_range"][2 * j] != 0.
                } else {
                    spring != 0. || rest != 0. || (passive && m["jnt_limited"][j] != 0)
                }
            {
                return Err((self.invalid)());
            }
        }
        Ok(())
    }

    pub(super) fn tool(&mut self, axis: &Value, parent: usize, dir: Axis) -> Result<usize, Error> {
        let b = self
            .bindings
            .iter()
            .find(|b| *axis == b.id)
            .ok_or_else(self.invalid)?;
        let id = number(self.m, "jnt_bodyid", b.j)? as usize;
        if b.velocity
            || b.neutral != 0.
            || self.m["actuator_forcelimited"][b.a] != 1
            || number(self.m, "actuator_forcerange", 2 * b.a)? >= 0.
            || number(self.m, "actuator_forcerange", 2 * b.a + 1)? <= 0.
        {
            return Err((self.invalid)());
        }
        self.claim(id, parent, &[dir], Some(b.j))?;
        Ok(id)
    }
}
