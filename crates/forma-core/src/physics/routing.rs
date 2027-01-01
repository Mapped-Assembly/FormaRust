//! Validate passive loads, permitted contact paths and conserved payload mass
//! using the compiled plant. Both adapters supply the same model metadata.
use super::{
    error,
    guided::{Bank, Mask, DOWN, X, Y, Z},
    number, Binding, Error, Value,
};
use std::collections::BTreeSet;

fn invalid() -> Error {
    error("Invalid routing geometry")
}

pub(super) fn validate(plan: &Value, m: &Value, bindings: &[Binding]) -> Result<(), Error> {
    let mut bank = Bank::new(m, bindings, invalid)?;
    let (model, rows, freedom) = match (plan.get("transport"), plan.get("separation")) {
        (Some(t), None) => (t, t["loads"].as_array(), [Y, Z]),
        (None, Some(s)) => (s, s["sections"].as_array(), [X, Z]),
        _ => return Err(invalid()),
    };
    let rows = rows
        .filter(|r| (1..=16).contains(&r.len()))
        .ok_or_else(invalid)?;
    let base = bank.base(&rows[0]["source"])?;
    let gate = bank.tool(&model["gate_axis"], base, Z)?;
    let mut loads = BTreeSet::new();
    let fork = if plan.get("transport").is_some() {
        let x = bank.tool(&model["shuttle_axis"], base, X)?;
        let y = bank.tool(&model["reach_axis"], x, Y)?;
        if bank.masks[x] != Mask::default() || bank.masks[y] != Mask::default() {
            return Err(invalid());
        }
        Some(bank.tool(&model["fork_axis"], y, Z)?)
    } else {
        let head = bank.tool(&model["clamp_axis"], base, DOWN)?;
        let shoe = bank.body(&model["shoe"])?;
        bank.claim(shoe, base, &[DOWN], None)?;
        if bank.targets(head) != BTreeSet::from([shoe])
            || bank.targets(shoe) != BTreeSet::from([head])
        {
            return Err(invalid());
        }
        None
    };
    for row in rows {
        let load = bank.body(&row["payload"])?;
        let quantity = row["quantity"]
            .as_u64()
            .filter(|q| *q > 0)
            .ok_or_else(invalid)?;
        bank.claim(load, base, &freedom, None)?;
        loads.insert(load);
        let mut targets = BTreeSet::new();
        let mut racks = vec![&row["source"]];
        let mass = if let Some(fork) = fork {
            targets.insert(fork);
            targets.insert(bank.tool(&row["feed_axis"], base, Y)?);
            racks.extend([&row["dock"], &row["bay"]]);
            let unit = row["unit_mass_mg"]
                .as_u64()
                .filter(|q| *q > 0)
                .ok_or_else(invalid)?;
            let tare = row["tare_mg"].as_u64().ok_or_else(invalid)?;
            quantity
                .checked_mul(unit)
                .and_then(|q| q.checked_add(tare))
                .ok_or_else(invalid)?
        } else {
            let drives = row["drives"]
                .as_array()
                .filter(|ds| ds.len() == 2)
                .ok_or_else(invalid)?;
            let start = number(row, "origin_mm", 0)?;
            for d in drives {
                let dir = (number(d, "destination_mm", 0)? - start).signum();
                targets.insert(bank.tool(&d["axis"], base, [dir, 0., 0.])?);
                racks.push(&d["support"]);
            }
            quantity
        };
        if (number(m, "body_mass", load)? * 1e6 - mass as f64).abs() > 1e-5 {
            return Err(invalid());
        }
        for rack in racks {
            let support = bank.body(rack)?;
            bank.claim(support, base, &[], None)?;
            targets.insert(support);
        }
        if bank.masks[gate].interacts(bank.masks[load]) {
            targets.insert(gate);
        }
        if bank.targets(load) != targets {
            return Err(invalid());
        }
    }
    let stops = bank.targets(gate);
    if stops.is_empty() || !stops.is_subset(&loads) || !bank.complete() {
        return Err(invalid());
    }
    Ok(())
}
