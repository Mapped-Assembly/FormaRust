//! Only the motion observer may advance this ledger. Rejected claims have
//! evidence, but never a receipt, physical command or change of revision.
use super::{
    plan::{Pallet, Separation},
    *,
};

#[derive(Clone)]
pub(super) struct Stock {
    pub live: Live,
    pub conflicts: Vec<Value>,
    pub verified: usize,
}

fn reserve(lot: &str, amount: Value, tool: Option<&str>) -> Value {
    json!({"kind":"reserve","lot":lot,"amount":amount,"tool":tool})
}

fn pieces(b: &Pallet) -> Value {
    json!({"material":b.material,"quantity":b.quantity,"unit":"piece"})
}

impl Stock {
    pub fn new(p: &Plan) -> Result<Self, Error> {
        let inv = &p.inventory;
        let (owners, tool) = match (&p.transport, &p.separation) {
            (Some(t), None) if inv["initial"] == json!([]) && inv["warehouse"].is_object() => {
                (std::slice::from_ref(&t.operator), &t.tool)
            }
            (None, Some(s))
                if inv["initial"].as_array().is_some_and(|v| v.len() == 1)
                    && inv["warehouse"].is_null()
                    && inv["capacity"].as_u64().is_some_and(|n| n >= 3) =>
            {
                (&s.competitors[..], &s.tool)
            }
            _ => return Err(invalid()),
        };
        if !inv["machines"].as_array().is_some_and(|m| {
            m.len() == owners.len() && owners.iter().all(|o| m.iter().any(|id| id == o))
        }) || inv["tools"] != json!([tool])
        {
            return Err(invalid());
        }
        let live = Live::bind(inv, |name| owners.iter().any(|m| m == name))?;
        if let Some(s) = &p.separation {
            let lot = &live.state["lots"][&s.lot];
            let total = s
                .sections
                .iter()
                .try_fold(0u64, |sum, b| sum.checked_add(b.quantity))
                .ok_or_else(invalid)?;
            if lot["quantity"] != total || lot["unit"] != "mg" {
                return Err(invalid());
            }
        }
        Ok(Self {
            live,
            conflicts: vec![],
            verified: 0,
        })
    }

    fn revision(&self) -> u64 {
        self.live.state["revision"].as_u64().unwrap()
    }

    fn apply(&mut self, owner: &str, id: &str, tick: u64, action: Value) -> Result<(), Error> {
        self.live.measured(
            json!({"operation":id,"owner":owner,"tick":tick,
            "expected_revision":self.revision(),"action":action}),
            tick,
        )
    }

    fn contest(
        &mut self,
        owner: &str,
        tick: u64,
        revision: u64,
        action: Value,
    ) -> Result<(), Error> {
        let command = json!({"operation":format!("contender-{}",self.conflicts.len()),
            "owner":owner,"tick":tick,"expected_revision":revision,"action":action});
        match self.live.measured(command.clone(), tick) {
            Err(e) if matches!(e.code.as_str(), "REVISION" | "RESERVED" | "BUSY") => {
                self.conflicts
                    .push(json!({"owner":owner,"tick":tick,"revision":self.revision(),
                    "code":e.code,"request":command}));
                Ok(())
            }
            Err(e) => Err(e),
            Ok(()) => Err(fail("Conflicting inventory claim was accepted")),
        }
    }

    // Before moving a tool, require a matching owner and a live reservation
    // covering the exact stock the next physical stroke will handle.
    pub fn authorize(&self, p: &Plan, step: &Step) -> Result<(), Error> {
        let (owner, tool, lot, quantity) = if let Some(t) = &p.transport {
            if matches!(step.phase, Stage | Feed | Release) {
                return Ok(());
            }
            let b = &t.loads[step.lane];
            (&t.operator, &t.tool, &b.lot, b.quantity)
        } else {
            if step.phase == Stage {
                return Ok(());
            }
            let s = p.separation.as_ref().ok_or_else(invalid)?;
            let i = step.lane;
            let lot = if i == 0 {
                &s.lot
            } else {
                s.sections[i - 1].remainder.as_ref().ok_or_else(invalid)?
            };
            let qty = if i == 0 {
                self.live.state["lots"][lot]["quantity"]
                    .as_u64()
                    .ok_or_else(invalid)?
            } else {
                s.sections[i].quantity
            };
            (&s.competitors[usize::from(i == 2)], &s.tool, lot, qty)
        };
        let claims = self.live.state["reservations"]
            .as_object()
            .ok_or_else(invalid)?;
        if !claims.values().any(|r| {
            r["owner"] == *owner
                && r["lot"] == *lot
                && r["tool"] == *tool
                && r["amount"]["quantity"] == quantity
        }) {
            return Err(fail("Missing routing reservation or tool"));
        }
        Ok(())
    }

    pub fn finish(
        &mut self,
        p: &Plan,
        step: &Step,
        next: Option<&Step>,
        tick: u64,
    ) -> Result<(), Error> {
        if let Some(t) = &p.transport {
            let owner = &t.operator;
            let b = &t.loads[step.lane];
            match step.phase {
                Release => {
                    for &i in &step.feed {
                        let l = &t.loads[i];
                        self.apply(
                            owner,
                            &format!("receive-{}", l.lot),
                            tick,
                            json!({"kind":"receive","delivery":l.delivery,
                                "entity":{"id":l.lot,"components":[pieces(l)]}}),
                        )?;
                    }
                }
                Seat => self.apply(
                    owner,
                    &format!("store-{}", b.lot),
                    tick,
                    json!({"kind":"store","lot":b.lot}),
                )?,
                Withdraw => {
                    self.apply(owner,&format!("ship-{}",b.lot),tick,json!({"kind":"dispatch",
                        "reservation":format!("hold-{}",b.lot),"shipment":b.lot,"destination":b.destination}))?;
                    self.verified += 1;
                }
                _ => {}
            }
            if let Some(step) = next {
                if step.phase == Feed && step.feed.iter().any(|&i| t.loads[i].arrival > tick) {
                    return Err(fail("Inbound load has not arrived"));
                }
                if step.phase == Index {
                    let next = &t.loads[step.lane];
                    self.apply(
                        owner,
                        &format!("hold-{}", next.lot),
                        tick,
                        reserve(&next.lot, pieces(next), Some(&t.tool)),
                    )?;
                }
            }
        } else if let Some(s) = &p.separation {
            self.allocate(s, step, tick)?;
        }
        Ok(())
    }

    fn allocate(&mut self, s: &Separation, step: &Step, tick: u64) -> Result<(), Error> {
        let [first, second] = &s.competitors;
        if step.phase == Stage {
            // Both requests observed the same revision. Resolve ties in
            // declared order, then let the loser refresh against live stock.
            let rev = self.revision();
            let stock = self.live.state["lots"][&s.lot].clone();
            let request = reserve(&s.lot, stock.clone(), Some(&s.tool));
            self.apply(first, "a", tick, request.clone())?;
            self.contest(second, tick, rev, request)?;
            self.contest(second, tick, self.revision(), reserve(&s.lot, stock, None))?;
        }
        if step.phase != Reset {
            return Ok(());
        }
        let i = step.lane;
        let b = &s.sections[i];
        let (owner, id, hold) = [
            (first, "cut", "a"),
            (first, "second", "left"),
            (second, "last", "grip"),
        ][i];
        let mut used = self.live.state["reservations"][hold]["amount"].clone();
        used["quantity"] = json!(b.quantity);
        self.apply(
            owner,
            id,
            tick,
            json!({"kind":"commit","reservation":hold,"used":used,
            "product":b.product,"remainder":b.remainder}),
        )?;
        self.verified += 1;
        if i == 0 {
            // The waiting machine gets first refusal on the offcut. Split
            // its whole-lot claim after the other order requests the clamp.
            let offcut = b.remainder.as_deref().ok_or_else(invalid)?;
            let mut amount = self.live.state["lots"][offcut].clone();
            self.apply(
                second,
                "hold",
                tick,
                reserve(offcut, amount.clone(), Some(&s.tool)),
            )?;
            amount["quantity"] = json!(s.sections[1].quantity);
            let left = reserve(offcut, amount.clone(), Some(&s.tool));
            self.contest(first, tick, self.revision(), left.clone())?;
            self.apply(
                second,
                "cancel",
                tick,
                json!({"kind":"release","reservation":"hold"}),
            )?;
            self.apply(first, "left", tick, left)?;
            amount["quantity"] = json!(s.sections[2].quantity);
            self.apply(second, "right", tick, reserve(offcut, amount, None))?;
        } else if i == 1 {
            // The split retargets the outstanding quantity to the tail.
            // Acquire the tool as well before the second machine can move.
            let tail = b.remainder.as_deref().ok_or_else(invalid)?;
            let right = &self.live.state["reservations"]["right"];
            if right["lot"] != tail || right["owner"] != *second {
                return Err(invalid());
            }
            let amount = right["amount"].clone();
            self.apply(
                second,
                "handover",
                tick,
                json!({"kind":"release","reservation":"right"}),
            )?;
            self.apply(second, "grip", tick, reserve(tail, amount, Some(&s.tool)))?;
        }
        Ok(())
    }
}
