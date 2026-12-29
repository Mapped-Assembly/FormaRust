//! Validate the finite queue before the first stroke. Reload stock must
//! occupy a supported lane, with a distinct fingertip on the common comb.
use super::{coordinate, error, free_carton, id, length, number, Binding, Error, Value};
use std::collections::BTreeSet;

fn aligned(model: &Value, key: &str, index: usize) -> Result<bool, Error> {
    Ok((number(model, key, 4 * index)?.abs() - 1.).abs() < 1e-10)
}

fn covers(model: &Value, bed: usize, axis: usize, position: f64) -> Result<bool, Error> {
    let i = 3 * bed + axis;
    Ok((position - number(model, "geom_pos", i)?).abs() + 0.015
        <= number(model, "geom_size", i)? + 1e-9)
}

pub(super) fn validate(
    config: &Value,
    m: &Value,
    feeder: &Binding,
    truck: usize,
) -> Result<(), Error> {
    let spec = &config["truck_dispatch"];
    let plan = &spec["round_trips"];
    let route = &spec["delivery"];
    let reloads = plan["reloads"]
        .as_array()
        .filter(|v| (1..=2).contains(&v.len()))
        .ok_or_else(|| error("Invalid reload queue"))?;
    let lanes = spec["lanes"]
        .as_object()
        .ok_or_else(|| error("Missing truck lanes"))?;
    let body = |name: &Value| id(&m["body_names"], name);
    let geom = |name: &Value| id(&m["geom_names"], name);
    let comb = body(&m["joint_bodies"][feeder.j])?;
    if feeder.velocity
        || feeder.neutral != 0.
        || m["qpos0"][feeder.q] != 0.0
        || m["jnt_type"][feeder.j] != 2
        || m["jnt_axis"][3 * feeder.j + 1] != 1.0
        || m["body_parentid"][comb] != 0
        || !aligned(m, "body_quat", comb)?
        || m["jnt_bodyid"]
            .as_array()
            .is_none_or(|joints| joints.iter().filter(|&owner| owner == comb).count() != 1)
    {
        return Err(error("Invalid reload comb"));
    }
    let last_slot =
        coordinate(route, "receiver_x_mm")? + reloads.len() as f64 * length(plan, "pitch_mm")?;
    let mut cartons = BTreeSet::new();
    let mut fingers = BTreeSet::new();
    for job in lanes.keys() {
        cartons.insert(body(&config["transfer_contacts"][job]["payload"])?);
    }
    for (job, lane) in lanes {
        let receiver = geom(&route["bays"][job]["bed"])?;
        let bed = geom(&config["transfer_contacts"][job]["support_geom"])?;
        if !covers(m, receiver, 0, last_slot)? || !aligned(m, "geom_quat", bed)? {
            return Err(error("Invalid reload bed capacity"));
        }
        let center = number(m, "body_pos", 3 * truck + 1)? + coordinate(lane, "slot_y_mm")?;
        let support = number(m, "geom_pos", 3 * bed + 2)? + number(m, "geom_size", 3 * bed + 2)?;
        for reload in reloads {
            let stock = &reload["stock"][job];
            let payload = body(&stock["payload"])?;
            let carton = geom(&stock["payload_geom"])?;
            let x = number(m, "body_pos", 3 * payload)?;
            let y = number(m, "body_pos", 3 * payload + 1)?;
            let z = number(m, "body_pos", 3 * payload + 2)?;
            let stroke = coordinate(reload, "feed_mm")?;
            let offset = (center - y) * stroke.signum();
            if !cartons.insert(payload)
                || !free_carton(m, payload, carton)?
                || !aligned(m, "body_quat", payload)?
                || (z - support - 0.015).abs() > 1e-9
                || !covers(m, bed, 0, x)?
                || !covers(m, bed, 1, y)?
                || !(0.030..=stroke.abs()).contains(&offset)
            {
                return Err(error("Invalid reload carton"));
            }
            let finger = geom(&reload["fingers"][job])?;
            let origin = |i: usize| -> Result<f64, Error> {
                Ok(number(m, "body_pos", 3 * comb + i)? + number(m, "geom_pos", 3 * finger + i)?)
            };
            // A stroke ends with the contact face one carton radius behind
            // its lane center. Runtime contact and release are still required.
            let end = origin(1)?
                + stroke
                + stroke.signum() * (number(m, "geom_size", 3 * finger + 1)? + 0.015);
            if !fingers.insert(finger)
                || m["geom_type"][finger] != 6
                || m["geom_bodyid"][finger] != comb
                || !aligned(m, "geom_quat", finger)?
                || (origin(0)? - x).abs() > 1e-9
                || (origin(2)? - z).abs() > number(m, "geom_size", 3 * finger + 2)?
                || (end - center).abs() > 1e-9
            {
                return Err(error("Invalid reload finger"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn receiving_capacity_must_cover_the_last_carton() {
        let shelf = json!({"geom_pos":[0.431, 5.4, -0.0055], "geom_size":[0.091, 0.05, 0.005]});
        for slot in [0.395, 0.440, 0.485] {
            assert!(covers(&shelf, 0, 0, slot).unwrap());
        }
        assert!(!covers(&shelf, 0, 0, 0.510).unwrap());
    }

    #[test]
    fn a_feeder_attachment_cannot_substitute_for_free_stock() {
        let mut m = json!({
            "jnt_bodyid":[1,2], "jnt_type":[2,0], "geom_bodyid":[2],
            "geom_pos":[0.0,0.0,0.0], "geom_size":[0.015,0.015,0.015],
            "geom_quat":[1.0,0.0,0.0,0.0], "geom_type":[6],
        });
        assert!(free_carton(&m, 2, 0).unwrap());
        m["geom_bodyid"][0] = json!(1);
        assert!(!free_carton(&m, 2, 0).unwrap());
        assert!(!free_carton(&m, 1, 0).unwrap());
    }
}
