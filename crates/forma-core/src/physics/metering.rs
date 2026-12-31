//! A carrier can touch bottles. Each metering head can only contact its own
//! spring follower. Neither bottles nor followers can have powered joints.
use super::{
    error,
    guided::{Bank, Mask, DOWN, X, Y, Z},
    Binding, Error, Value,
};
use std::collections::BTreeSet;

fn invalid() -> Error {
    error("Invalid metering geometry")
}

pub(super) fn validate(plan: &Value, m: &Value, bindings: &[Binding]) -> Result<(), Error> {
    let benches = plan["benches"].as_array().ok_or_else(invalid)?;
    if !(1..=8).contains(&benches.len()) || bindings.len() != 3 + 5 * benches.len() {
        return Err(invalid());
    }
    let mut bank = Bank::new(m, bindings, invalid)?;
    let base = bank.base(&benches[0]["intake"])?;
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
        || !bank.complete()
    {
        return Err(invalid());
    }
    Ok(())
}
