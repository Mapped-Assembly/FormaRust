//! Cross-check the dispatch contract against the compiled model. A name or a
//! contact pair by itself does not prove that a geom belongs to the right load.
use super::{error, number, Binding, Error, Value};
use std::collections::BTreeSet;

fn id(names: &Value, name: &Value) -> Result<usize, Error> {
    let name = name
        .as_str()
        .ok_or_else(|| error("Missing truck participant"))?;
    names
        .as_array()
        .and_then(|names| names.iter().position(|v| v == name))
        .ok_or_else(|| error("Unknown truck participant"))
}

fn length(spec: &Value, key: &str) -> Result<f64, Error> {
    spec[key]
        .as_f64()
        .filter(|v| *v > 0.0)
        .map(|v| v * 0.001)
        .ok_or_else(|| error("Missing truck dimension"))
}

// MuJoCo cylinders spin about local Z. Rotate it into the hub frame and
// check that the cylinder is coaxial with its X hinge, not an eccentric cam.
fn coaxial(model: &Value, g: usize, joint: usize) -> Result<bool, Error> {
    let q = |i: usize| number(model, "geom_quat", 4 * g + i);
    let x = 2. * (q(1)? * q(3)? + q(0)? * q(2)?);
    if (x.abs() - 1.).abs() > 1e-10 {
        return Ok(false);
    }
    for i in [1, 2] {
        if number(model, "geom_pos", 3 * g + i)? != number(model, "jnt_pos", 3 * joint + i)? {
            return Ok(false);
        }
    }
    Ok(true)
}

// MuJoCo joint types: free = 0, slide = 2, hinge = 3.
// MuJoCo geom types: plane = 0, cylinder = 5, box = 6.
pub(super) fn validate(config: &Value, model: &Value, bindings: &[Binding]) -> Result<(), Error> {
    let spec = &config["truck_dispatch"];
    let body = |name: &Value| id(&model["body_names"], name);
    let geom = |name: &Value, kind: u64| {
        let g = id(&model["geom_names"], name)?;
        if model["geom_type"][g] != kind {
            return Err(error("Unexpected truck geom type"));
        }
        Ok(g)
    };
    let axis = |name: &Value| {
        bindings
            .iter()
            .find(|b| name == &b.id)
            .ok_or_else(|| error("Unknown truck axis"))
    };
    let joints = model["jnt_bodyid"]
        .as_array()
        .ok_or_else(|| error("Missing joint owners"))?;
    let owned = |b: usize| {
        joints
            .iter()
            .enumerate()
            .filter_map(move |(j, owner)| (owner == b).then_some(j))
    };
    let aligned =
        |key: &str, i: usize| Ok::<_, Error>((number(model, key, 4 * i)?.abs() - 1.).abs() < 1e-10);
    let truck = body(&spec["truck"])?;
    let deck = geom(&spec["deck"], 6)?;
    let road = geom(&spec["road"], 0)?;
    let slides = owned(truck).collect::<Vec<_>>();
    let along = |i: usize| {
        slides
            .iter()
            .any(|&j| model["jnt_type"][j] == 2 && model["jnt_axis"][3 * j + i] == 1.0)
    };
    // Restrict this profile to a passive straight guide. Neither scripted
    // attachments nor chassis actuation can move stock through the gate.
    if model["neq"] != 0
        || model["ntendon"] != 0
        || truck == 0
        || model["body_parentid"][truck] != 0
        || !aligned("body_quat", truck)?
        || slides.len() != 2
        || !along(1)
        || !along(2)
        || bindings.iter().any(|b| slides.contains(&b.j))
        || model["geom_bodyid"][road] != 0
        || !aligned("geom_quat", road)?
        || model["geom_bodyid"][deck] != truck
        || !aligned("geom_quat", deck)?
        || number(model, "geom_pos", deck * 3)? != 0.
        || number(model, "geom_pos", deck * 3 + 1)? != 0.
        || (number(model, "geom_pos", deck * 3 + 2)? + number(model, "geom_size", deck * 3 + 2)?)
            .abs()
            > 1e-9
        || (number(model, "geom_size", deck * 3)? - length(spec, "deck_half_width_mm")?).abs()
            > 1e-9
        || (number(model, "geom_size", deck * 3 + 1)? - length(spec, "rear_mm")?).abs() > 1e-9
    {
        return Err(error(
            "Expected a passive guided truck and matching deck and road geometry",
        ));
    }
    let wheels = spec["wheels"]
        .as_array()
        .ok_or_else(|| error("Missing truck wheels"))?;
    let tires = spec["tires"]
        .as_array()
        .ok_or_else(|| error("Missing truck tires"))?;
    if wheels.is_empty()
        || tires.len() != wheels.len()
        || bindings.iter().filter(|b| b.velocity).count() != wheels.len()
    {
        return Err(error("Expected one velocity drive per tire"));
    }
    let radius = length(spec, "wheel_radius_mm")?;
    let mut hubs = BTreeSet::new();
    for (wheel, tire) in wheels.iter().zip(tires) {
        let drive = axis(wheel)?;
        let g = geom(tire, 5)?;
        let hub = body(&model["joint_bodies"][drive.j])?;
        if !drive.velocity
            || !hubs.insert(hub)
            || model["body_parentid"][hub] != truck
            || !aligned("body_quat", hub)?
            || !owned(hub).eq([drive.j])
            || model["jnt_axis"][drive.j * 3] != -1.0
            || model["geom_bodyid"][g] != hub
            || !coaxial(model, g, drive.j)?
            || (number(model, "geom_size", 3 * g)? - radius).abs() > 1e-9
        {
            return Err(error("Truck wheel does not match its driven tire"));
        }
    }
    let lanes = spec["lanes"]
        .as_object()
        .ok_or_else(|| error("Missing truck lanes"))?;
    for (job, lane) in lanes {
        let contract = &config["transfer_contacts"][job];
        let payload = body(&contract["payload"])?;
        let carton = geom(&contract["payload_geom"], 6)?;
        let face = geom(&contract["driver_geom"], 6)?;
        let bed = geom(&contract["support_geom"], 6)?;
        let slide = axis(&lane["slide"])?;
        let pusher = body(&lane["pusher"])?;
        let mut cargo_joints = owned(payload);
        let free = cargo_joints
            .next()
            .is_some_and(|j| model["jnt_type"][j] == 0)
            && cargo_joints.next().is_none();
        // The release gate measures clearance from body origins. The carton
        // has a 15 mm half-extent and the pusher reaches 8 mm ahead of its body.
        if !free
            || model["geom_bodyid"][carton] != payload
            || !aligned("geom_quat", carton)?
            || (0..3).any(|i| {
                model["geom_pos"][3 * carton + i] != 0.0
                    || model["geom_size"][3 * carton + i] != 0.015
            })
            || model["geom_bodyid"][bed] != 0
            || model["geom_bodyid"][face] != pusher
            || model["body_parentid"][pusher] != 0
            || !aligned("body_quat", pusher)?
            || !aligned("geom_quat", face)?
            || (number(model, "geom_pos", 3 * face)? + number(model, "geom_size", 3 * face)?
                - 0.008)
                .abs()
                > 1e-9
            || !owned(pusher).eq([slide.j])
            || model["jnt_type"][slide.j] != 2
            || model["jnt_axis"][slide.j * 3] != 1.0
        {
            return Err(error(
                "Truck lane requires a free payload, fixed bed and matching pusher",
            ));
        }
        let gate = geom(&lane["barrier_geom"], 6)?;
        let clearance = config["transfer_clearances"]
            .as_array()
            .and_then(|options| options.iter().find(|option| option["job"] == job.as_str()))
            .ok_or_else(|| error("Missing truck lane clearance"))?;
        let barrier = body(&clearance["obstacle"])?;
        let lift = axis(&clearance["axis"])?;
        if model["geom_bodyid"][gate] != barrier
            || !owned(barrier).eq([lift.j])
            || model["jnt_type"][lift.j] != 2
            || model["jnt_axis"][lift.j * 3 + 2] != 1.0
        {
            return Err(error("Truck lane barrier does not match its lift"));
        }
    }
    Ok(())
}
