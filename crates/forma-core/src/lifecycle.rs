//! Physical entity history for simulation runs. Independent of display meshes and authoring edits.
use crate::{identifier, Error};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Exact units. Each material and unit is balanced independently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// Discrete components.
    Piece,
    /// Mass in milligrams.
    Mg,
    /// Length in millimeters.
    Mm,
}

/// One conserved component of an entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Amount {
    /// Stable material ID across processing stages.
    pub material: String,
    /// Exact basis for this component.
    pub unit: Unit,
    /// Strictly positive quantity.
    pub quantity: u64,
}

/// An indivisible entity until transformed, including explicit remainders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    /// Unique for the lifetime of the run, including after retirement.
    pub id: String,
    /// Intrinsic composition, excluding any contained entities.
    pub components: Vec<Amount>,
}

/// A trusted opening inventory entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    /// Initial station.
    pub at: String,
    /// Inventory lot or manifest reference.
    pub source: String,
    /// Stock present at revision zero.
    pub entity: Entity,
}

/// Boundary through which a physical entity leaves the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exit {
    /// Outbound delivery.
    Shipment,
    /// Documented waste removal.
    Disposal,
}

/// Only these operations can change the physical inventory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// Admit one externally delivered entity.
    Receive {
        /// Unique inbound manifest line.
        delivery: String,
        /// Received inventory.
        entity: Entity,
    },
    /// Split, combine or process whole entities at a single station.
    Transform {
        /// Job or process reference.
        process: String,
        /// Distinct, unpacked inputs.
        inputs: Vec<String>,
        /// Fresh identities, including offcuts and remaining stock.
        outputs: Vec<Entity>,
    },
    /// Move a root and its contents together.
    Transfer {
        /// Entity to move.
        id: String,
        /// Destination station.
        to: String,
        /// Transport mechanism.
        carrier: String,
        /// Reference to the host's completed transfer record.
        evidence: String,
    },
    /// Place a root inside a co-located container.
    Pack {
        /// Root to enclose.
        id: String,
        /// Receiving root.
        container: String,
    },
    /// Release a direct child at its container's station.
    Unpack {
        /// Contained entity.
        id: String,
        /// Current root container.
        container: String,
    },
    /// Retire an entire load while preserving its manifest.
    Dispatch {
        /// Root of the outbound load.
        id: String,
        /// Reason for leaving.
        reason: Exit,
        /// External destination or disposal record.
        destination: String,
    },
}

/// One atomic operation, ordered by revision within a simulation tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    /// Idempotency key within this run.
    pub operation: String,
    /// Revision before this operation.
    pub expected_revision: u64,
    /// Nondecreasing simulation time.
    pub tick: u64,
    /// Station of the operation, or departure station for a transfer.
    pub at: String,
    /// Proposed effect.
    pub action: Action,
}

/// Position in the physical inventory, independent of visibility.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Location {
    /// Root at a station.
    At(String),
    /// Direct parent. The root determines station and dispatch status.
    Inside(String),
}

/// Complete active inventory observation, including hidden contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    /// Physical entity identity.
    pub id: String,
    /// Station or immediate parent.
    pub location: Location,
}

/// A replayable history. Only accepted events are stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    /// Supported wire version is 1.
    pub version: u32,
    /// Initial manifest.
    pub initial: Vec<Opening>,
    /// Accepted operations in commit order.
    pub events: Vec<Event>,
}

/// Index into the immutable history for a single physical identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Record {
    /// Zero for opening stock, otherwise the one-based event revision.
    pub created: u64,
    /// Consumption or dispatch revision, including inherited dispatch.
    pub retired: Option<u64>,
    /// Direct contents, retained at dispatch.
    pub contents: BTreeSet<String>,
    #[serde(skip)]
    entity: Entity,
}

impl Record {
    pub(crate) fn components(&self) -> &[Amount] {
        &self.entity.components
    }

    fn new(entity: &Entity, created: u64) -> Self {
        Self {
            created,
            retired: None,
            contents: BTreeSet::new(),
            entity: entity.clone(),
        }
    }
}

/// Rust-owned inventory. Rebuild from history to validate persisted data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ledger {
    history: History,
    active: BTreeMap<String, Location>,
    entities: BTreeMap<String, Record>,
    #[serde(skip)]
    operations: BTreeMap<String, usize>,
    #[serde(skip)]
    deliveries: BTreeSet<String>,
}

type Balance = BTreeMap<(String, Unit), u64>;

fn count(entity: &Entity, balance: &mut Balance) -> Result<(), Error> {
    identifier(&entity.id, "entity.id")?;
    if entity.components.is_empty() {
        return Err(Error::new("QUANTITY", &entity.id, "Missing components"));
    }
    for item in &entity.components {
        identifier(&item.material, "material")?;
        if item.quantity == 0 {
            return Err(Error::new("QUANTITY", &entity.id, "Zero quantity"));
        }
        let amount = balance
            .entry((item.material.clone(), item.unit))
            .or_default();
        *amount = amount
            .checked_add(item.quantity)
            .ok_or_else(|| Error::new("QUANTITY", &entity.id, "Quantity overflow"))?;
    }
    Ok(())
}

impl Ledger {
    /// Establish revision zero. The host supplies a trusted opening manifest.
    pub fn new(initial: Vec<Opening>) -> Result<Self, Error> {
        let mut active = BTreeMap::new();
        let mut entities = BTreeMap::new();
        for entry in &initial {
            identifier(&entry.at, "at")?;
            identifier(&entry.source, "source")?;
            count(&entry.entity, &mut Balance::new())?;
            let id = &entry.entity.id;
            if entities
                .insert(id.clone(), Record::new(&entry.entity, 0))
                .is_some()
            {
                return Err(Error::new("DUPLICATE_ID", id, "Duplicate opening stock"));
            }
            active.insert(id.clone(), Location::At(entry.at.clone()));
        }
        Ok(Self {
            history: History {
                version: 1,
                initial,
                events: Vec::new(),
            },
            active,
            entities,
            operations: BTreeMap::new(),
            deliveries: BTreeSet::new(),
        })
    }

    /// Restore from the original manifest and committed events, rejecting duplicate log entries.
    pub fn replay(history: History) -> Result<Self, Error> {
        if history.version != 1 {
            return Err(Error::new(
                "SCHEMA",
                "version",
                "Unsupported lifecycle version",
            ));
        }
        let mut ledger = Self::new(history.initial)?;
        for event in history.events {
            if ledger.operations.contains_key(&event.operation) {
                return Err(Error::new(
                    "DUPLICATE_ID",
                    &event.operation,
                    "Duplicate log entry",
                ));
            }
            ledger.apply(event)?;
        }
        Ok(ledger)
    }

    /// Persist this log to resume the run, including retired identities.
    pub fn history(&self) -> &History {
        &self.history
    }

    /// Active physical identities and direct locations.
    pub fn active(&self) -> &BTreeMap<String, Location> {
        &self.active
    }

    /// Look up any entity, including consumed stock and dispatched cargo.
    pub fn record(&self, id: &str) -> Option<&Record> {
        self.entities.get(id)
    }

    /// Immediate inputs in transform order followed by directly packed IDs
    /// in sorted order. Dispatch preserves contents, while unpacking removes them.
    pub fn direct_inputs(&self, id: &str) -> Result<impl Iterator<Item = &String>, Error> {
        let record = self
            .record(id)
            .ok_or_else(|| Error::new("REFERENCE", id, "Unknown physical entity"))?;
        let event = record
            .created
            .checked_sub(1)
            .map(|i| &self.history.events[i as usize].action);
        let sources = match event {
            Some(Action::Transform { inputs, .. }) => inputs.as_slice(),
            _ => &[],
        };
        Ok(sources.iter().chain(&record.contents))
    }

    /// Collect the entity, its current or dispatched contents, and all contributing input lots.
    /// A mixed batch records all potential inputs for each output.
    pub fn lineage(&self, id: &str) -> Result<BTreeSet<String>, Error> {
        let mut pending = vec![id.to_owned()];
        let mut visited = BTreeSet::new();
        while let Some(current) = pending.pop() {
            if !visited.insert(current.clone()) {
                continue;
            }
            pending.extend(self.direct_inputs(&current)?.cloned());
        }
        Ok(visited)
    }

    /// Reconcile a full observation. Check at every boundary where the host updates inventory.
    pub fn verify(&self, observed: &[Placement]) -> Result<(), Error> {
        let mut seen = BTreeSet::new();
        for entry in observed {
            if !seen.insert(&entry.id) || self.active.get(&entry.id) != Some(&entry.location) {
                return Err(Error::new(
                    "UNEXPLAINED_ENTITY",
                    &entry.id,
                    "Unexpected identity, duplicate or location",
                ));
            }
        }
        if let Some(id) = self.active.keys().find(|id| !seen.contains(id)) {
            return Err(Error::new(
                "MISSING_ENTITY",
                id,
                "Entity disappeared without an event",
            ));
        }
        Ok(())
    }

    fn root(&self, id: &str, at: &str) -> Result<(), Error> {
        if !matches!(self.active.get(id), Some(Location::At(site)) if site == at) {
            return Err(Error::new(
                "LOCATION",
                id,
                "Expected an active root at this station",
            ));
        }
        Ok(())
    }

    fn admit(&mut self, entity: &Entity, at: &str) {
        self.entities.insert(
            entity.id.clone(),
            Record::new(entity, self.history.events.len() as u64 + 1),
        );
        self.active
            .insert(entity.id.clone(), Location::At(at.into()));
    }

    fn retire(&mut self, id: &str, revision: u64) {
        self.active.remove(id);
        self.entities
            .get_mut(id)
            .expect("validated active entity")
            .retired = Some(revision);
    }

    fn fresh(&self, id: &str) -> Result<(), Error> {
        if self.entities.contains_key(id) {
            return Err(Error::new(
                "DUPLICATE_ID",
                id,
                "Entity identity already used",
            ));
        }
        Ok(())
    }

    /// Validate before mutation. An exact retry returns its original committed revision.
    pub fn apply(&mut self, event: Event) -> Result<u64, Error> {
        let log = &self.history.events;
        if let Some(&index) = self.operations.get(&event.operation) {
            if log[index] == event {
                return Ok(index as u64 + 1);
            }
            return Err(Error::new(
                "CONFLICT",
                &event.operation,
                "Operation key reused",
            ));
        }
        identifier(&event.operation, "operation")?;
        identifier(&event.at, "at")?;
        let revision = log.len() as u64;
        if event.expected_revision != revision {
            return Err(Error::new(
                "REVISION",
                &event.operation,
                "Stale or future revision",
            ));
        }
        if log.last().is_some_and(|last| event.tick < last.tick) {
            return Err(Error::new(
                "TIME",
                &event.operation,
                "Simulation time went backwards",
            ));
        }
        let at = &event.at;
        match &event.action {
            Action::Receive { delivery, entity } => {
                identifier(delivery, "delivery")?;
                self.fresh(&entity.id)?;
                count(entity, &mut Balance::new())?;
                if !self.deliveries.insert(delivery.clone()) {
                    return Err(Error::new(
                        "DUPLICATE_ID",
                        delivery,
                        "Delivery already received",
                    ));
                }
                self.admit(entity, at);
            }
            Action::Transform {
                inputs,
                outputs,
                process,
            } => {
                identifier(process, "process")?;
                if inputs.is_empty() || outputs.is_empty() {
                    return Err(Error::new(
                        "BALANCE",
                        process,
                        "Inputs and outputs required",
                    ));
                }
                let mut used = BTreeSet::new();
                let mut before = Balance::new();
                for id in inputs {
                    self.root(id, at)?;
                    if !used.insert(id) {
                        return Err(Error::new("DUPLICATE_ID", id, "Repeated input"));
                    }
                    let record = &self.entities[id];
                    if !record.contents.is_empty() {
                        return Err(Error::new("CONTAINMENT", id, "Unpack before processing"));
                    }
                    count(&record.entity, &mut before)?;
                }
                let mut after = Balance::new();
                for output in outputs {
                    self.fresh(&output.id)?;
                    if !used.insert(&output.id) {
                        return Err(Error::new("DUPLICATE_ID", &output.id, "Repeated output"));
                    }
                    count(output, &mut after)?;
                }
                if before != after {
                    return Err(Error::new("BALANCE", process, "Material or unit imbalance"));
                }
                for id in inputs {
                    self.retire(id, revision + 1);
                }
                for output in outputs {
                    self.admit(output, at);
                }
            }
            Action::Transfer {
                id,
                to,
                carrier,
                evidence,
            } => {
                self.root(id, at)?;
                identifier(to, "to")?;
                identifier(carrier, "carrier")?;
                identifier(evidence, "evidence")?;
                if to == at {
                    return Err(Error::new(
                        "LOCATION",
                        id,
                        "Transfer requires a new station",
                    ));
                }
                self.active.insert(id.clone(), Location::At(to.clone()));
            }
            Action::Pack { id, container } => {
                self.root(id, at)?;
                self.root(container, at)?;
                if id == container {
                    return Err(Error::new("CONTAINMENT", id, "Cannot pack into itself"));
                }
                self.entities
                    .get_mut(container)
                    .expect("validated container")
                    .contents
                    .insert(id.clone());
                self.active
                    .insert(id.clone(), Location::Inside(container.clone()));
            }
            Action::Unpack { id, container } => {
                self.root(container, at)?;
                if !matches!(self.active.get(id), Some(Location::Inside(parent)) if parent == container)
                {
                    return Err(Error::new("CONTAINMENT", id, "Wrong container"));
                }
                self.entities
                    .get_mut(container)
                    .expect("validated container")
                    .contents
                    .remove(id);
                self.active.insert(id.clone(), Location::At(at.clone()));
            }
            Action::Dispatch {
                id, destination, ..
            } => {
                self.root(id, at)?;
                identifier(destination, "destination")?;
                let mut load = vec![id.clone()];
                while let Some(item) = load.pop() {
                    load.extend(self.entities[&item].contents.iter().cloned());
                    self.retire(&item, revision + 1);
                }
            }
        }
        self.operations
            .insert(event.operation.clone(), self.history.events.len());
        self.history.events.push(event);
        Ok(revision + 1)
    }
}

/// Validate a recorded run and its final observed inventory using the same native and WASM path.
pub fn audit_json(input: &str) -> Result<String, Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Audit {
        history: History,
        observed: Vec<Placement>,
    }
    let audit: Audit =
        serde_json::from_str(input).map_err(|e| Error::new("DECODE", "$", &e.to_string()))?;
    let ledger = Ledger::replay(audit.history)?;
    ledger.verify(&audit.observed)?;
    serde_json::to_string(&ledger).map_err(|e| Error::new("ENCODE", "$", &e.to_string()))
}
