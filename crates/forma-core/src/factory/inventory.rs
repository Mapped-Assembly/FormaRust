//! Revisioned inventory. Persist only the opening and accepted commands.
//! Each call replays a bounded journal into a private candidate. Hosts serialize
//! read/modify/publish and acknowledge only after durable publication.
use super::{failure, Action, Event, Ledger, Opening};
use crate::{
    identifier,
    lifecycle::{Amount, Entity, Exit, Location},
    Error,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const VERSION: &str = "forma.inventory/1";
const LIMIT: usize = 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_id: String,
    account: String,
    capacity: u32,
    initial: Vec<Opening>,
    machines: BTreeSet<String>,
    tools: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    warehouse: Option<Warehouse>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Warehouse {
    dock: String,
    receiving_slots: u32,
    dispatch_per_tick: u32,
}

impl Manifest {
    fn warehouse(&self) -> Result<&Warehouse, Error> {
        self.warehouse
            .as_ref()
            .ok_or_else(|| failure("WAREHOUSE", "warehouse"))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    opening: Manifest,
    commands: Vec<Command>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Open(Manifest),
    Inspect,
    Preview(Command),
    Apply(Command),
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    operation: String,
    owner: String,
    expected_revision: u64,
    tick: u64,
    action: Effect,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Effect {
    Receive {
        delivery: String,
        entity: Entity,
    },
    Store {
        lot: String,
    },
    Dispatch {
        reservation: String,
        shipment: String,
        destination: String,
    },
    Reserve {
        lot: String,
        amount: Amount,
        tool: Option<String>,
    },
    Release {
        reservation: String,
    },
    Commit {
        reservation: String,
        used: Amount,
        product: String,
        remainder: Option<String>,
    },
}

#[derive(Clone, Serialize)]
struct Hold {
    owner: String,
    lot: String,
    amount: Amount,
    tool: Option<String>,
}

/// A workcell owns complete inputs until its observer consumes or releases
/// them. A journal hold can follow a split without transferring authority.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Claim<'a> {
    ExclusiveInput { owner: &'a str, lot: &'a str },
    ExclusiveTool { owner: &'a str, lot: &'a str },
    TransferableHold(&'a Hold),
}

pub(crate) fn exclusive_claims<'a>(
    owner: &'a str,
    inputs: impl IntoIterator<Item = &'a String>,
    tools: &'a [String],
) -> Value {
    let mut claims = BTreeMap::new();
    for lot in inputs {
        claims.insert(lot, Claim::ExclusiveInput { owner, lot });
    }
    for lot in tools {
        claims.insert(lot, Claim::ExclusiveTool { owner, lot });
    }
    json!(claims)
}

/// Older snapshots have only reservations. Always compare those original
/// fields, and compare the entire claims map whenever present.
pub(crate) fn match_legacy_claims(replay: &mut Value, saved: &Value) {
    if saved.get("claims").is_none() {
        replay.as_object_mut().unwrap().remove("claims");
    }
}

// This flag is derived from the calling execution path, never a journal
// field. Only a pinned solver sequence may reserve a load at a receiving
// dock, and the normal store rule still applies before dispatch.
#[derive(Clone, Copy, PartialEq)]
enum Origin {
    Virtual,
    Simulated,
}

impl Origin {
    fn label(self) -> &'static str {
        match self {
            Self::Virtual => "virtual",
            Self::Simulated => "simulated",
        }
    }
}

struct Inventory {
    ledger: Ledger,
    holds: BTreeMap<String, Hold>,
    receipts: Vec<Value>,
    index: BTreeMap<String, usize>,
}

fn check_amount(amount: &Amount, stock: &Amount) -> Result<(), Error> {
    if amount.unit != stock.unit || amount.material != stock.material {
        return Err(failure("DIMENSION", "amount"));
    }
    if amount.quantity == 0 || amount.quantity > stock.quantity {
        return Err(failure("OVERDRAW", "amount"));
    }
    Ok(())
}

impl Inventory {
    fn new(m: &Manifest) -> Result<Self, Error> {
        if m.schema_id != VERSION {
            return Err(failure("SCHEMA", "schema_id"));
        }
        identifier(&m.account, "account")?;
        if m.initial.len() > m.capacity as usize || m.capacity == 0 {
            return Err(failure("CAPACITY", "capacity"));
        }
        if let Some(w) = &m.warehouse {
            identifier(&w.dock, "dock")?;
            if w.dock == m.account || w.receiving_slots == 0 || w.dispatch_per_tick == 0 {
                return Err(failure("WAREHOUSE", "warehouse"));
            }
        }
        for id in m.tools.iter().chain(&m.machines) {
            identifier(id, "resource")?;
        }
        for entry in &m.initial {
            if entry.at != m.account || entry.entity.components.len() != 1 {
                return Err(failure("ACCOUNT", "initial"));
            }
        }
        Ok(Self {
            ledger: Ledger::new(m.initial.clone())?,
            holds: BTreeMap::new(),
            receipts: vec![],
            index: BTreeMap::new(),
        })
    }

    fn stock(&self, lot: &str) -> Result<&Amount, Error> {
        if !self.ledger.active().contains_key(lot) {
            return Err(failure("MISSING", lot));
        }
        Ok(&self.ledger.record(lot).expect("active lot").components()[0])
    }

    fn occupied(&self, station: &str) -> usize {
        self.ledger
            .active()
            .values()
            .filter(|location| matches!(location,Location::At(at) if at==station))
            .count()
    }

    fn record(&mut self, c: &Command, station: &str, action: Action) -> Result<(), Error> {
        self.ledger.apply(Event {
            operation: c.operation.clone(),
            expected_revision: self.ledger.history().events.len() as u64,
            tick: c.tick,
            at: station.into(),
            action,
        })?;
        Ok(())
    }

    fn owned(&self, reservation: &str, owner: &str) -> Result<&Hold, Error> {
        let hold = self
            .holds
            .get(reservation)
            .ok_or_else(|| failure("NOT_RESERVED", "reservation"))?;
        if hold.owner != owner {
            return Err(failure("OWNER", "reservation"));
        }
        Ok(hold)
    }

    fn execute(
        &mut self,
        m: &Manifest,
        c: &Command,
        previous: &[Command],
        origin: Origin,
    ) -> Result<(), Error> {
        identifier(&c.operation, "operation")?;
        if self.index.contains_key(&c.operation) {
            return Err(failure("CONFLICT", "operation"));
        }
        if c.expected_revision != self.receipts.len() as u64 {
            return Err(failure("REVISION", "expected_revision"));
        }
        if previous.last().is_some_and(|p| p.tick > c.tick) {
            return Err(failure("TIME", "tick"));
        }
        if !m.machines.contains(&c.owner) {
            return Err(failure("OWNER", "owner"));
        }
        // Leave room to settle every outstanding reservation even at the journal limit.
        let needed = match c.action {
            Effect::Reserve { .. } => 2,
            Effect::Receive { .. } | Effect::Store { .. } => 1,
            Effect::Dispatch { .. } | Effect::Commit { .. } | Effect::Release { .. } => 0,
        };
        if previous.len() + self.holds.len() + needed > LIMIT {
            return Err(failure("LIMIT", "commands"));
        }
        match &c.action {
            Effect::Receive { delivery, entity } => {
                let w = m.warehouse()?;
                if entity.components.len() != 1 {
                    return Err(failure("ACCOUNT", "entity.components"));
                }
                if self.occupied(&w.dock) >= w.receiving_slots as usize {
                    return Err(failure("DOCK_FULL", "dock"));
                }
                self.record(
                    c,
                    &w.dock,
                    Action::Receive {
                        delivery: delivery.clone(),
                        entity: entity.clone(),
                    },
                )?;
            }
            Effect::Store { lot } => {
                let w = m.warehouse()?;
                if self.occupied(&m.account) >= m.capacity as usize {
                    return Err(failure("CAPACITY", "account"));
                }
                self.record(
                    c,
                    &w.dock,
                    Action::Transfer {
                        id: lot.clone(),
                        to: m.account.clone(),
                        carrier: c.owner.clone(),
                        evidence: format!("{}/{}", origin.label(), c.operation),
                    },
                )?;
            }
            Effect::Dispatch {
                reservation,
                shipment,
                destination,
            } => {
                let w = m.warehouse()?;
                identifier(shipment, "shipment")?;
                let hold = self.owned(reservation, &c.owner)?;
                if self.stock(&hold.lot)? != &hold.amount {
                    return Err(failure("PARTIAL_HOLD", "reservation"));
                }
                if previous
                    .iter()
                    .any(|p| matches!(&p.action,Effect::Dispatch{shipment:id,..} if id==shipment))
                {
                    return Err(failure("DUPLICATE_ID", "shipment"));
                }
                let shipped = previous
                    .iter()
                    .rev()
                    .take_while(|p| p.tick == c.tick)
                    .filter(|p| matches!(p.action, Effect::Dispatch { .. }))
                    .count();
                if shipped >= w.dispatch_per_tick as usize {
                    return Err(failure("DISPATCH_LIMIT", "tick"));
                }
                self.record(
                    c,
                    &m.account,
                    Action::Dispatch {
                        id: hold.lot.clone(),
                        reason: Exit::Shipment,
                        destination: destination.clone(),
                    },
                )?;
                self.holds.remove(reservation);
            }
            Effect::Reserve { lot, amount, tool } => {
                let stock = self.stock(lot)?;
                let dock = m.warehouse.as_ref().map(|w| &w.dock);
                if !matches!(self.ledger.active().get(lot),Some(Location::At(at))
                    if at == &m.account || (origin == Origin::Simulated && Some(at) == dock))
                {
                    return Err(failure("NOT_STORED", "lot"));
                }
                check_amount(amount, stock)?;
                if let Some(id) = tool {
                    if !m.tools.contains(id) {
                        return Err(failure("TOOL", "tool"));
                    }
                    if self.holds.values().any(|h| h.tool.as_ref() == Some(id)) {
                        return Err(failure("BUSY", "tool"));
                    }
                }
                // Accepted quantities never exceed the opening or residual lot.
                let held: u64 = self
                    .holds
                    .values()
                    .filter(|h| h.lot == *lot)
                    .map(|h| h.amount.quantity)
                    .sum();
                if amount.quantity > stock.quantity - held {
                    return Err(failure("RESERVED", "lot"));
                }
                self.holds.insert(
                    c.operation.clone(),
                    Hold {
                        owner: c.owner.clone(),
                        lot: lot.clone(),
                        amount: amount.clone(),
                        tool: tool.clone(),
                    },
                );
            }
            Effect::Release { reservation } | Effect::Commit { reservation, .. } => {
                let hold = self.owned(reservation, &c.owner)?.clone();
                if let Effect::Commit {
                    used,
                    product,
                    remainder,
                    ..
                } = &c.action
                {
                    check_amount(used, &hold.amount)?;
                    let left = self.stock(&hold.lot)?.quantity - used.quantity;
                    let mut outputs = vec![Entity {
                        id: product.clone(),
                        components: vec![used.clone()],
                    }];
                    match (left, remainder) {
                        (0, None) => {}
                        (1.., Some(id)) => {
                            if self.occupied(&m.account) >= m.capacity as usize {
                                return Err(failure("CAPACITY", "remainder"));
                            }
                            outputs.push(Entity {
                                id: id.clone(),
                                components: vec![Amount {
                                    quantity: left,
                                    ..used.clone()
                                }],
                            });
                        }
                        _ => return Err(failure("BALANCE", "remainder")),
                    }
                    self.record(
                        c,
                        &m.account,
                        Action::Transform {
                            process: c.owner.clone(),
                            inputs: vec![hold.lot.clone()],
                            outputs,
                        },
                    )?;
                    // Preserve unrelated claims across a split without reusing retired IDs.
                    if let Some(id) = remainder {
                        for other in self.holds.values_mut().filter(|h| h.lot == hold.lot) {
                            other.lot.clone_from(id);
                        }
                    }
                }
                self.holds.remove(reservation);
            }
        }
        self.index.insert(c.operation.clone(), self.receipts.len());
        self.receipts
            .push(json!({"revision":c.expected_revision+1,"command":c,"mode":origin.label()}));
        Ok(())
    }

    fn snapshot(&self, m: &Manifest) -> Value {
        let lots: BTreeMap<_, _> = self
            .ledger
            .active()
            .keys()
            .map(|k| (k, self.stock(k).expect("active stock")))
            .collect();
        let claims: BTreeMap<_, _> = self
            .holds
            .iter()
            .map(|(id, hold)| (id, Claim::TransferableHold(hold)))
            .collect();
        let mut state = json!({"claims":claims,"account":m.account,"revision":self.receipts.len(),"lots":lots,"reservations":self.holds,
               "receipts":self.receipts,"history":self.ledger.history()});
        if let Some(w) = &m.warehouse {
            state["warehouse"] = json!({"limits":w,"storage_slots":m.capacity,
                "receiving":self.occupied(&w.dock),"stored":self.occupied(&m.account),"locations":self.ledger.active()});
        }
        state
    }
}

fn decode<T: serde::de::DeserializeOwned>(raw: &str) -> Result<T, Error> {
    serde_json::from_str(raw).map_err(|e| Error::new("SCHEMA", "$", &e.to_string()))
}

fn transact(
    saved: &str,
    input: &str,
    live_tick: Option<u64>,
    origin: Origin,
) -> Result<Value, Error> {
    let request: Request = decode(input)?;
    let preview = matches!(request, Request::Preview(_));
    let (mut journal, command, mut publish) = match request {
        Request::Open(opening) => {
            if !saved.is_empty() {
                return Err(failure("EXISTS", "account"));
            }
            (
                Journal {
                    opening,
                    commands: vec![],
                },
                None,
                true,
            )
        }
        _ if saved.is_empty() => return Err(failure("MISSING", "opening")),
        Request::Inspect => (decode(saved)?, None, false),
        Request::Apply(c) | Request::Preview(c) => (decode(saved)?, Some(c), false),
    };
    let m = &journal.opening;
    let mut inv = Inventory::new(m)?;
    for (i, c) in journal.commands.iter().enumerate() {
        inv.execute(m, c, &journal.commands[..i], origin)?;
    }
    let mut receipt = Value::Null;
    if let Some(c) = command {
        if let Some(&i) = inv.index.get(&c.operation) {
            if journal.commands[i] != c {
                return Err(failure("CONFLICT", "operation"));
            }
            receipt = inv.receipts[i].clone();
        } else {
            if live_tick.is_some_and(|tick| tick != c.tick) {
                return Err(failure("TIME", "tick"));
            }
            inv.execute(m, &c, &journal.commands, origin)?;
            receipt = inv.receipts.last().unwrap().clone();
            journal.commands.push(c);
            publish = !preview;
        }
    }
    let mut reply = json!({"ok":true,"preview":preview,"receipt":receipt,"state":inv.snapshot(m)});
    if publish {
        reply["checkpoint"] = Value::String(serde_json::to_string(&journal).unwrap());
    }
    Ok(reply)
}

/// Apply one JSON request. Only replies with a checkpoint require a host write.
/// The empty string denotes absent storage, never an existing empty file.
pub fn run(saved: &str, input: &str) -> Value {
    transact(saved, input, None, Origin::Virtual)
        .unwrap_or_else(|error| json!({"ok":false,"error":error}))
}

/// Mutable only through the owning simulation. Receipts contain the complete
/// accepted commands, so a cursor needs no second copy of the command log.
#[derive(Clone)]
pub(crate) struct Live {
    saved: String,
    pub(crate) state: Value,
}

impl Live {
    pub(crate) fn bind(input: &Value, allowed: impl Fn(&str) -> bool) -> Result<Self, Error> {
        let opening: Manifest = decode(&input.to_string())?;
        if opening.machines.is_empty() || !opening.machines.iter().all(|id| allowed(id)) {
            return Err(failure("OWNER", "live_inventory.machines"));
        }
        let state = Inventory::new(&opening)?.snapshot(&opening);
        let saved = serde_json::to_string(&Journal {
            opening,
            commands: vec![],
        })
        .unwrap();
        Ok(Self { saved, state })
    }

    pub(crate) fn request(&mut self, input: &str, tick: u64) -> Result<Value, Error> {
        self.apply(input, tick, Origin::Virtual)
    }

    /// Only used by the routing observer. Its private journal is re-derived
    /// from measured contacts on reopen, never restored from caller commands.
    pub(crate) fn measured(&mut self, command: Value, tick: u64) -> Result<(), Error> {
        self.apply(
            &json!({"apply":command}).to_string(),
            tick,
            Origin::Simulated,
        )?;
        Ok(())
    }

    fn apply(&mut self, input: &str, tick: u64, origin: Origin) -> Result<Value, Error> {
        let mut reply = transact(&self.saved, input, Some(tick), origin)?;
        if let Some(Value::String(next)) = reply.as_object_mut().unwrap().remove("checkpoint") {
            self.saved = next;
            self.state = reply["state"].clone();
        }
        Ok(reply)
    }

    /// Rebuild from the pinned manifest, never from the supplied balances or holds.
    pub(crate) fn restore(&mut self, state: &Value, tick: u64) -> Result<(), Error> {
        let mut journal: Journal = decode(&self.saved)?;
        let receipts = state["receipts"]
            .as_array()
            .filter(|v| v.len() <= LIMIT)
            .ok_or_else(|| failure("SCHEMA", "inventory.receipts"))?;
        for receipt in receipts {
            let command: Command = decode(&receipt["command"].to_string())?;
            if command.tick > tick {
                return Err(failure("TIME", "inventory.tick"));
            }
            journal.commands.push(command);
        }
        let saved = serde_json::to_string(&journal).unwrap();
        let rebuilt = transact(&saved, r#""inspect""#, None, Origin::Virtual)?;
        let mut replay = rebuilt["state"].clone();
        match_legacy_claims(&mut replay, state);
        if replay != *state {
            return Err(failure("REPLAY", "inventory"));
        }
        self.saved = saved;
        self.state = rebuilt["state"].clone();
        Ok(())
    }
}

#[test]
fn split_retargets_only_the_lot_and_never_transfers_authority() {
    let manifest = serde_json::from_str(include_str!(
        "../../../../fixtures/factory/inventory/contention.json"
    ))
    .unwrap();
    let fresh = || Live::bind(&manifest, |_| true).unwrap();
    let mut live = fresh();
    let amount = |quantity| json!({"material":"steel","unit":"mg","quantity":quantity});
    let command = |owner: &str, operation: &str, rev: u64, action: Value| {
        json!({"apply":{
            "owner":owner,"operation":operation,"expected_revision":rev,"tick":1,"action":action
        }})
        .to_string()
    };
    for (rev, owner, qty) in [(0, "east", 600), (1, "west", 400)] {
        live.request(
            &command(
                owner,
                owner,
                rev,
                json!({"kind":"reserve","lot":"blank","amount":amount(qty)}),
            ),
            1,
        )
        .unwrap();
    }
    assert_eq!(live.state["claims"]["west"]["lot"], "blank");
    live.request(&command("east","cut",2,json!({"kind":"commit","reservation":"east","used":amount(600),"product":"plate","remainder":"tail"})),1).unwrap();
    let before = live.state.clone();
    assert_eq!(
        before["claims"],
        json!({"west":{"kind":"transferable_hold","lot":"tail","owner":"west","amount":amount(400),"tool":null}})
    );
    let release = json!({"kind":"release","reservation":"west"});
    assert_eq!(
        live.request(&command("east", "steal", 3, release.clone()), 1)
            .unwrap_err()
            .code,
        "OWNER"
    );
    assert_eq!(live.state, before);
    for field in ["owner", "lot", "amount", "kind"] {
        let mut forged = before.clone();
        forged["claims"]["west"][field] = json!("other");
        assert_eq!(fresh().restore(&forged, 1).unwrap_err().code, "REPLAY");
    }
    let mut old = before.clone();
    old.as_object_mut().unwrap().remove("claims");
    let mut resumed = fresh();
    resumed.restore(&old, 1).unwrap();
    assert_eq!(resumed.state, before);
    resumed
        .request(&command("west", "cancel", 3, release), 1)
        .unwrap();
    assert_eq!(resumed.state["claims"], json!({}));
}
