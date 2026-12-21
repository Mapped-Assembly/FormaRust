//! One host-certified fixture per interactive scene. Never deserialize a lease from stock.
use forma_core::{
    observation::{Observation, ObservationIdentity},
    production::{Decision, Operation, Order},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use uuid::Uuid;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Component {
    source_digest: String,
    body_origin_scene_m: [f64; 3],
    rotation_scene_xyzw: [f64; 4],
    support: Option<[String; 2]>,
}

/// A projected operation may be reserved only after its physical prerequisites exist.
#[derive(Deserialize)]
struct DependentOperation {
    operation: Operation,
    supports: Vec<[String; 2]>,
    position_bounds_m: BTreeMap<String, [[f64; 2]; 3]>,
    minimum_force_n: f64,
}

impl DependentOperation {
    fn supported(&self, obs: &Observation) -> bool {
        let (Some(pairs), Some(forces)) = (&obs.contact_pairs, &obs.contact_pair_force_n) else {
            return false;
        };
        let located = self.position_bounds_m.iter().all(|(key, bounds)| {
            obs.objects
                .get(key)
                .and_then(|o| o.body_origin_scene_m)
                .is_some_and(|point| {
                    point
                        .iter()
                        .zip(bounds)
                        .all(|(v, [lo, hi])| lo <= v && v <= hi)
                })
        });
        located
            && self.supports.iter().all(|required| {
                pairs
                    .iter()
                    .zip(forces)
                    .any(|(pair, force)| pair == required && *force >= self.minimum_force_n)
            })
    }
}

/// Trusted host input, provided only at launch by the verification harness.
#[derive(Deserialize)]
pub(super) struct Certificate {
    instance: String,
    identity: ObservationIdentity,
    verification_sha256: String,
    components: BTreeMap<String, Component>,
    max_shift_m: f64,
    max_angle_deg: f64,
    min_support_n: f64,
    parked_tcp_scene_m: [f64; 3],
    operation: Operation,
    #[serde(default)]
    dependent_operations: Vec<DependentOperation>,
    limits: Value,
}

enum State {
    Pending,
    Free,
    Reserved(String),
    Invalid,
}

pub(super) struct Registry {
    cert: Certificate,
    state: State,
}

impl Registry {
    pub(super) fn new(cert: Certificate) -> Result<Self> {
        if cert.instance.is_empty()
            || cert.components.is_empty()
            || cert.verification_sha256.len() != 64
            || !cert
                .verification_sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
            || cert.limits.as_object().is_none_or(|m| m.is_empty())
            || cert.max_shift_m <= 0.
            || !(0.0..=180.).contains(&cert.max_angle_deg)
            || cert.min_support_n <= 0.
            || cert.operation.tools != BTreeMap::from([(cert.instance.clone(), 1)])
            || cert.dependent_operations.iter().any(|entry| {
                let op = &entry.operation;
                entry.minimum_force_n <= 0.
                    || entry.supports.is_empty()
                    || entry.position_bounds_m.is_empty()
                    || entry
                        .position_bounds_m
                        .values()
                        .flatten()
                        .any(|[lo, hi]| lo > hi)
                    || op.machine != cert.operation.machine
                    || op.id == cert.operation.id
                    || op.tools.get(&cert.instance) != Some(&1)
                    || op.inputs.contains_key(&cert.instance)
                    || op.outputs.contains_key(&cert.instance)
            })
            || cert.operation.inputs.contains_key(&cert.instance)
            || cert.operation.outputs.contains_key(&cert.instance)
        {
            return Err("Invalid tooling certificate".into());
        }
        Ok(Self {
            cert,
            state: State::Pending,
        })
    }

    pub(super) fn authorize(&self, cmd: &Value) -> Result<()> {
        if matches!(
            cmd["op"].as_str(),
            Some("move_end_effector" | "set_gripper" | "dispatch" | "wait" | "settle")
        ) {
            match &self.state {
                State::Reserved(token) if cmd["lease"] == *token => (),
                State::Pending if cmd.get("lease").is_none() => (),
                _ => return Err("Active tool lease required".into()),
            }
        }
        Ok(())
    }

    fn parked(&self, obs: &Observation) -> bool {
        obs.tcp_scene_m.is_some_and(|p| {
            p.iter()
                .zip(self.cert.parked_tcp_scene_m)
                .all(|(a, b)| (a - b).abs() <= 0.002)
        })
    }

    pub(super) fn active(&self) -> bool {
        matches!(self.state, State::Free | State::Reserved(_))
    }

    fn intact(&self, obs: &Observation) -> bool {
        let c = &self.cert;
        let id = &obs.identity;
        if obs.scene_id != c.instance
            || id.epoch != c.identity.epoch
            || id.configuration_sha256 != c.identity.configuration_sha256
            || id.scene_revision != c.identity.scene_revision
            || id.runtime_revision < c.identity.runtime_revision
        {
            return false;
        }
        let (Some(pairs), Some(forces)) = (&obs.contact_pairs, &obs.contact_pair_force_n) else {
            return false;
        };
        pairs.len() == forces.len()
            && c.components.iter().all(|(key, p)| {
                let Some(obj) = obs.objects.get(key) else {
                    return false;
                };
                let (Some(x), Some(q)) = (obj.body_origin_scene_m, obj.rotation_scene_xyzw) else {
                    return false;
                };
                let shift = x
                    .iter()
                    .zip(p.body_origin_scene_m)
                    .map(|(a, b)| (a - b).powi(2))
                    .sum::<f64>()
                    .sqrt();
                let dot = q
                    .iter()
                    .zip(p.rotation_scene_xyzw)
                    .map(|(a, b)| a * b)
                    .sum::<f64>()
                    .abs();
                obj.source_digest == p.source_digest
                    && shift <= c.max_shift_m
                    && dot >= (c.max_angle_deg.to_radians() / 2.).cos()
                    && p.support.as_ref().is_none_or(|support| {
                        pairs
                            .iter()
                            .zip(forces)
                            .any(|(pair, f)| pair == support && *f >= c.min_support_n)
                    })
            })
    }

    pub(super) fn inspect(&mut self, obs: Option<&Observation>) {
        if self.active() && !obs.is_some_and(|s| self.intact(s)) {
            self.state = State::Invalid;
        }
    }

    pub(super) fn handle(&mut self, cmd: &Value, obs: &Observation) -> Result<Value> {
        self.inspect(Some(obs));
        let c = &self.cert;
        if cmd["epoch"] != obs.identity.epoch
            || cmd["expected_revision"] != obs.identity.runtime_revision
        {
            return Err("Stale tooling request".into());
        }
        match cmd["action"].as_str() {
            Some("register")
                if matches!(self.state, State::Pending)
                    && self.intact(obs)
                    && obs.identity.runtime_revision == c.identity.runtime_revision
                    && cmd["verification_sha256"] == c.verification_sha256 =>
            {
                // Verification itself owns the initial lease until the load is removed.
                let token = Uuid::new_v4().to_string();
                self.state = State::Reserved(token.clone());
                Ok(
                    json!({"instance":c.instance,"lease":token,"verification_sha256":c.verification_sha256,"identity":obs.identity,"limits":c.limits}),
                )
            }
            Some("invalidate") if self.active() => {
                self.state = State::Invalid;
                Ok(json!({"invalidated":true}))
            }
            Some("release")
                if self.parked(obs)
                    && matches!(&self.state,State::Reserved(token) if cmd["lease"]==*token) =>
            {
                self.state = State::Free;
                Ok(json!({"released":c.instance}))
            }
            Some("plan" | "reserve") => {
                let mut order: Order = serde_json::from_value(cmd["order"].clone())?;
                if order.stock.contains_key(&c.instance)
                    || order.goal.contains_key(&c.instance)
                    || order.operations.iter().any(|op| {
                        op.id == c.operation.id
                            || c.dependent_operations
                                .iter()
                                .any(|e| e.operation.id == op.id)
                            || [&op.tools, &op.inputs, &op.outputs]
                                .iter()
                                .any(|s| s.contains_key(&c.instance))
                    })
                {
                    return Err("Verified tools and operations are registry-owned".into());
                }
                let available = matches!(self.state, State::Free)
                    && self.parked(obs)
                    && order.machines.contains(&c.operation.machine)
                    && cmd["limits"] == c.limits;
                if available {
                    order.stock.insert(c.instance.clone(), 1);
                    order.operations.push(c.operation.clone());
                    order
                        .operations
                        .extend(c.dependent_operations.iter().map(|e| e.operation.clone()));
                }
                let decision = order.plan()?;
                let mut result = json!({"decision":decision,"available":available});
                if cmd["action"] == "reserve" {
                    let selected = match &decision {
                        Decision::Proposed { route, .. } => route.first(),
                        _ => None,
                    };
                    if !available
                        || !(selected == Some(&c.operation.id)
                            || c.dependent_operations.iter().any(|entry| {
                                selected == Some(&entry.operation.id) && entry.supported(obs)
                            }))
                    {
                        return Err("No compatible free tool selected for first batch".into());
                    }
                    let token = Uuid::new_v4().to_string();
                    result["lease"] = json!(token);
                    result["available"] = json!(false);
                    self.state = State::Reserved(token);
                }
                Ok(result)
            }
            _ => Err("Unverified, stale, duplicate or invalid tooling transition".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_core::observation::{Capabilities, ObjectObservation};

    #[test]
    fn tooling_revokes_on_missing_displaced_or_changed_components() {
        let part = ObjectObservation {
            name: "stop".into(),
            asset_id: "key".into(),
            source_digest: "abc".into(),
            asset_version: None,
            cloud_version_id: None,
            dimensions_xyz_m: [0.01; 3],
            body_origin_scene_m: Some([0.; 3]),
            rotation_scene_xyzw: Some([0., 0., 0., 1.]),
            linear_speed_m_s: Some(0.),
            angular_speed_rad_s: Some(0.),
        };
        let obs = Observation {
            version: 1,
            scene_id: "locator".into(),
            source: "simulated_feedback",
            time_s: 1.,
            identity: ObservationIdentity {
                epoch: "run".into(),
                runtime_revision: 9,
                scene_revision: 0,
                configuration_sha256: "a".repeat(64),
            },
            frame: forma_core::observation::FrameMapping {
                model_frame: "a".into(),
                scene_frame: "b".into(),
                translation_m: [0.; 3],
                rotation: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            },
            axes: BTreeMap::new(),
            objects: BTreeMap::from([("stop".into(), part)]),
            normal_force_n: BTreeMap::new(),
            tcp_scene_m: Some([0.; 3]),
            tcp_rotation_scene_xyzw: None,
            gripper: BTreeMap::new(),
            grasped_object: None,
            grasp_hold: None,
            gripper_contact_force_n: BTreeMap::new(),
            contact_pairs: Some(vec![["bed".into(), "key".into()]]),
            contact_pair_force_n: Some(vec![0.4]),
            capabilities: Capabilities {
                read_tools: vec![],
                motion_tools: vec![],
            },
        };
        let cert = json!({
            "instance":"locator","identity":obs.identity,"verification_sha256":"b".repeat(64),
            "components":{"stop":{"source_digest":"abc","body_origin_scene_m":[0,0,0],"rotation_scene_xyzw":[0,0,0,1],"support":["bed","key"]}},
            "max_shift_m":0.001,"max_angle_deg":1,"min_support_n":0.1,"parked_tcp_scene_m":[0,0,0],
            "operation":{"machine":"gantry","id":"align","inputs":{"blank":1},"outputs":{"aligned":1},"tools":{"locator":1}},
            "limits":{"direction":"+X"}
        });
        let register = json!({"epoch":"run","expected_revision":9,"action":"register","verification_sha256":cert["verification_sha256"]});
        let changes: [fn(&mut Observation); 6] = [
            |o| o.objects.clear(),
            |o| o.objects.get_mut("stop").unwrap().body_origin_scene_m = Some([0.002, 0., 0.]),
            |o| o.objects.get_mut("stop").unwrap().source_digest = "replacement".into(),
            |o| o.identity.configuration_sha256 = "c".repeat(64),
            |o| o.identity.scene_revision += 1,
            |o| o.contact_pair_force_n = None,
        ];
        for change in changes {
            let mut registry =
                Registry::new(serde_json::from_value(cert.clone()).unwrap()).unwrap();
            let mut changed = obs.clone();
            change(&mut changed);
            assert!(registry.handle(&register, &changed).is_err());
            registry.handle(&register, &obs).unwrap();
            registry.inspect(Some(&changed));
            registry.inspect(Some(&obs));
            assert!(matches!(registry.state, State::Invalid));
            assert!(registry.handle(&register, &obs).is_err());
        }
    }
}
