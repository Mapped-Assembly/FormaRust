//! Finite resource planning. A route is a proposal, never a machine receipt.
use crate::Error;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

type Stock = BTreeMap<String, u32>;

/// A host-authored transformation, with integer quantities in declared resource units.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operation {
    /// Unique capability identifier.
    pub id: String,
    /// Required equipment instance.
    pub machine: String,
    /// Material removed by one batch.
    pub inputs: Stock,
    /// Material yielded by one batch.
    pub outputs: Stock,
    /// Fixtures or tools reserved but not consumed during a batch.
    #[serde(default)]
    pub tools: Stock,
}

/// A serial job starting at a measured inventory snapshot.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    /// Available equipment IDs.
    pub machines: BTreeSet<String>,
    /// Nonzero available quantities.
    pub stock: Stock,
    /// Exact final quantities for selected resources. Other stock may remain.
    pub goal: Stock,
    /// Unordered capabilities, never an ordered program.
    pub operations: Vec<Operation>,
    /// Maximum distinct projected inventories.
    #[serde(deserialize_with = "state_limit")]
    pub state_limit: usize,
}

// Decode the same integer domain on wasm32 and native. A value too large for
// usize must still reach the planner's invalid-order check and never wrap.
fn state_limit<'de, D: serde::Deserializer<'de>>(input: D) -> Result<usize, D::Error> {
    Ok(usize::try_from(u64::deserialize(input)?).unwrap_or(usize::MAX))
}

/// Search results distinguish proof of infeasibility from bounded exhaustion.
#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Decision {
    /// Measured inventory already satisfies the goal.
    Complete,
    /// Shortest feasible route by number of batches.
    Proposed {
        /// Ordered operation IDs. Only the first is applicable to this snapshot.
        route: Vec<String>,
        /// Expected inventory after the first operation, for independent reconciliation.
        expected: Stock,
    },
    /// All reachable states exhausted.
    Unreachable,
    /// Search did not reach a conclusion.
    SearchLimit,
}

fn invalid(message: &str) -> Error {
    Error::new("invalid_production_order", "production", message)
}

impl Operation {
    fn apply(&self, stock: &Stock) -> Result<Option<Stock>, Error> {
        let mut next = stock.clone();
        for (k, n) in &self.inputs {
            let Some(left) = next.get(k).copied().unwrap_or(0).checked_sub(*n) else {
                return Ok(None);
            };
            if left == 0 {
                next.remove(k);
            } else {
                next.insert(k.clone(), left);
            }
        }
        if self
            .tools
            .iter()
            .any(|(k, n)| next.get(k).unwrap_or(&0) < n)
        {
            return Ok(None);
        }
        for (k, n) in &self.outputs {
            let v = next.entry(k.clone()).or_default();
            *v = v
                .checked_add(*n)
                .ok_or_else(|| invalid("Quantity overflow"))?;
        }
        Ok(Some(next))
    }
}

impl Order {
    /// Deterministically search serial transformations without mutating inventory.
    pub fn plan(&self) -> Result<Decision, Error> {
        let valid = |s: &Stock| s.iter().all(|(k, v)| !k.trim().is_empty() && *v > 0);
        if !(1..=10000).contains(&self.state_limit)
            || self.operations.len() > 128
            || self.goal.is_empty()
            || !valid(&self.goal)
            || !valid(&self.stock)
            || self.machines.iter().any(|id| id.trim().is_empty())
        {
            return Err(invalid("Invalid goal, stock, equipment or search bounds"));
        }
        let mut catalog = BTreeMap::new();
        for op in &self.operations {
            if op.id.trim().is_empty()
                || op.machine.trim().is_empty()
                || op.inputs.is_empty()
                || op.outputs.is_empty()
                || !valid(&op.inputs)
                || !valid(&op.outputs)
                || !valid(&op.tools)
                || catalog.insert(op.id.as_str(), op).is_some()
            {
                return Err(invalid("Invalid or duplicate operation"));
            }
        }
        let done = |s: &Stock| self.goal.iter().all(|(k, v)| s.get(k) == Some(v));
        if done(&self.stock) {
            return Ok(Decision::Complete);
        }
        let mut queue = VecDeque::from([(self.stock.clone(), 0usize)]);
        let mut seen = BTreeSet::from([self.stock.clone()]);
        let mut parents = vec![(0usize, "")];
        while let Some((state, index)) = queue.pop_front() {
            for (&id, op) in &catalog {
                if !self.machines.contains(&op.machine) {
                    continue;
                }
                let Some(next) = op.apply(&state)? else {
                    continue;
                };
                if seen.contains(&next) {
                    continue;
                }
                if seen.len() >= self.state_limit {
                    return Ok(Decision::SearchLimit);
                }
                if done(&next) {
                    let mut route = vec![id.to_owned()];
                    let mut cursor = index;
                    while cursor != 0 {
                        let (prev, step) = parents[cursor];
                        route.push(step.to_owned());
                        cursor = prev;
                    }
                    route.reverse();
                    let expected = catalog[route[0].as_str()]
                        .apply(&self.stock)?
                        .ok_or_else(|| invalid("Inconsistent route"))?;
                    return Ok(Decision::Proposed { route, expected });
                }
                seen.insert(next.clone());
                queue.push_back((next, parents.len()));
                parents.push((index, id));
            }
        }
        Ok(Decision::Unreachable)
    }
}
