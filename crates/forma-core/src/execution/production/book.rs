//! Resolve the planner's next resource counts to disjoint physical lots.
//! Preflight runs on a projection. Only the observer owns the actual book.
use super::*;
use crate::production::{Decision, Order};

#[derive(Clone, Debug, Serialize)]
pub(super) struct Lot {
    pub resource: String,
    pub bodies: Vec<String>,
}

#[derive(Clone, Default)]
pub(super) struct Book {
    pub lots: BTreeMap<String, Lot>,
    pub scrap: Vec<String>,
    pub receipts: Vec<Ticket>,
}

#[derive(Clone, Serialize)]
pub(super) struct Ticket {
    pub operation: String,
    pub machine: String,
    pub inputs: Vec<String>,
    pub tools: Vec<String>,
    pub output: String,
    resource: String,
    bodies: Vec<String>,
    scrap: Option<String>,
    tick: u64,
}

impl Book {
    pub fn open(&mut self, id: &str, resource: &str, bodies: Vec<String>) -> Result<(), Error> {
        identifier(id, "production.lot")?;
        identifier(resource, "production.resource")?;
        let mut seen: BTreeSet<_> = self.lots.values().flat_map(|l| l.bodies.iter()).collect();
        if self.lots.contains_key(id) || bodies.is_empty() || bodies.iter().any(|b| !seen.insert(b))
        {
            return Err(invalid());
        }
        self.lots.insert(
            id.into(),
            Lot {
                resource: resource.into(),
                bodies,
            },
        );
        Ok(())
    }

    pub fn stock(&self) -> BTreeMap<String, u32> {
        let mut stock = BTreeMap::new();
        for lot in self.lots.values() {
            *stock.entry(lot.resource.clone()).or_default() += 1;
        }
        stock
    }

    // Apply a single proposed operation to a private copy. A second tool
    // request may never borrow the same unit as a consumed input.
    pub fn propose(
        &mut self,
        order: &mut Order,
        operation: &str,
        inputs: &[String],
        output: &str,
        scrap: Option<&str>,
    ) -> Result<(), Error> {
        identifier(output, "production.output")?;
        let Decision::Proposed { route, expected } = order.plan()? else {
            return Err(invalid());
        };
        let op = order
            .operations
            .iter()
            .find(|o| o.id == operation)
            .ok_or_else(invalid)?;
        let (resource, amount) = op.outputs.first_key_value().ok_or_else(invalid)?;
        if self.stock() != order.stock
            || route[0] != operation
            || op.outputs.len() != 1
            || *amount != 1
            || self.lots.contains_key(output)
            || self
                .receipts
                .iter()
                .any(|t| t.inputs.iter().any(|id| id == output))
        {
            return Err(invalid());
        }
        let mut used = BTreeMap::new();
        let mut bodies = vec![];
        let mut selected = BTreeSet::new();
        for id in inputs {
            if !selected.insert(id) {
                return Err(invalid());
            }
            let lot = self.lots.get(id).ok_or_else(invalid)?;
            *used.entry(lot.resource.clone()).or_insert(0u32) += 1;
            // The first input stays in place for joins. Every other
            // stack is taken off its bed one piece at a time, top first.
            if inputs.len() > 1 && bodies.is_empty() {
                bodies.extend(lot.bodies.iter().cloned());
            } else {
                bodies.extend(lot.bodies.iter().rev().cloned());
            }
        }
        if used != op.inputs {
            return Err(invalid());
        }
        let mut tools = Vec::new();
        for (kind, count) in &op.tools {
            let available = self
                .lots
                .iter()
                .filter(|(id, lot)| !selected.contains(*id) && lot.resource == *kind)
                .take(*count as usize)
                .map(|(id, _)| id.clone())
                .collect::<Vec<_>>();
            if available.len() != *count as usize {
                return Err(invalid());
            }
            tools.extend(available);
        }
        if let Some(body) = scrap {
            let index = bodies.iter().position(|b| b == body).ok_or_else(invalid)?;
            bodies.remove(index);
            if bodies.is_empty() {
                return Err(invalid());
            }
        }
        self.commit(
            Ticket {
                operation: operation.into(),
                machine: op.machine.clone(),
                inputs: inputs.to_vec(),
                tools,
                output: output.into(),
                resource: resource.clone(),
                bodies,
                scrap: scrap.map(String::from),
                tick: 0,
            },
            0,
        )?;
        if self.stock() != expected {
            return Err(invalid());
        }
        order.stock = expected;
        Ok(())
    }

    pub fn commit(&mut self, mut receipt: Ticket, tick: u64) -> Result<(), Error> {
        if receipt
            .inputs
            .iter()
            .chain(&receipt.tools)
            .any(|id| !self.lots.contains_key(id))
            || self.lots.contains_key(&receipt.output)
        {
            return Err(invalid());
        }
        for id in &receipt.inputs {
            self.lots.remove(id);
        }
        if let Some(offcut) = &receipt.scrap {
            self.scrap.push(offcut.clone());
        }
        self.lots.insert(
            receipt.output.clone(),
            Lot {
                resource: receipt.resource.clone(),
                bodies: receipt.bodies.clone(),
            },
        );
        receipt.tick = tick;
        self.receipts.push(receipt);
        Ok(())
    }
}
