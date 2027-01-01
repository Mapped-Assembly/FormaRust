//! Stable wire tags for live checkpoints. Capture selects from typed runtime
//! owners. Import validates both pinned inputs and evidence independently.
use super::{fail, sequence::PROFILES, Cursor, Deserialize, Error, Interactive, Serialize, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Profile {
    #[serde(rename = "interactive-position/1")]
    Position,
    #[serde(rename = "interactive-cartesian/1")]
    Cartesian,
    #[serde(rename = "interactive-program/1")]
    Program,
    #[serde(rename = "interactive-factory/1")]
    Factory,
    #[serde(rename = "interactive-inventory/1")]
    Inventory,
    #[serde(rename = "interactive-transfer/1")]
    Transfer,
    #[serde(rename = "interactive-batch/1")]
    Batch,
    #[serde(rename = "interactive-production/1")]
    Production,
    #[serde(rename = "interactive-process/1")]
    Process,
    #[serde(rename = "interactive-assembly/1")]
    Assembly,
    #[serde(rename = "interactive-assay/1")]
    Assay,
    #[serde(rename = "interactive-routing/1")]
    Routing,
}

impl Profile {
    pub(super) fn from_session(session: &Interactive) -> Self {
        if session.program.is_some() {
            Self::Program
        } else if session.target.as_ref().is_none_or(Value::is_null) {
            Self::Cartesian
        } else if session.transfer.is_some() {
            Self::Transfer
        } else if session.batch.is_some() {
            Self::Batch
        } else if let Some(sequence) = &session.sequence {
            sequence.descriptor().profile
        } else if session.inventory.is_some() {
            Self::Inventory
        } else if session.production.is_some() {
            Self::Factory
        } else {
            Self::Position
        }
    }

    pub(super) fn check_configuration(self, config: &Value) -> Result<(), Error> {
        for p in PROFILES {
            if config.get(p.input).is_some() != (self == p.profile) {
                return Err(fail(&format!("Invalid {} profile", p.inventory)));
            }
        }
        for (key, expected) in [
            ("live_factory", self == Self::Factory),
            (
                "live_inventory",
                matches!(self, Self::Inventory | Self::Transfer | Self::Batch),
            ),
            ("live_transfer", self == Self::Transfer),
            ("live_batch", self == Self::Batch),
        ] {
            if config.get(key).is_some() != expected {
                return Err(fail("Live inventory configuration and checkpoint differ"));
            }
        }
        Ok(())
    }

    pub(super) fn from_fields(cursor: &Cursor) -> Result<Self, Error> {
        if let Some(inventory) = &cursor.inventory {
            let fields = inventory
                .as_object()
                .ok_or_else(|| fail("Invalid live inventory"))?;
            // A sequence owns its entire snapshot. Transfers and batches
            // decorate a warehouse journal and may never coexist.
            for p in PROFILES {
                if let Some(payload) = fields.get(p.inventory) {
                    if fields.len() != 1 || !payload.is_object() {
                        return Err(fail("Expected exclusive sequence inventory"));
                    }
                    return Ok(p.profile);
                }
            }
            return match (fields.get("transfer"), fields.get("batch")) {
                (Some(v), None) if v.is_object() => Ok(Self::Transfer),
                (None, Some(v)) if v.is_object() => Ok(Self::Batch),
                (None, None) => Ok(Self::Inventory),
                _ => Err(fail("Invalid or mixed transfer and batch inventory")),
            };
        }
        Ok(if cursor.program.is_some() {
            Self::Program
        } else if cursor.target.is_null() {
            Self::Cartesian
        } else if cursor.factory.is_some() {
            Self::Factory
        } else {
            Self::Position
        })
    }
}
