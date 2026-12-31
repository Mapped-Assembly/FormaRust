//! A carrier can touch bottles. Each metering head can only contact its own
//! spring follower. Neither bottles nor followers can have powered joints.
use super::{
    axis_aligned, error,
    guided::{masks, vector, Mask},
    number, owned_joints, Binding, Error, Value,
};
use std::collections::BTreeSet;

type Axis = [f64; 3];
const X: Axis = [1., 0., 0.];
const Y: Axis = [0., 1., 0.];
const Z: Axis = [0., 0., 1.];
const DOWN: Axis = [0., 0., -1.];

fn invalid() -> Error {
    error("Invalid metering geometry")
}

struct Bank<'a> {
    m: &'a Value,
    names: &'a [Value],
    bindings: &'a [Binding],
    masks: Vec<Mask>,
    claimed: BTreeSet<usize>,
}

impl Bank<'_> {
    fn body(&self, name: &Value) -> Result<usize, Error> {
        self.names
            .iter()
            .position(|n| n == name)
            .filter(|i| *i > 0)
            .ok_or_else(invalid)
    }

    fn targets(&self, id: usize) -> BTreeSet<usize> {
        self.masks
            .iter()
            .enumerate()
            .filter_map(|(i, &mask)| (i != id && self.masks[id].interacts(mask)).then_some(i))
            .collect()
    }

    fn claim(
        &mut self,
        id: usize,
        parent: usize,
        axes: &[Axis],
        servo: Option<usize>,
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
            return Err(invalid());
        }
        for (j, &axis) in joints.into_iter().zip(axes) {
            let q = number(m, "jnt_qposadr", j)? as usize;
            let d = number(m, "jnt_dofadr", j)? as usize;
            let passive = servo.is_none();
            let piston = passive && axis == DOWN;
            let spring = number(m, "jnt_stiffness", j)?;
            let rest = number(m, "qpos_spring", q)?;
            if m["jnt_type"][j] != 2
                || !vector(m, "jnt_axis", j, axis)
                || !vector(m, "jnt_pos", j, [0.; 3])
                || m["qpos0"][q] != 0.
                || m["jnt_stiffnesspoly"][2 * j] != 0.
                || m["jnt_stiffnesspoly"][2 * j + 1] != 0.
                || m["dof_frictionloss"][d] != 0.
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
                return Err(invalid());
            }
        }
        Ok(())
    }

    fn tool(&mut self, axis: &Value, parent: usize, dir: Axis) -> Result<usize, Error> {
        let b = self
            .bindings
            .iter()
            .find(|b| *axis == b.id)
            .ok_or_else(invalid)?;
        let id = number(self.m, "jnt_bodyid", b.j)? as usize;
        if b.velocity
            || b.neutral != 0.
            || self.m["actuator_forcelimited"][b.a] != 1
            || number(self.m, "actuator_forcerange", 2 * b.a)? >= 0.
            || number(self.m, "actuator_forcerange", 2 * b.a + 1)? <= 0.
        {
            return Err(invalid());
        }
        self.claim(id, parent, &[dir], Some(b.j))?;
        Ok(id)
    }
}

pub(super) fn validate(plan: &Value, m: &Value, bindings: &[Binding]) -> Result<(), Error> {
    let names = m["body_names"].as_array().ok_or_else(invalid)?;
    let benches = plan["benches"].as_array().ok_or_else(invalid)?;
    if !(1..=8).contains(&benches.len())
        || bindings.len() != 3 + 5 * benches.len()
        || ["neq", "ntendon", "nmocap", "npair", "nexclude"]
            .iter()
            .any(|&key| m[key] != 0)
        || !vector(m, "gravity", 0, [0., 0., -9.81])
    {
        return Err(invalid());
    }
    let mut bank = Bank {
        m,
        names,
        bindings,
        masks: masks(m, names.len(), invalid)?,
        claimed: BTreeSet::new(),
    };
    let base = number(m, "body_parentid", bank.body(&benches[0]["intake"])?)? as usize;
    if base >= names.len() || m["body_parentid"][base] != 0 || !axis_aligned(m, "body_quat", base)?
    {
        return Err(invalid());
    }
    let x = bank.tool(&plan["shuttle_axis"], base, X)?;
    let y = bank.tool(&plan["reach_axis"], x, Y)?;
    let fork = bank.tool(&plan["fork_axis"], y, Z)?;
    if bank.masks[x] != Mask::default() || bank.masks[y] != Mask::default() {
        return Err(invalid());
    }
    let mut bottles = BTreeSet::new();
    let mut carriers = BTreeSet::from([fork]);
    for b in benches {
        let bottle = bank.body(&b["settings"]["sample"])?;
        bank.claim(bottle, base, &[Y, Z], None)?;
        bottles.insert(bottle);
        for name in ["intake", "receiver"] {
            let rack = bank.body(&b[name])?;
            bank.claim(rack, base, &[], None)?;
            carriers.insert(rack);
            if !bank.masks[bottle].interacts(bank.masks[rack]) {
                return Err(invalid());
            }
        }
        let pumps = b["pumps"]
            .as_array()
            .filter(|p| p.len() == 5)
            .ok_or_else(invalid)?;
        for pump in pumps {
            let piston = bank.body(&pump["piston"])?;
            let tool = bank.tool(&pump["axis"], base, DOWN)?;
            bank.claim(piston, base, &[DOWN], None)?;
            if bank.targets(tool) != BTreeSet::from([piston])
                || bank.targets(piston) != BTreeSet::from([tool])
            {
                return Err(invalid());
            }
        }
    }
    if bank.targets(fork) != bottles
        || bottles
            .iter()
            .any(|id| !bank.targets(*id).is_subset(&carriers))
        || bank.masks.iter().enumerate().any(|(i, &mask)| {
            !bank.claimed.contains(&i)
                && (mask != Mask::default() || owned_joints(m, i).next().is_some())
        })
    {
        return Err(invalid());
    }
    Ok(())
}
