//! One-piece pull stations for preloaded Cartesian workcells.
use super::{fail, ActionRequest, Map};
use crate::lifecycle::{Action, Amount, Entity, Event, Ledger, Opening, Unit};
use crate::observation::Observation;
use crate::Error;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone)]
pub(super) struct Stock {
    stations: BTreeMap<String, Map>,
    ledger: Ledger,
    pub(super) pending: Option<Ledger>,
}

// Half a millimetre in the declared linear axis frame, including IK rounding.
const BAND_MM: f64 = 0.5;

impl Stock {
    pub(super) fn bind(config: &Value, observation: &Observation) -> Result<Option<Self>, Error> {
        let Some(raw) = config.get("stock_pulls") else {
            return Ok(None);
        };
        let stations: BTreeMap<String, Map> =
            serde_json::from_value(raw.clone()).map_err(|_| fail("Invalid pull stations"))?;
        if stations.is_empty()
            || stations.len() > 256
            || config.get("instance_controls").is_some()
            || !config["cartesian"]["site"].is_string()
        {
            return Err(fail("Expected Cartesian pull stations"));
        }
        let axes = config["definition"]["axes"]
            .as_array()
            .ok_or_else(|| fail("Missing axes"))?;
        let mut initial = Vec::new();
        for (id, goal) in &stations {
            let source = &observation
                .objects
                .get(id)
                .ok_or_else(|| fail("Missing stock identity"))?
                .source_digest;
            if goal.is_empty()
                || goal.keys().ne(stations.first_key_value().unwrap().1.keys())
                || goal.iter().any(|(key, value)| {
                    !axes.iter().any(|a| {
                        a["axis_id"] == *key
                            && a["unit"] == "mm"
                            && a["minimum"].as_f64().is_some_and(|lo| *value >= lo)
                            && a["maximum"].as_f64().is_some_and(|hi| *value <= hi)
                    })
                })
                || stations.iter().any(|(other, point)| {
                    other != id
                        && goal.iter().all(|(k, v)| {
                            point.get(k).is_some_and(|x| (x - v).abs() <= 2. * BAND_MM)
                        })
                })
            {
                return Err(fail("Invalid or overlapping pull stations"));
            }
            initial.push(Opening {
                at: "gantry".into(),
                source: source.clone(),
                entity: Entity {
                    id: id.clone(),
                    components: vec![Amount {
                        material: source.clone(),
                        unit: Unit::Piece,
                        quantity: 1,
                    }],
                },
            });
        }
        Ok(Some(Self {
            stations,
            ledger: Ledger::new(initial)?,
            pending: None,
        }))
    }

    // Only a completed pull publishes the transformation. A failed preflight
    // must leave even the scheduler's request table and controls untouched.
    pub(super) fn stage(
        &self,
        request: &ActionRequest,
        targets: &Map,
        tick: u64,
    ) -> Result<Option<Ledger>, Error> {
        let Some((id, _)) = self.stations.iter().find(|(_, goal)| {
            goal.iter()
                .all(|(k, v)| targets.get(k).is_some_and(|x| (x - v).abs() <= BAND_MM))
        }) else {
            return Ok(None);
        };
        let mut candidate = self.ledger.clone();
        let revision = candidate.history().events.len() as u64;
        let blank = &candidate
            .history()
            .initial
            .iter()
            .find(|line| line.entity.id == *id)
            .unwrap()
            .entity;
        let output = Entity {
            id: format!("pulled-{}", request.request_id),
            components: blank.components.clone(),
        };
        candidate.apply(Event {
            operation: request.request_id.clone(),
            expected_revision: revision,
            tick,
            at: "gantry".into(),
            action: Action::Transform {
                process: "pull".into(),
                inputs: vec![id.clone()],
                outputs: vec![output],
            },
        })?;
        Ok(Some(candidate))
    }

    pub(super) fn finish(&mut self, completed: bool) {
        if let Some(next) = self.pending.take() {
            if completed {
                self.ledger = next;
            }
        }
    }

    pub(super) fn snapshot(&self) -> Value {
        serde_json::json!({"active":self.ledger.active(),"history":self.ledger.history()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_completed_pulls_spend_and_fresh_ids_cannot_resurrect_stock() {
        let station = Map::from([("slide".to_string(), 80.)]);
        let mut stock = Stock {
            stations: BTreeMap::from([("blank".into(), station.clone())]),
            ledger: Ledger::new(vec![Opening {
                at: "gantry".into(),
                source: "lot".into(),
                entity: Entity {
                    id: "blank".into(),
                    components: vec![Amount {
                        material: "steel".into(),
                        unit: Unit::Piece,
                        quantity: 1,
                    }],
                },
            }])
            .unwrap(),
            pending: None,
        };
        let mut request = ActionRequest {
            request_id: "first".into(),
            action_id: "move".into(),
            expected_revision: 0,
            epoch: "test".into(),
            parameters: station.clone(),
        };
        let opening = stock.snapshot();
        stock.pending = stock.stage(&request, &station, 0).unwrap();
        stock.finish(false);
        assert_eq!(stock.snapshot(), opening);
        request.request_id = "committed".into();
        stock.pending = stock.stage(&request, &station, 1).unwrap();
        stock.finish(true);
        let spent = stock.snapshot();
        assert_eq!(spent["history"]["events"][0]["operation"], "committed");
        stock.ledger = Ledger::replay(stock.ledger.history().clone()).unwrap();
        request.request_id = "fresh".into();
        let error = stock.stage(&request, &station, 2).unwrap_err();
        assert_eq!(error.code, "LOCATION");
        assert_eq!(error.path, "blank");
        assert_eq!(stock.snapshot(), spent);
    }
}
