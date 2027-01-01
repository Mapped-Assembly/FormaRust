//! Bind production evidence to passive stock, fixed beds and powered tools
//! in the compiled plant. Mask paths are symmetric and closed to extra bodies.
use super::{
    error,
    guided::{Bank, DOWN, X, Y, Z},
    number, Binding, Error, Value,
};
use std::collections::BTreeSet;

fn invalid() -> Error {
    error("Invalid production geometry")
}

fn mass(model: &Value, body: usize, kg: f64) -> Result<(), Error> {
    if (number(model, "body_mass", body)? - kg).abs() > 1e-10 {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn validate(plan: &Value, m: &Value, bindings: &[Binding]) -> Result<(), Error> {
    let (gantry, cut) = match (plan.get("gantry"), plan.get("machining")) {
        (Some(g), None) => (Some(g), None),
        (None, Some(c)) => (None, Some(c)),
        _ => return Err(invalid()),
    };
    let mut bank = Bank::with_spindle(m, bindings, cut.map(|c| &c["spindle"]), invalid)?;
    if let Some(g) = gantry {
        let base = bank.base(&g["floor"])?;
        let floor = bank.body(&g["floor"])?;
        bank.claim(floor, base, &[], None)?;
        let x = bank.tool(&"axis-x".into(), base, X)?;
        let y = bank.tool(&"axis-y".into(), x, Y)?;
        let z = bank.tool(&"axis-z".into(), y, DOWN)?;
        let left = bank.tool(&"axis-left".into(), z, X)?;
        let right = bank.tool(&"axis-right".into(), z, [-1., 0., 0.])?;
        if left != bank.body(&g["left"])? || right != bank.body(&g["right"])? {
            return Err(invalid());
        }
        let mut loads = BTreeSet::new();
        for unit in g["units"].as_array().ok_or_else(invalid)? {
            let body = bank.body(&unit["body"])?;
            bank.claim(body, base, &[X, Y, Z], None)?;
            mass(m, body, 0.025)?;
            loads.insert(body);
        }
        for driver in [left, right, floor] {
            if bank.targets(driver) != loads {
                return Err(invalid());
            }
        }
        for &body in &loads {
            let mut allowed = loads.clone();
            allowed.remove(&body);
            allowed.extend([left, right, floor]);
            if bank.targets(body) != allowed {
                return Err(invalid());
            }
        }
    } else if let Some(c) = cut {
        let base = bank.base(&c["bed"])?;
        let bed = bank.body(&c["bed"])?;
        let tray = bank.body(&c["tray"])?;
        bank.claim(bed, base, &[], None)?;
        bank.claim(tray, base, &[], None)?;
        let plate = bank.tool(&"axis-fixture-plate".into(), base, X)?;
        let press = bank.tool(&"axis-jig-press".into(), plate, DOWN)?;
        let feed = bank.tool(&"axis-feed".into(), base, Y)?;
        let quill = bank.tool(&"axis-quill".into(), plate, DOWN)?;
        let tip = bank.tool(&"axis-spindle".into(), quill, Z)?;
        let bushing = bank.body(&c["bushing"])?;
        bank.breakaway(bushing, plate, &[Z])?;
        if plate != bank.body(&c["plate"])?
            || press != bank.body(&c["press"])?
            || feed != bank.body(&c["feed"])?
            || tip != bank.body(&c["spindle"])?
            || bank.targets(bushing) != BTreeSet::from([press, plate])
        {
            return Err(invalid());
        }
        let mut blanks = BTreeSet::new();
        let mut cores = BTreeSet::new();
        let mut bolts = BTreeSet::new();
        let mut keys = BTreeSet::new();
        for (i, l) in c["lanes"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .enumerate()
        {
            let blank = bank.body(&l["blank"])?;
            let core = bank.body(&l["core"])?;
            let bolt = bank.body(&l["bolt"])?;
            bank.claim(blank, base, &[Y, Z], None)?;
            bank.breakaway(core, base, &[Y, Z])?;
            bank.claim(bolt, base, &[X, Z], None)?;
            mass(m, blank, 0.040)?;
            mass(m, core, 0.004)?;
            mass(m, bolt, 0.008)?;
            blanks.insert(blank);
            cores.insert(core);
            bolts.insert(bolt);
            for (part, axis) in [("collar", DOWN), ("key", X)] {
                let tool = bank.tool(&format!("axis-{part}-{}", i + 1).into(), base, axis)?;
                if tool != bank.body(&l[part])? {
                    return Err(invalid());
                }
                keys.insert(tool);
            }
        }
        for (bodies, targets) in [
            (BTreeSet::from([bed, feed]), blanks.clone()),
            (BTreeSet::from([tip, tray]), cores.clone()),
            (keys.clone(), bolts.clone()),
            (
                cores.clone(),
                blanks.iter().copied().chain([tip, tray]).collect(),
            ),
            (bolts.clone(), blanks.union(&keys).copied().collect()),
            (
                blanks,
                cores.union(&bolts).copied().chain([bed, feed]).collect(),
            ),
        ] {
            if bodies.iter().any(|b| bank.targets(*b) != targets) {
                return Err(invalid());
            }
        }
    }
    if !bank.complete() {
        return Err(invalid());
    }
    Ok(())
}
