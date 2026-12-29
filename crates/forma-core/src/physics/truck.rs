//! Cross-check the dispatch contract against the compiled model. A name or a
//! contact pair by itself does not prove that a geom belongs to the right load.
use super::{error, number, Binding, Error, Value};
use std::collections::BTreeSet;
mod reload;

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

fn coordinate(spec: &Value, key: &str) -> Result<f64, Error> {
    spec[key]
        .as_f64()
        .map(|v| v * 0.001)
        .ok_or_else(|| error("Missing delivery coordinate"))
}

// The dock and its reload queue carry the same 30 mm free cartons. In
// particular, another geom attached to the comb cannot stand in for stock.
fn free_carton(model: &Value, body: usize, geom: usize) -> Result<bool, Error> {
    let mut joints = owned_joints(model, body);
    Ok(joints.next().is_some_and(|j| model["jnt_type"][j] == 0)
        && joints.next().is_none()
        && model["geom_bodyid"][geom] == body
        && model["geom_type"][geom] == 6
        && axis_aligned(model, "geom_quat", geom)?
        && (0..3).all(|i| {
            model["geom_pos"][3 * geom + i] == 0.0 && model["geom_size"][3 * geom + i] == 0.015
        }))
}

// The receiving bed is fixed in the world. At the target pose, each bay
// lines up with one deck slot, with room to support the entire 30 mm carton.
fn receiving_bed(
    model: &Value,
    bed: usize,
    route: &Value,
    bay: &Value,
    deck_y: f64,
    half_width: f64,
) -> Result<bool, Error> {
    let center = |i: usize| number(model, "geom_pos", 3 * bed + i);
    let size = |i: usize| number(model, "geom_size", 3 * bed + i);
    let y = coordinate(bay, "slot_y_mm")?;
    let receiver = coordinate(route, "receiver_x_mm")?;
    Ok(model["geom_bodyid"][bed] == 0
        && (center(2)? + size(2)? + 0.0005).abs() <= 1e-9
        && (center(1)? - y).abs() <= 1e-9
        && (coordinate(route, "target_y_mm")? + deck_y - y).abs() <= 1e-9
        && (receiver - center(0)?).abs() + 0.015 <= size(0)? + 1e-9
        && size(1)? >= 0.015
        && center(0)? + size(0)? <= coordinate(route, "target_x_mm")? - half_width + 1e-9)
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

fn chassis_axes(model: &Value, chassis: &[usize], steering: bool) -> bool {
    let along = |i: usize| {
        chassis
            .iter()
            .any(|&j| model["jnt_type"][j] == 2 && model["jnt_axis"][3 * j + i] == 1.0)
    };
    // Delivery adds lateral freedom and yaw after the world-frame slides.
    // Neither scripted attachments nor chassis actuation can move the truck.
    if !along(1) || !along(2) {
        return false;
    }
    if steering {
        chassis.len() == 4
            && along(0)
            && model["jnt_type"][chassis[3]] == 3
            && model["jnt_axis"][3 * chassis[3] + 2] == 1.0
            && model["jnt_pos"][3 * chassis[3]] == 0.0
            && model["jnt_pos"][3 * chassis[3] + 1] == 0.0
    } else {
        chassis.len() == 2
    }
}

fn owned_joints(model: &Value, body: usize) -> impl Iterator<Item = usize> + '_ {
    model["jnt_bodyid"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(move |(j, owner)| (owner == body).then_some(j))
}

fn axis_aligned(model: &Value, key: &str, index: usize) -> Result<bool, Error> {
    Ok((number(model, key, 4 * index)?.abs() - 1.).abs() < 1e-10)
}

// A contact predicate alone cannot prove that a named geom actually belongs to
// the payload, its slide or the commanded barrier. Check the compiled model
// before either the standalone dock or a truck can consume those readings.
pub(super) fn validate_docks(
    config: &Value,
    model: &Value,
    bindings: &[Binding],
) -> Result<(), Error> {
    let contacts = config["transfer_contacts"]
        .as_object()
        .ok_or_else(|| error("Missing transfer contacts"))?;
    let pinned = contacts.values().any(|c| c.get("dock").is_some());
    let truck = config.get("truck_dispatch");
    if let Some(spec) = truck {
        if spec["lanes"]
            .as_object()
            .is_none_or(|lanes| lanes.keys().ne(contacts.keys()))
        {
            return Err(error("Expected transfer contacts for every truck lane"));
        }
    }
    if !pinned && truck.is_none() {
        // Legacy contact-only models do not prescribe this dock geometry.
        return Ok(());
    }
    if model["neq"] != 0 || model["ntendon"] != 0 {
        return Err(error("Expected a free payload with no welds or tendons"));
    }
    let body = |name: &Value| id(&model["body_names"], name);
    let geom = |name: &Value| {
        let g = id(&model["geom_names"], name)?;
        if model["geom_type"][g] != 6 {
            return Err(error("Expected box geometry at dock"));
        }
        Ok(g)
    };
    let slide_matches = |owner: usize, name: &Value, direction: usize| -> Result<bool, Error> {
        let axis = bindings
            .iter()
            .find(|a| name == &a.id)
            .ok_or_else(|| error("Unknown dock axis"))?;
        Ok(owned_joints(model, owner).eq([axis.j])
            && model["jnt_type"][axis.j] == 2
            && model["jnt_axis"][3 * axis.j + direction] == 1.0
            && model["body_parentid"][owner] == 0
            && axis_aligned(model, "body_quat", owner)?)
    };
    let options = config["transfer_clearances"]
        .as_array()
        .ok_or_else(|| error("Missing dock barrier clearances"))?;
    for (job, contract) in contacts {
        let dock = &contract["dock"];
        let lane = truck.map_or(dock, |spec| &spec["lanes"][job]);
        if pinned
            && ["pusher", "slide", "barrier_geom"]
                .iter()
                .any(|key| !dock[key].is_string() || dock[key] != lane[key])
        {
            return Err(error(
                "Dock and truck require a matching pusher, slide and barrier",
            ));
        }
        let payload = body(&contract["payload"])?;
        let carton = geom(&contract["payload_geom"])?;
        let face = geom(&contract["driver_geom"])?;
        let bed = geom(&contract["support_geom"])?;
        let pusher = body(&lane["pusher"])?;
        // The release gate measures clearance from body origins. The carton
        // has a 15 mm half-extent and the pusher reaches 8 mm ahead of its body.
        let y = number(model, "body_pos", 3 * payload + 1)?;
        if !free_carton(model, payload, carton)?
            || model["geom_bodyid"][bed] != 0
            || model["geom_bodyid"][face] != pusher
            || !slide_matches(pusher, &lane["slide"], 0)?
            || !axis_aligned(model, "geom_quat", face)?
            || (number(model, "geom_pos", 3 * face)? + number(model, "geom_size", 3 * face)?
                - 0.008)
                .abs()
                > 1e-9
            || pinned
                && (!axis_aligned(model, "geom_quat", bed)?
                    || (number(model, "body_pos", 3 * pusher + 1)? - y).abs() > 1e-9
                    || (number(model, "geom_pos", 3 * bed + 1)? - y).abs() + 0.015
                        > number(model, "geom_size", 3 * bed + 1)? + 1e-9)
        {
            return Err(error(
                "Dock lane requires a free payload, fixed bed and matching pusher",
            ));
        }
        // Validate every possible recovery, including alternative lift targets.
        let gate = geom(&lane["barrier_geom"])?;
        let mut clearances = options
            .iter()
            .filter(|o| o["job"] == job.as_str())
            .peekable();
        if clearances.peek().is_none() {
            return Err(error("Missing dock barrier clearance"));
        }
        for clearance in clearances {
            let barrier = body(&clearance["obstacle"])?;
            if model["geom_bodyid"][gate] != barrier
                || !slide_matches(barrier, &clearance["axis"], 2)?
                || pinned && (number(model, "body_pos", 3 * barrier + 1)? - y).abs() > 1e-9
            {
                return Err(error("Dock lane barrier does not match its lift"));
            }
        }
    }
    Ok(())
}

// MuJoCo joint types: free = 0, slide = 2, hinge = 3.
// MuJoCo geom types: plane = 0, cylinder = 5, box = 6.
pub(super) fn validate(config: &Value, model: &Value, bindings: &[Binding]) -> Result<(), Error> {
    let spec = &config["truck_dispatch"];
    let delivery = spec.get("delivery");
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
    let owned = |b| owned_joints(model, b);
    let aligned = |key, i| axis_aligned(model, key, i);
    let truck = body(&spec["truck"])?;
    let deck = geom(&spec["deck"], 6)?;
    let road = geom(&spec["road"], 0)?;
    let chassis = owned(truck).collect::<Vec<_>>();
    let half_width = length(spec, "deck_half_width_mm")?;
    if model["neq"] != 0
        || model["ntendon"] != 0
        || truck == 0
        || model["body_parentid"][truck] != 0
        || !aligned("body_quat", truck)?
        || !chassis_axes(model, &chassis, delivery.is_some())
        || bindings.iter().any(|b| chassis.contains(&b.j))
        || model["geom_bodyid"][road] != 0
        || !aligned("geom_quat", road)?
        || model["geom_bodyid"][deck] != truck
        || !aligned("geom_quat", deck)?
        || number(model, "geom_pos", deck * 3)? != 0.
        || number(model, "geom_pos", deck * 3 + 1)? != 0.
        || (number(model, "geom_pos", deck * 3 + 2)? + number(model, "geom_size", deck * 3 + 2)?)
            .abs()
            > 1e-9
        || (number(model, "geom_size", deck * 3)? - half_width).abs() > 1e-9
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
    let mut front = BTreeSet::new();
    for (wheel, tire) in wheels.iter().zip(tires) {
        let drive = axis(wheel)?;
        let g = geom(tire, 5)?;
        let hub = body(&model["joint_bodies"][drive.j])?;
        if !drive.velocity
            || !hubs.insert(hub)
            || model["body_parentid"][hub] != truck
            || !aligned("body_quat", hub)?
            || model["jnt_axis"][drive.j * 3] != -1.0
            || model["geom_bodyid"][g] != hub
            || !coaxial(model, g, drive.j)?
            || (number(model, "geom_size", 3 * g)? - radius).abs() > 1e-9
        {
            return Err(error("Truck wheel does not match its driven tire"));
        }
        if let Some(route) = delivery {
            let y = number(model, "body_pos", 3 * hub + 1)?;
            let rear = coordinate(route, "rear_axle_mm")?;
            if (0..2).any(|i| model["geom_pos"][3 * g + i] != 0.0) {
                return Err(error("Offset tire invalidates delivery steering geometry"));
            }
            if let Some(steer) = route["steering"].get(&drive.id) {
                let pivot = axis(steer)?;
                let x = number(model, "body_pos", 3 * hub)?;
                // The vertical hinge turns the roll axis, never the reverse.
                if pivot.velocity
                    || pivot.neutral != 0.
                    || x == 0.
                    || !front.insert(x > 0.)
                    || (y - rear - length(route, "wheelbase_mm")?).abs() > 1e-9
                    || model["qpos0"][pivot.q] != 0.0
                    || !owned(hub).eq([pivot.j, drive.j])
                    || model["jnt_type"][pivot.j] != 3
                    || model["jnt_axis"][3 * pivot.j + 2] != 1.0
                    || (0..2).any(|i| model["jnt_pos"][3 * pivot.j + i] != 0.0)
                {
                    return Err(error("Invalid delivery steering hinge"));
                }
                continue;
            }
            if (y - rear).abs() > 1e-9 {
                return Err(error(
                    "Fixed axle does not match delivery steering geometry",
                ));
            }
        }
        if !owned(hub).eq([drive.j]) {
            return Err(error("Unexpected truck wheel or delivery steering joint"));
        }
    }
    let lanes = spec["lanes"]
        .as_object()
        .ok_or_else(|| error("Missing truck lanes"))?;
    if let Some(route) = delivery {
        if wheels.len() < 4
            || route["steering"]
                .as_object()
                .is_none_or(|map| map.len() != 2)
            || front.len() != 2
        {
            return Err(error("Expected two front wheels with delivery steering"));
        }
        let bays = route["bays"]
            .as_object()
            .filter(|b| b.len() == lanes.len() && !b.is_empty())
            .ok_or_else(|| error("Expected one delivery bay per lane"))?;
        let mut pushers = BTreeSet::new();
        let mut beds = BTreeSet::new();
        for (job, lane) in lanes {
            let bay = bays.get(job).ok_or_else(|| error("Missing delivery bay"))?;
            let y = coordinate(lane, "slot_y_mm")?;
            let pusher = body(&bay["pusher"])?;
            let face = geom(&bay["face"], 6)?;
            let slide = axis(&bay["slide"])?;
            if !pushers.insert(pusher)
                || model["body_parentid"][pusher] != truck
                || !aligned("body_quat", pusher)?
                || (number(model, "body_pos", 3 * pusher)? - 0.075).abs() > 1e-9
                || (number(model, "body_pos", 3 * pusher + 1)? - y).abs() > 1e-9
                || slide.velocity
                || slide.neutral != 0.
                || model["qpos0"][slide.q] != 0.0
                || !owned(pusher).eq([slide.j])
                || model["jnt_type"][slide.j] != 2
                || model["jnt_axis"][3 * slide.j] != -1.0
                || model["geom_bodyid"][face] != pusher
                || !aligned("geom_quat", face)?
                || model["geom_pos"][3 * face + 1] != 0.0
                || (number(model, "geom_pos", 3 * face)? - number(model, "geom_size", 3 * face)?
                    + 0.008)
                    .abs()
                    > 1e-9
            {
                return Err(error("Expected independent truck-mounted delivery pusher"));
            }
            let bed = geom(&bay["bed"], 6)?;
            if !beds.insert(bed)
                || !aligned("geom_quat", bed)?
                || !receiving_bed(model, bed, route, bay, y, half_width)?
            {
                return Err(error("Expected matching fixed delivery bed"));
            }
        }
    }
    if let Some(plan) = spec.get("round_trips") {
        reload::validate(config, model, axis(&plan["feeder"])?, truck)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn delivery_requires_world_frame_slides_then_centered_yaw() {
        let mut model = json!({
            "jnt_type": [2,2,2,3],
            "jnt_axis": [1,0,0, 0,1,0, 0,0,1, 0,0,1],
            "jnt_pos": [0,0,0, 0,0,0, 0,0,0, 0,0,0]
        });
        let four = [0, 1, 2, 3];
        assert!(chassis_axes(&model, &[1, 2], false));
        assert!(!chassis_axes(&model, &[1, 2], true));
        assert!(chassis_axes(&model, &four, true));
        assert!(!chassis_axes(&model, &four, false));
        assert!(!chassis_axes(&model, &[0, 1, 3, 2], true));
        model["jnt_pos"][9] = json!(0.1);
        assert!(!chassis_axes(&model, &four, true));
    }

    #[test]
    fn receiving_bed_supports_the_whole_carton_in_the_paired_slot() {
        let bed = json!({
            "geom_bodyid":[0], "geom_pos":[0.451, 5.4, -0.0055], "geom_size":[0.071,0.05,0.005]
        });
        let bay = json!({"slot_y_mm":5400});
        let valid = |x, y| {
            let route = json!({"target_x_mm":628,"target_y_mm":y,"receiver_x_mm":x});
            receiving_bed(&bed, 0, &route, &bay, -0.540, 0.1).unwrap()
        };
        assert!(valid(463, 5940));
        // The center still lies on the bed, but part of the carton overhangs.
        assert!(!valid(515, 5940));
        assert!(!valid(463, 6060));
    }
}
