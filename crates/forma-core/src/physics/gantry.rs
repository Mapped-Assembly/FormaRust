//! Validate the mechanical assumptions used by the Cartesian solver and
//! proof-load observer against compiled MuJoCo data on both hosts.
use super::{axis_aligned, error, number, owned_joints, Binding, Error, Value};

fn id(names: &Value, name: &str) -> Result<usize, Error> {
    names
        .as_array()
        .and_then(|names| names.iter().position(|n| n == name))
        .ok_or_else(|| error("Missing gantry participant"))
}

fn vector(model: &Value, key: &str, index: usize, expected: [f64; 3]) -> bool {
    expected
        .iter()
        .enumerate()
        .all(|(i, &v)| model[key][3 * index + i] == v)
}

pub(super) fn validate(config: &Value, model: &Value, bindings: &[Binding]) -> Result<(), Error> {
    let axes: [String; 3] = serde_json::from_value(config["cartesian"]["axes"].clone())
        .map_err(|_| error("Expected Cartesian XYZ axes"))?;
    let mut parent = 0;
    for (dim, axis) in axes.iter().enumerate() {
        let b = bindings
            .iter()
            .find(|b| &b.id == axis)
            .ok_or_else(|| error("Missing gantry axis"))?;
        let body = model["jnt_bodyid"][b.j]
            .as_u64()
            .ok_or_else(|| error("Missing gantry joint"))? as usize;
        let mut direction = [0.; 3];
        direction[dim] = 1.;
        if model["jnt_type"][b.j] != 2
            || model["qpos0"][b.q] != 0.
            || !vector(model, "jnt_axis", b.j, direction)
            || model["body_parentid"][body] != parent
            || !owned_joints(model, body).eq([b.j])
            || !vector(model, "body_pos", body, [0.; 3])
            || !axis_aligned(model, "body_quat", body)?
        {
            return Err(error("Expected aligned XYZ gantry slides"));
        }
        parent = body;
    }
    let tcp = id(
        &model["site_names"],
        config["cartesian"]["site"].as_str().unwrap_or(""),
    )?;
    if model["site_bodyid"][tcp] != parent || !vector(model, "site_pos", tcp, [0.; 3]) {
        return Err(error("Expected TCP at gantry origin"));
    }
    let load = crate::locator::calibration().map_err(error)?;
    let body = |name: &str| id(&model["body_names"], name);
    let geom = |name: &str| id(&model["geom_names"], name);
    let free = |b| {
        let mut joints = owned_joints(model, b);
        joints.next().is_some_and(|j| model["jnt_type"][j] == 0) && joints.next().is_none()
    };
    let blank = body("blank")?;
    let bed = body("bed")?;
    if model["neq"] != 0
        || !vector(model, "gravity", 0, [0., 0., -9.81])
        || !free(blank)
        || model["geom_bodyid"][geom("spacer")?] != blank
        || model["body_parentid"][bed] != 0
        || owned_joints(model, bed).next().is_some()
        || model["geom_bodyid"][geom("land")?] != bed
        || model["geom_bodyid"][geom("bed_deck")?] != bed
    {
        return Err(error("Expected free blank and fixed proof load bed"));
    }
    for name in load.stops {
        let stop = body(&name)?;
        if !free(stop)
            || model["geom_bodyid"][geom(&format!("{name}_key"))?] != stop
            || model["geom_bodyid"][geom(&format!("{name}_jaw"))?] != stop
        {
            return Err(error(
                "Expected free stops with independent contact geometry",
            ));
        }
    }
    // A single three-site spatial tendon, with no additional source of
    // tension. The model endpoints must coincide with the observed points.
    let routed = |index: usize, owner: usize, point| {
        model["wrap_objid"][index].as_u64().is_some_and(|k| {
            let k = k as usize;
            model["site_bodyid"][k] == owner && vector(model, "site_pos", k, point)
        })
    };
    if model["ntendon"] != 1
        || model["wrap_type"] != serde_json::json!([3, 3, 3])
        || !routed(0, blank, [0.; 3])
        || !routed(1, 0, load.guide)
        || model["wrap_objid"][2] != tcp
        || number(model, "tendon_lengthspring", 0)? != 0.
        || number(model, "tendon_lengthspring", 1)? != load.slack
        || number(model, "tendon_stiffness", 0)? != load.stiffness
        || [
            "tendon_limited",
            "tendon_frictionloss",
            "tendon_damping",
            "tendon_armature",
            "tendon_stiffnesspoly",
            "tendon_dampingpoly",
        ]
        .iter()
        .any(|field| {
            model[field]
                .as_array()
                .is_none_or(|v| v.is_empty() || v.iter().any(|n| n != 0.))
        })
    {
        return Err(error("Invalid proof load cable"));
    }
    Ok(())
}
