//! Check metering and passive transport against compiled MuJoCo geometry.
//! Length is measured at the contact tracks, never from display meshes.
use super::{axis_aligned, error, number, owned_joints, Binding, Error, Value};
use std::collections::BTreeSet;

fn invalid() -> Error {
    error("Invalid process calibration")
}

fn vector(m: &Value, field: &str, index: usize, v: [f64; 3]) -> bool {
    v.iter()
        .enumerate()
        .all(|(i, n)| m[field][index * 3 + i] == *n)
}

// The rolling interface uses spherical contact tracks on a cylindrical
// envelope. All load-bearing tracks must lie on the same spindle axis.
fn drum(m: &Value, id: usize, radius: &Value, width: Option<&Value>) -> Result<(), Error> {
    let radius = radius.as_f64().ok_or_else(invalid)? / 1000.;
    let mut track = false;
    let mut envelope = false;
    for (i, b) in m["geom_bodyid"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .enumerate()
    {
        if *b != id {
            continue;
        }
        let calibrated = (number(m, "geom_size", 3 * i)? - radius).abs() < 1e-10
            && m["geom_pos"][3 * i] == 0.
            && m["geom_pos"][3 * i + 2] == 0.;
        if m["geom_contype"][i] != 0 || m["geom_conaffinity"][i] != 0 {
            if !calibrated || m["geom_type"][i] != 2 {
                return Err(invalid());
            }
            track |= m["geom_pos"][3 * i + 1] == 0.;
        }
        if calibrated && m["geom_type"][i] == 5 && m["geom_pos"][3 * i + 1] == 0. {
            let size = number(m, "geom_size", 3 * i + 1)? * 2000.;
            envelope |= width.is_none_or(|w| w.as_f64().is_some_and(|n| (size - n).abs() < 1e-8));
        }
    }
    if !track || !envelope {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn validate(plan: &Value, m: &Value, bindings: &[Binding]) -> Result<(), Error> {
    let e = &plan["equipment"];
    let names = m["body_names"].as_array().ok_or_else(invalid)?;
    let body = |key: &str| {
        names
            .iter()
            .position(|n| *n == e[key])
            .filter(|i| *i != 0)
            .ok_or_else(invalid)
    };
    let roll = body("roll")?;
    let skid = body("skid")?;
    let bed = body("bed")?;
    let root = &m["body_parentid"][skid];
    let x = [1., 0., 0.];
    let y = [0., 1., 0.];
    let z = [0., 0., 1.];
    let down = [0., 0., -1.];
    if m["neq"] != 0
        || m["ntendon"] != 0
        || !vector(m, "gravity", 0, [0., 0., -9.81])
        || m["body_parentid"][roll] != skid
        || m["body_parentid"][bed] != *root
        || owned_joints(m, bed).next().is_some()
        || !axis_aligned(m, "body_quat", skid)?
        || !axis_aligned(m, "body_quat", roll)?
    {
        return Err(invalid());
    }
    let mut ancestor = root.as_u64().ok_or_else(invalid)? as usize;
    while ancestor != 0 {
        if owned_joints(m, ancestor).next().is_some() || !axis_aligned(m, "body_quat", ancestor)? {
            return Err(invalid());
        }
        let parent = number(m, "body_parentid", ancestor)? as usize;
        if parent >= ancestor {
            return Err(invalid());
        }
        ancestor = parent;
    }
    for (id, expected) in [(skid, &[(2, x), (2, z)][..]), (roll, &[(3, y)][..])] {
        let joints: Vec<_> = owned_joints(m, id).collect();
        if joints.len() != expected.len()
            || joints.iter().any(|j| bindings.iter().any(|b| b.j == *j))
            || expected.iter().any(|(kind, axis)| {
                !joints.iter().any(|j| {
                    m["jnt_type"][*j] == *kind
                        && vector(m, "jnt_axis", *j, *axis)
                        && vector(m, "jnt_pos", *j, [0.; 3])
                })
            })
        {
            return Err(invalid());
        }
    }
    drum(
        m,
        roll,
        &e["roll_radius_mm"],
        Some(&plan["materials"]["raw_width_mm"]),
    )?;
    let mut used = BTreeSet::new();
    for (key, dir, radius) in [
        ("feed_axis", y, Some("feed_radius_mm")),
        ("film_axis", y, Some("film_radius_mm")),
        ("cutter_axis", down, None),
        ("press_axis", down, None),
        ("pusher_axis", x, None),
        ("gate_axis", z, None),
        ("pallet_axis", x, None),
    ] {
        let b = bindings
            .iter()
            .find(|b| e[key] == b.id)
            .ok_or_else(invalid)?;
        let id = number(m, "jnt_bodyid", b.j)? as usize;
        if !used.insert(id)
            || b.velocity
            || !owned_joints(m, id).eq([b.j])
            || !vector(m, "jnt_axis", b.j, dir)
            || !vector(m, "jnt_pos", b.j, [0.; 3])
            || m["jnt_type"][b.j] != if radius.is_some() { 3 } else { 2 }
            || m["actuator_forcelimited"][b.a] != 1
            || !axis_aligned(m, "body_quat", id)?
        {
            return Err(invalid());
        }
        if key == "cutter_axis" {
            // The measured blade centreline sets the yield. Decorations have
            // no collision mask and cannot stand in for the cutting edge.
            let mut edges = m["geom_bodyid"]
                .as_array()
                .ok_or_else(invalid)?
                .iter()
                .enumerate()
                .filter(|(i, b)| {
                    **b == id && (m["geom_contype"][*i] != 0 || m["geom_conaffinity"][*i] != 0)
                });
            let (edge, _) = edges.next().ok_or_else(invalid)?;
            if edges.next().is_some()
                || m["geom_type"][edge] != 6
                || m["geom_pos"][3 * edge + 1] != 0.
                || !axis_aligned(m, "geom_quat", edge)?
            {
                return Err(invalid());
            }
        }
        if let Some(field) = radius {
            let press = number(m, "body_parentid", id)? as usize;
            let j = owned_joints(m, press).next().ok_or_else(invalid)?;
            if m["body_parentid"][press] != *root
                || !vector(m, "jnt_axis", j, down)
                || !owned_joints(m, press).eq([j])
                || m["jnt_type"][j] != 2
                || !axis_aligned(m, "body_quat", press)?
                || !used.insert(press)
                || !bindings
                    .iter()
                    .any(|p| p.j == j && m["actuator_forcelimited"][p.a] == 1)
            {
                return Err(invalid());
            }
            drum(m, id, &e[field], None)?;
        } else if m["body_parentid"][id] != *root {
            return Err(invalid());
        }
    }
    if used.len() != bindings.len() {
        return Err(invalid());
    }
    Ok(())
}
