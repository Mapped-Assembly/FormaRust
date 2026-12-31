//! Verify the assembly stand's load path on the compiled MuJoCo model.
//! Masks constrain which bodies a tool can act on. Actual engagement,
//! alignment and retention must still be measured during the run.
use super::{axis_aligned, error, number, owned_joints, Binding, Error, Value};
use std::collections::{BTreeMap, BTreeSet};

type Axis = [f64; 3];
const Y: Axis = [0., 1., 0.];
const Z: Axis = [0., 0., 1.];

fn invalid() -> Error {
    error("Invalid assembly geometry")
}

fn vector(m: &Value, field: &str, index: usize, expected: Axis) -> bool {
    expected
        .iter()
        .enumerate()
        .all(|(i, &v)| m[field][3 * index + i] == v)
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Mask {
    kind: i64,
    affinity: i64,
}

impl Mask {
    fn interacts(self, other: Self) -> bool {
        self.kind & other.affinity != 0 || self.affinity & other.kind != 0
    }
}

// MuJoCo tests either direction of the contact mask. Merge each body's
// collision boxes, skipping the unmasked visual geometry entirely.
fn masks(m: &Value, count: usize) -> Result<Vec<Mask>, Error> {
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

struct Stand<'a> {
    model: &'a Value,
    bindings: &'a [Binding],
    base: usize,
    masks: Vec<Mask>,
    claimed: BTreeSet<usize>,
}

impl Stand<'_> {
    // Every workpiece rides on independent, unpowered guides. The only
    // springs allowed are the horizontal mount and pin returns. A vertical
    // spring, hard stop or gravity compensation could fake a held load.
    fn claim(
        &mut self,
        id: usize,
        parent: usize,
        axes: &[Axis],
        servo: Option<usize>,
    ) -> Result<(), Error> {
        let m = self.model;
        let joints = owned_joints(m, id).collect::<Vec<_>>();
        if !self.claimed.insert(id)
            || self.masks[id] == Mask::default()
            || m["body_parentid"][id] != parent
            || !axis_aligned(m, "body_quat", id)?
            || joints.len() != axes.len()
            || servo.is_none() && m["body_gravcomp"][id] != 0.
        {
            return Err(invalid());
        }
        for (j, &axis) in joints.into_iter().zip(axes) {
            let q = number(m, "jnt_qposadr", j)? as usize;
            let d = number(m, "jnt_dofadr", j)? as usize;
            let stiffness = number(m, "jnt_stiffness", j)?;
            let valid_spring = if servo.is_none() && axis != Z {
                stiffness > 0.
            } else {
                stiffness == 0.
            };
            let independent = match servo {
                Some(wanted) => j == wanted,
                None => m["jnt_limited"][j] == 0 && !self.bindings.iter().any(|b| b.j == j),
            };
            if m["jnt_type"][j] != 2
                || !vector(m, "jnt_axis", j, axis)
                || !vector(m, "jnt_pos", j, [0.; 3])
                || m["qpos0"][q] != 0.
                || m["qpos_spring"][q] != 0.
                || m["jnt_stiffnesspoly"][2 * j] != 0.
                || m["jnt_stiffnesspoly"][2 * j + 1] != 0.
                || m["dof_frictionloss"][d] != 0.
                || !valid_spring
                || !independent
            {
                return Err(invalid());
            }
        }
        Ok(())
    }

    // Return all potential targets, including any unintended load paths.
    fn tool(&mut self, name: &str, axis: Axis) -> Result<BTreeSet<usize>, Error> {
        let m = self.model;
        let b = self
            .bindings
            .iter()
            .find(|b| b.id == name)
            .ok_or_else(invalid)?;
        let id = number(m, "jnt_bodyid", b.j)? as usize;
        if id >= self.masks.len()
            || b.velocity
            || b.neutral != 0.
            || m["actuator_forcelimited"][b.a] != 1
            || number(m, "actuator_forcerange", 2 * b.a)? >= 0.
            || number(m, "actuator_forcerange", 2 * b.a + 1)? <= 0.
        {
            return Err(invalid());
        }
        self.claim(id, self.base, &[axis], Some(b.j))?;
        Ok(self
            .masks
            .iter()
            .enumerate()
            .filter_map(|(i, &mask)| (i != id && self.masks[id].interacts(mask)).then_some(i))
            .collect())
    }
}

pub(super) fn validate(plan: &Value, m: &Value, bindings: &[Binding]) -> Result<(), Error> {
    let names = m["body_names"].as_array().ok_or_else(invalid)?;
    let body = |name: &Value| {
        names
            .iter()
            .position(|n| n == name)
            .filter(|&i| i != 0)
            .ok_or_else(invalid)
    };
    let frame = body(&plan["frame"])?;
    let bed = body(&plan["bed"])?;
    let base = number(m, "body_parentid", bed)? as usize;
    if ["neq", "ntendon", "nmocap", "npair", "nexclude"]
        .iter()
        .any(|&key| m[key] != 0)
        || !vector(m, "gravity", 0, [0., 0., -9.81])
        || base >= bed
    {
        return Err(invalid());
    }
    let mut ancestor = base;
    while ancestor != 0 {
        let parent = number(m, "body_parentid", ancestor)? as usize;
        if parent >= ancestor || !axis_aligned(m, "body_quat", ancestor)? {
            return Err(invalid());
        }
        ancestor = parent;
    }
    let mut stand = Stand {
        model: m,
        bindings,
        base,
        masks: masks(m, names.len())?,
        claimed: BTreeSet::new(),
    };
    stand.claim(bed, base, &[], None)?;
    stand.claim(frame, base, &[Z], None)?;
    if !stand.masks[frame].interacts(stand.masks[bed]) {
        return Err(invalid());
    }
    let joints = plan["joints"].as_array().ok_or_else(invalid)?;
    let mounts = joints
        .iter()
        .map(|j| body(&j["part"]))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut pins = BTreeSet::new();
    for joint in joints {
        let mount = body(&joint["part"])?;
        let pin = body(&joint["latch"])?;
        let side = joint["side"].as_f64().ok_or_else(invalid)?;
        let inward = [-side, 0., 0.];
        if side.abs() != 1. || !stand.masks[mount].interacts(stand.masks[frame]) {
            return Err(invalid());
        }
        stand.claim(mount, base, &[inward, Z], None)?;
        stand.claim(pin, frame, &[Y], None)?;
        pins.insert(pin);
        let targets = stand.tool(joint["driver_axis"].as_str().ok_or_else(invalid)?, inward)?;
        if !targets.contains(&mount) || !targets.is_subset(&mounts) {
            return Err(invalid());
        }
    }
    // No tool may press directly on the frame, even via an extra masked geom.
    if mounts.is_empty()
        || stand.tool(plan["lift_axis"].as_str().ok_or_else(invalid)?, Z)? != mounts
        || stand.tool(plan["unlock_axis"].as_str().ok_or_else(invalid)?, Y)? != pins
    {
        return Err(invalid());
    }
    let mut gates = BTreeMap::<&str, BTreeSet<usize>>::new();
    for seat in plan["seats"].as_array().ok_or_else(invalid)? {
        let id = body(&seat["part"])?;
        let support = body(&seat["support"])?;
        let gate = seat["gate_axis"].as_str().ok_or_else(invalid)?;
        stand.claim(id, base, &[Z], None)?;
        if !stand.masks[id].interacts(stand.masks[support]) {
            return Err(invalid());
        }
        gates.entry(gate).or_default().insert(id);
    }
    if bindings.len() != joints.len() + 2 + gates.len() {
        return Err(invalid());
    }
    for (gate, seats) in gates {
        if stand.tool(gate, Y)? != seats {
            return Err(invalid());
        }
    }
    // Unclaimed decorations must have neither a moving joint nor a contact
    // surface. This also excludes a moving ancestor of the stand.
    if stand.masks.iter().enumerate().any(|(i, &mask)| {
        !stand.claimed.contains(&i)
            && (mask != Mask::default() || owned_joints(m, i).next().is_some())
    }) {
        return Err(invalid());
    }
    Ok(())
}
