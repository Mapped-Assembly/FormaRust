//! Optional per-job contact requirements pinned with the physical model.
//! Execution::consume applies all three predicates together on every dwell sample.
mod dock;
use super::{fail, Action, Feedback, Map};
use crate::{observation::contact_key, Error};
pub(super) use dock::Dock;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contacts {
    pub(super) payload: String,
    pub(super) payload_geom: String,
    pub(super) support_geom: String,
    pub(super) driver_geom: String,
    pub(super) minimum_support_n: f64,
    pub(super) minimum_dwell_s: f64,
    dock: Option<dock::Contract>,
}

pub(super) fn validate(
    value: &Value,
    jobs: &[String],
    bodies: &[String],
    actions: &[(Action, Map)],
    initial: &Feedback,
) -> Result<BTreeMap<String, Dock>, Error> {
    let specs: BTreeMap<String, Contacts> = serde_json::from_value(value.clone())
        .map_err(|e| fail(&format!("Invalid transfer contact configuration: {e}")))?;
    if specs.len() != jobs.len() || actions.len() < jobs.len() {
        return Err(fail("Expected one transfer contact contract per job"));
    }
    let mut docks = BTreeMap::new();
    // A single job can include preparatory actions. Only its last action gives credit.
    let transfers = &actions[actions.len() - jobs.len()..];
    for ((job, body), (action, targets)) in jobs.iter().zip(bodies).zip(transfers) {
        let spec = specs
            .get(job)
            .ok_or_else(|| fail(&format!("Missing transfer contact contract for {job}")))?;
        let payload = &spec.payload_geom;
        let support = &spec.support_geom;
        let driver = &spec.driver_geom;
        let c = &action.completion;
        let requires = |key: &str, operator: &str, value: f64| {
            c.conditions.iter().any(|p| {
                p.observation == key
                    && p.operator == operator
                    && (if operator == "gte" {
                        p.value >= value
                    } else {
                        p.value == value
                    })
            })
        };
        if spec.payload != *body
            || payload == driver
            || payload == support
            || driver == support
            || [payload, support, driver].iter().any(|geom| {
                geom.is_empty()
                    || !initial
                        .observations
                        .contains_key(&format!("geom:{geom}:normal_force_n"))
            })
            || spec.minimum_support_n <= 0.
            || spec.minimum_dwell_s <= 0.
            || c.dwell_s < spec.minimum_dwell_s
            || !requires("contact_pairs_complete", "eq", 1.)
            || !requires(&contact_key(payload, driver), "eq", 0.)
            || !requires(
                &contact_key(payload, support),
                "gte",
                spec.minimum_support_n,
            )
        {
            return Err(fail(&format!(
                "Invalid transfer contact participants or dwell conditions for {job}"
            )));
        }
        if let Some(contract) = &spec.dock {
            let dock = Dock::bind(contract, spec, job, action, targets, initial)?;
            docks.insert(job.clone(), dock);
        }
    }
    if !docks.is_empty() && docks.len() != jobs.len() {
        return Err(fail("Missing dock evidence contract"));
    }
    Ok(docks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::{Execution, Physics};
    use serde_json::json;
    use sha2::{Digest, Sha256};

    pub(super) const SUPPORT: &str = r#"contact:["bed","box"]"#;
    pub(super) const RELEASE: &str = r#"contact:["box","face"]"#;

    // Synthetic observations isolate the dwell and ledger logic from the solver.
    pub(super) fn sample(time_s: f64, slide: f64) -> Feedback {
        Feedback {
            time_s,
            positions: [("slide".into(), slide)].into(),
            observations: [
                ("body:carton:x_mm", 28. + 0.95 * slide),
                ("body:carton:y_mm", 0.),
                ("body:carton:z_mm", 15.),
                ("body:carton:travel_mm", 0.95 * slide),
                ("body:carton:linear_speed_m_s", 0.),
                ("body:carton:angular_speed_rad_s", 0.),
                ("geom:box:normal_force_n", 0.8),
                ("geom:bed:normal_force_n", 0.8),
                ("geom:face:normal_force_n", 0.),
                ("contact_pairs_complete", 1.),
                (SUPPORT, 0.8),
                (RELEASE, 0.),
            ]
            .into_iter()
            .map(|(k, v)| (k.into(), v))
            .collect(),
            fault: None,
            joints: vec![],
        }
    }

    pub(super) fn open(edit: impl FnOnce(&mut Value)) -> Result<Execution, Error> {
        macro_rules! fixture {
            ($name:literal) => {
                serde_json::from_str::<Value>(include_str!(concat!(
                    "../../../../fixtures/feedback-transfer/",
                    $name,
                    ".json"
                )))
                .unwrap()
            };
        }
        let mut config = fixture!("configuration");
        let mut package = fixture!("machine-package");
        let mut task = fixture!("task");
        config["transfer_contacts"] = json!({"transfer": {
            "payload":"carton","payload_geom":"box","driver_geom":"face","support_geom":"bed",
            "minimum_support_n":0.7,"minimum_dwell_s":0.18
        }});
        let pin = format!("{:x}", Sha256::digest(serde_json::to_vec(&config).unwrap()));
        task["configuration_sha256"] = json!(pin);
        package["adapter"]["configuration_sha256"] = json!(pin);
        let completion = &mut package["actions"][0]["completion"];
        completion["conditions"].as_array_mut().unwrap().extend([
            json!({"observation":"contact_pairs_complete","operator":"eq","value":1}),
            json!({"observation": RELEASE,"operator":"eq","value":0}),
            json!({"observation": SUPPORT,"operator":"gte","value":0.7}),
        ]);
        edit(completion);
        Execution::new(&package, &task, &config, 0.01, sample(0., 0.))
    }

    #[test]
    fn reject_missing_or_weakened_predicates() {
        for key in ["contact_pairs_complete", SUPPORT, RELEASE] {
            assert!(open(|c| c["conditions"]
                .as_array_mut()
                .unwrap()
                .retain(|p| p["observation"] != key))
            .is_err());
        }
        assert!(open(|c| c["dwell_s"] = json!(0.17)).is_err());
        assert!(open(|c| {
            let predicates = c["conditions"].as_array_mut().unwrap();
            predicates.last_mut().unwrap()["value"] = json!(0.6);
        })
        .is_err());
    }

    struct Readings {
        step: u32,
        key: &'static str,
        value: f64,
    }

    impl Physics for Readings {
        fn step(&mut self, controls: &Map) -> Result<Feedback, Error> {
            self.step += 1;
            let mut f = sample(self.step as f64 * 0.01, controls["slide"]);
            if self.step == 164 {
                f.observations.insert(self.key.into(), self.value);
            }
            Ok(f)
        }
    }

    #[test]
    fn one_bad_reading_resets_dwell_even_with_explicit_contact_pairs() {
        for (key, value) in [
            ("contact_pairs_complete", 0.),
            (SUPPORT, 0.69),
            (RELEASE, 0.01),
        ] {
            let mut run = open(|_| {}).unwrap();
            let mut engine = Readings {
                step: 0,
                key,
                value,
            };
            run.start().unwrap();
            for _ in 0..18 {
                run.advance(0.1, &mut engine).unwrap();
            }
            let pending = run.snapshot();
            assert_eq!(pending["receipts"], json!([]));
            assert_eq!(
                pending["factory"]["running"]["transfer"]["locks"],
                json!(["entity/carton"])
            );
            run.advance(0.1, &mut engine).unwrap();
            let result = run.snapshot();
            assert_eq!(result["factory"]["status"], "complete");
            assert_eq!(result["receipts"][0]["time_s"], 1.83);
        }
    }
}
