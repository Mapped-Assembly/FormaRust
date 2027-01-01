//! Single-owner machine execution. Physics bindings only exchange controls and observations.
mod assay;
mod assembly;
mod batch;
mod checkpoint;
mod cycle;
pub mod guarded;
pub mod instance;
pub mod live;
mod live_credentials;
mod motion;
mod process;
mod production;
mod program;
mod routing;
pub(crate) mod sequence;
mod stock;
pub mod stream;
mod transfer;
pub use transfer::trial::DeliveryTrial;
mod transfer_contacts;
mod truck;
use crate::Error;
pub use checkpoint::DwellCheckpoint;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

type Map = BTreeMap<String, f64>;
/// The first qualifying reading starts the clock. Require enough subsequent
/// intervals to cover the dwell, even when it ends between solver ticks.
fn dwell_samples(seconds: f64, timestep: f64) -> u64 {
    let whole = (seconds / timestep).floor();
    let extra = u64::from(whole * timestep < seconds);
    (whole as u64).saturating_add(extra).saturating_add(1)
}

#[test]
fn dwell_includes_both_endpoints() {
    assert_eq!(dwell_samples(0.100, 0.002), 51);
    assert_eq!(dwell_samples(0.100, 0.003), 35);
    assert_eq!(dwell_samples(0.001, 0.003), 2);
}

/// Physics boundary; no task progression or scheduling belongs in an implementation.
pub trait Physics {
    /// Advance exactly one model timestep using complete axis controls.
    fn step(&mut self, controls: &Map) -> Result<Feedback, Error>;
    /// Reuse storage only after a replacement sample has been accepted.
    fn recycle(&mut self, _previous: Feedback) {}
}
/// Observed state from the physics engine; never commanded positions.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Feedback {
    /// Engine simulation time.
    pub time_s: f64,
    /// Actual scalar joint values in declared units.
    pub positions: Map,
    /// Physical observations addressed by the package's condition names.
    pub observations: Map,
    /// Engine or physical-limit error, if any.
    pub fault: Option<String>,
    /// Native limited scalar joints: position, lower, upper, unit factor.
    pub joints: Vec<[f64; 4]>,
}
#[derive(Clone, Deserialize)]
struct Axis {
    axis_id: String,
    minimum: f64,
    maximum: f64,
    neutral: f64,
    max_rate: f64,
}
#[derive(Clone, Deserialize)]
struct Parameter {
    minimum: f64,
    maximum: f64,
}
#[derive(Clone, Deserialize, Serialize, PartialEq)]
struct Condition {
    observation: String,
    operator: String,
    value: f64,
}
#[derive(Clone, Deserialize, Serialize, PartialEq)]
struct Completion {
    source: String,
    positions: bool,
    tolerance: f64,
    conditions: Vec<Condition>,
    dwell_s: f64,
    timeout_s: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bilateral: Option<BilateralContact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contact_control: Option<ContactControl>,
}
/// Opt-in bounded servo closure policy, declared by the machine author.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ContactControl {
    /// Desired upper bound on aggregate force per jaw side, in newtons.
    /// This is a feedback threshold, not a hard instantaneous force guarantee.
    pub maximum_force_n: f64,
    /// Fraction of the declared actuator rate used while approaching contact.
    pub approach_rate_fraction: f64,
    /// Fraction of the declared actuator rate used to unload excess force.
    pub unload_rate_fraction: f64,
    /// Stop tightening when global measured penetration reaches this fraction
    /// of the existing hard penetration limit.
    pub penetration_stop_fraction: f64,
    /// Host-declared open-side actuator coordinates in package units.
    pub opening_targets: BTreeMap<String, f64>,
    /// Optional persistent hold policy; absent preserves the original closure experiment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<HoldPolicy>,
}

/// Machine-declared holding band and slip monitoring thresholds.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct HoldPolicy {
    /// Minimum desired normal force on both jaws, not merely contact detection.
    pub minimum_hold_force_n: f64,
    /// Body whose local frame defines relative payload translation.
    pub reference_body: String,
    /// Relative translation warning threshold in millimeters.
    pub slip_warning_mm: f64,
    /// Relative translation loss threshold in millimeters.
    pub slip_loss_mm: f64,
    /// Relative rotation warning threshold in degrees.
    pub slip_warning_deg: f64,
    /// Relative rotation loss threshold in degrees.
    pub slip_loss_deg: f64,
    /// Maximum duration of missing contact or telemetry before loss is latched.
    pub loss_dwell_s: f64,
}
impl HoldPolicy {
    fn valid(&self, contact: &BilateralContact, maximum: f64) -> bool {
        contact
            .jaw_groups
            .iter()
            .any(|g| g.contains(&self.reference_body))
            && self.minimum_hold_force_n.is_finite()
            && self.minimum_hold_force_n >= contact.minimum_force_n
            && self.minimum_hold_force_n < maximum
            && self.slip_warning_mm.is_finite()
            && self.slip_warning_mm > 0.0
            && self.slip_loss_mm.is_finite()
            && self.slip_loss_mm > self.slip_warning_mm
            && self.slip_warning_deg.is_finite()
            && self.slip_warning_deg > 0.0
            && self.slip_loss_deg.is_finite()
            && self.slip_loss_deg > self.slip_warning_deg
            && self.slip_loss_deg <= 180.0
            && self.loss_dwell_s.is_finite()
            && self.loss_dwell_s > 0.0
            && self.loss_dwell_s <= 2.0
    }
}

#[derive(Clone)]
struct HeldGrasp {
    action: Action,
    targets: Map,
    object: String,
    baseline_mm: [f64; 3],
    baseline_rotation: [f64; 9],
    missing_since: Option<f64>,
    lost: bool,
    report: Value,
}

fn relative_mm(feedback: &Feedback, object: &str, reference: &str) -> Option<[f64; 3]> {
    let read = |body: &str, key: &str| {
        feedback
            .observations
            .get(&format!("body:{body}:{key}"))
            .copied()
            .filter(|v| v.is_finite())
    };
    let mut delta = [0.0; 3];
    for (i, key) in ["x_mm", "y_mm", "z_mm"].iter().enumerate() {
        delta[i] = read(object, key)? - read(reference, key)?;
    }
    let mut result = [0.0; 3];
    for (i, value) in result.iter_mut().enumerate() {
        for (j, d) in delta.iter().enumerate() {
            *value += read(reference, &format!("rotation_{}", j * 3 + i))? * d;
        }
    }
    Some(result)
}

// R_reference^T R_object, using measured body rotations in the same native frame.
fn relative_rotation(feedback: &Feedback, object: &str, reference: &str) -> Option<[f64; 9]> {
    let read = |body: &str| {
        let mut matrix = [0.0; 9];
        for (i, value) in matrix.iter_mut().enumerate() {
            *value = *feedback
                .observations
                .get(&format!("body:{body}:rotation_{i}"))?;
        }
        // Reject missing or malformed rotations rather than treating them as no slip.
        for i in 0..3 {
            for j in 0..3 {
                let dot: f64 = (0..3).map(|k| matrix[k * 3 + i] * matrix[k * 3 + j]).sum();
                let expected = if i == j { 1.0 } else { 0.0 };
                if !dot.is_finite() || (dot - expected).abs() > 1e-5 {
                    return None;
                }
            }
        }
        let determinant = matrix[0] * (matrix[4] * matrix[8] - matrix[5] * matrix[7])
            - matrix[1] * (matrix[3] * matrix[8] - matrix[5] * matrix[6])
            + matrix[2] * (matrix[3] * matrix[7] - matrix[4] * matrix[6]);
        if (determinant - 1.0).abs() > 1e-5 {
            return None;
        }
        Some(matrix)
    };
    let a = read(reference)?;
    let b = read(object)?;
    Some(std::array::from_fn(|i| {
        let row = i / 3;
        let col = i % 3;
        (0..3).map(|k| a[k * 3 + row] * b[k * 3 + col]).sum()
    }))
}

fn rotation_delta_deg(a: [f64; 9], b: [f64; 9]) -> f64 {
    let trace: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    ((trace - 1.0) * 0.5).clamp(-1.0, 1.0).acos().to_degrees()
}

impl ContactControl {
    fn validate(&self, contact: &BilateralContact) -> bool {
        self.maximum_force_n.is_finite()
            && self.maximum_force_n > contact.minimum_force_n
            && [
                self.approach_rate_fraction,
                self.unload_rate_fraction,
                self.penetration_stop_fraction,
            ]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0 && *v <= 1.0)
            && self.penetration_stop_fraction < 1.0
            && !self.opening_targets.is_empty()
            && self.opening_targets.values().all(|v| v.is_finite())
            && self
                .hold
                .as_ref()
                .is_none_or(|h| h.valid(contact, self.maximum_force_n))
    }
}

/// Host-declared jaw groups and eligible scene bodies; no object is selected by a command.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct BilateralContact {
    /// Two disjoint sets of physical jaw body names.
    pub jaw_groups: [Vec<String>; 2],
    /// Authorized candidate bodies, discovered from the host scene.
    pub objects: Vec<String>,
    /// Minimum aggregate normal force on each jaw side.
    pub minimum_force_n: f64,
}
impl BilateralContact {
    /// Validate the contact contract against known engine participants.
    pub fn validate(&self, feedback: &Feedback) -> Result<(), Error> {
        let a: std::collections::BTreeSet<_> = self.jaw_groups[0].iter().collect();
        let b: std::collections::BTreeSet<_> = self.jaw_groups[1].iter().collect();
        if a.is_empty()
            || b.is_empty()
            || !a.is_disjoint(&b)
            || a.len() != self.jaw_groups[0].len()
            || b.len() != self.jaw_groups[1].len()
            || self
                .objects
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != self.objects.len()
            || self.objects.is_empty()
            || !self.minimum_force_n.is_finite()
            || self.minimum_force_n <= 0.0
            || self.objects.iter().any(|o| a.contains(o) || b.contains(o))
            || self
                .jaw_groups
                .iter()
                .flatten()
                .chain(self.objects.iter())
                .any(|body| {
                    !feedback
                        .observations
                        .contains_key(&format!("body:{body}:x_mm"))
                })
        {
            return Err(fail(
                "Invalid bilateral contact participants or force threshold",
            ));
        }
        Ok(())
    }
    /// Measured forces for every candidate; absent/incomplete contact telemetry remains unknown.
    pub fn forces(&self, feedback: &Feedback) -> BTreeMap<String, Option<[f64; 2]>> {
        self.objects
            .iter()
            .map(|object| {
                let mut forces = [0.0; 2];
                for (side, jaws) in self.jaw_groups.iter().enumerate() {
                    for jaw in jaws {
                        let mut pair = [jaw, object];
                        pair.sort();
                        let key = format!("body_contact:{}", serde_json::to_string(&pair).unwrap());
                        let Some(force) = observed(feedback, &key) else {
                            return (object.clone(), None);
                        };
                        forces[side] += force;
                    }
                }
                (object.clone(), Some(forces))
            })
            .collect()
    }
}
#[derive(Clone, Deserialize)]
struct Action {
    action_id: String,
    handler: String,
    parameters: BTreeMap<String, Parameter>,
    parameter_axes: BTreeMap<String, String>,
    targets: Map,
    rates: Map,
    completion: Completion,
    tool_parameters: Vec<String>,
}
#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Invocation {
    action_id: String,
    parameters: Map,
}
/// Revision-checked request for an existing, package-declared action.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ActionRequest {
    /// Unique request identifier within the runtime epoch.
    pub request_id: String,
    /// Host runtime epoch, not a scene revision.
    pub epoch: String,
    /// Expected runtime revision at dispatch.
    pub expected_revision: u64,
    /// Package action definition identifier.
    pub action_id: String,
    /// Parameters in the package's declared units.
    pub parameters: BTreeMap<String, f64>,
}

// Fixed when a regulated closure times out. Never extend it on later ticks.
#[derive(Clone, Copy)]
struct ReleaseWindow {
    limit: u64,
    accepted: u64,
}

// A machine-authorized clearance capability, pinned with the physics configuration.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Clearance {
    #[serde(default)]
    job: Option<String>,
    obstacle: String,
    axis: String,
    target: f64,
}

/// Measurements local to one reservation, independent of earlier travel.
#[derive(Clone)]
struct Leg {
    xyz: [String; 3],
    origin: [f64; 3],
    drive: String,
    support: String,
    minimum_support: f64,
    travel_key: String,
    started: f64,
    peak: f64,
    travel: f64,
}

impl Leg {
    fn position(&self, f: &Feedback) -> Result<[f64; 3], Error> {
        let mut xyz = [0.; 3];
        for (v, key) in xyz.iter_mut().zip(&self.xyz) {
            *v = *f
                .observations
                .get(key)
                .ok_or_else(|| fail("Missing transfer position"))?;
        }
        Ok(xyz)
    }

    fn settled(&mut self, f: &Feedback) -> Result<bool, Error> {
        if observed(f, "body_contact_pairs_complete") != Some(1.)
            || observed(f, "contact_pairs_complete") != Some(1.)
        {
            return Err(fail("Incomplete transfer contacts"));
        }
        let force = observed(f, &self.drive).ok_or_else(|| fail("Missing driver contact"))?;
        self.peak = self.peak.max(force);
        self.travel = self
            .position(f)?
            .into_iter()
            .zip(self.origin)
            .map(|(v, start)| (v - start).powi(2))
            .sum::<f64>()
            .sqrt();
        Ok(self.peak > 0.
            && force == 0.
            && observed(f, &self.support).is_some_and(|v| v >= self.minimum_support))
    }
}

/// Rust-owned execution state, shared by native and WASM hosts.
#[derive(Clone)]
pub struct Execution {
    integrated_steps: u64,
    truck: Option<Box<truck::Dispatch>>,
    lanes: BTreeMap<String, Execution>,
    leg: Option<Leg>,
    dock: Option<Box<transfer_contacts::Dock>>,
    factory: Option<crate::factory::Transfer>,
    clearances: Vec<(String, Clearance)>,
    recovery: Option<Value>,
    limits: Value,
    motion: motion::Motion,
    cycle: Option<cycle::Cycle>,
    interactive: Option<Interactive>,
    actions: Vec<(Action, Map)>,
    axes: Vec<Axis>,
    controls: Map,
    starts: Map,
    current: usize,
    elapsed: f64,
    duration: f64,
    satisfied: Option<f64>,
    contact_candidate: Option<String>,
    timestep: f64,
    remainder: f64,
    status: String,
    feedback: Feedback,
    receipts: Vec<Value>,
    error: Option<String>,
    fault_diagnostic: Option<Value>,
    closure_summary: Option<Value>,
    release: Option<ReleaseWindow>,
    closure_measurements: Option<Value>,
    held_grasp: Option<HeldGrasp>,
}
#[derive(Clone)]
struct Interactive {
    program: Option<Box<program::Program>>,
    batch: Option<batch::Batch>,
    sequence: Option<sequence::Sequence>,
    transfer: Option<transfer::Transfer>,
    inventory: Option<crate::factory::inventory::Live>,
    stock: Option<stock::Stock>,
    production: Option<crate::factory::live::Live>,
    agents: instance::Agents,
    lineage: Vec<live::Fork>,
    target: Option<Value>,
    epoch: String,
    revision: u64,
    // Revision immediately before each pause. Only resumed runs can be saved.
    pause_revisions: Vec<u64>,
    definitions: Vec<Action>,
    requests: BTreeMap<String, (ActionRequest, Value)>,
    active: Option<String>,
    allowed_axes: std::collections::BTreeSet<String>,
    allowed_actions: std::collections::BTreeSet<String>,
}

// Missing contact pairs mean zero only when both geoms are known and the
// engine reports a complete contact collection. Unknown remains unknown.
fn observed(feedback: &Feedback, key: &str) -> Option<f64> {
    if let Some(value) = feedback.observations.get(key) {
        return Some(*value);
    }
    let (prefix, encoded) = if let Some(v) = key.strip_prefix("contact:") {
        ("contact:", v)
    } else {
        ("body_contact:", key.strip_prefix("body_contact:")?)
    };
    let pair: [String; 2] = serde_json::from_str(encoded).ok()?;
    if feedback.observations.get("contact_pairs_complete") != Some(&1.0)
        || key != format!("{prefix}{}", serde_json::to_string(&pair).ok()?)
        || pair[0] > pair[1]
        || pair[0] == pair[1]
        || pair.iter().any(|g| {
            !feedback
                .observations
                .contains_key(&if prefix == "contact:" {
                    format!("geom:{g}:normal_force_n")
                } else {
                    format!("body:{g}:x_mm")
                })
        })
        || (prefix == "body_contact:"
            && feedback.observations.get("body_contact_pairs_complete") != Some(&1.0))
    {
        return None;
    }
    Some(0.0)
}

// Contact closure is a bounded servo command with sustained positive pair
// forces, not an assertion that the object is stably grasped.
fn contact_completion(action: &Action) -> bool {
    let c = &action.completion;
    if c.bilateral.is_some() {
        return action.handler == "grip"
            && !c.positions
            && c.dwell_s > 0.0
            && c.conditions.is_empty();
    }
    if action.handler != "grip" || c.positions || c.dwell_s <= 0.0 || c.conditions.len() != 2 {
        return false;
    }
    let pairs: Vec<[String; 2]> = c
        .conditions
        .iter()
        .filter_map(|p| {
            if !["gte", "gt"].contains(&p.operator.as_str()) || p.value <= 0.0 {
                return None;
            }
            serde_json::from_str(
                p.observation
                    .strip_prefix("contact:")
                    .or_else(|| p.observation.strip_prefix("body_contact:"))?,
            )
            .ok()
        })
        .collect();
    pairs.len() == 2
        && pairs[0] != pairs[1]
        && pairs.iter().all(|p| p[0] != p[1])
        && pairs[0].iter().filter(|g| pairs[1].contains(g)).count() == 1
}

fn validate_invocation(
    definitions: &[Action],
    axes: &[Axis],
    initial: &Feedback,
    call: Invocation,
) -> Result<(Action, Map), Error> {
    let matches: Vec<_> = definitions
        .iter()
        .filter(|a| a.action_id == call.action_id)
        .collect();
    if matches.len() != 1 {
        return Err(fail("Missing or ambiguous action"));
    }
    let a = matches[0].clone();
    let c = &a.completion;
    if let Some(contact) = &c.bilateral {
        contact.validate(initial)?;
    }
    if c.contact_control.as_ref().is_some_and(|policy| {
        c.bilateral
            .as_ref()
            .is_none_or(|contact| !policy.validate(contact))
    }) {
        return Err(fail(
            "Invalid contact-control policy or missing bilateral contract",
        ));
    }
    if (a.handler != "move" && !contact_completion(&a))
        || (c.bilateral.is_some() && !contact_completion(&a))
        || !a.tool_parameters.is_empty()
        || c.source != "simulated"
        || ![c.tolerance, c.dwell_s, c.timeout_s]
            .iter()
            .all(|v| v.is_finite())
        || c.tolerance < 0.0
        || c.dwell_s < 0.0
        || c.timeout_s <= c.dwell_s
        || call.parameters.len() != a.parameters.len()
    {
        return Err(fail("Unsupported action or invalid completion contract"));
    }
    let mut targets = a.targets.clone();
    for (name, p) in &a.parameters {
        let v = *call
            .parameters
            .get(name)
            .ok_or_else(|| fail("Missing parameter"))?;
        let axis = a
            .parameter_axes
            .get(name)
            .ok_or_else(|| fail("Missing parameter axis"))?;
        if !v.is_finite()
            || v < p.minimum
            || v > p.maximum
            || targets.insert(axis.clone(), v).is_some()
        {
            return Err(fail("Invalid or duplicate target"));
        }
    }
    if targets.is_empty() {
        return Err(fail("Empty action targets"));
    }
    for (id, v) in &targets {
        let axis = axes
            .iter()
            .find(|x| x.axis_id == *id)
            .ok_or_else(|| fail("Unknown target axis"))?;
        let rate = *a.rates.get(id).unwrap_or(&axis.max_rate);
        if !v.is_finite()
            || *v < axis.minimum
            || *v > axis.maximum
            || !rate.is_finite()
            || rate <= 0.0
            || rate > axis.max_rate
        {
            return Err(fail("Target or rate exceeds axis limits"));
        }
    }
    if let Some(policy) = &c.contact_control {
        if policy.opening_targets.keys().ne(targets.keys())
            || policy.opening_targets.iter().any(|(id, value)| {
                axes.iter()
                    .find(|a| &a.axis_id == id)
                    .is_none_or(|a| *value < a.minimum || *value > a.maximum)
            })
        {
            return Err(fail("Contact policy opening axes or bounds invalid"));
        }
    }
    for condition in &c.conditions {
        if !["gte", "lte", "gt", "lt", "eq"].contains(&condition.operator.as_str())
            || !condition.value.is_finite()
            || observed(initial, &condition.observation).is_none()
        {
            return Err(fail("Unsupported or absent physical observation"));
        }
    }

    Ok((a, targets))
}

fn fail(message: &str) -> Error {
    Error::new("EXECUTION", "runtime", message)
}
impl Execution {
    /// Validate the complete task before allowing any actuator change.
    pub fn new(
        package: &Value,
        task: &Value,
        config: &Value,
        timestep: f64,
        initial: Feedback,
    ) -> Result<Self, Error> {
        Self::construct(package, task, config, timestep, initial, None)
    }

    /// Create an idle execution session with no predefined actions. The trusted
    /// host supplies the epoch and authorization allowlists.
    pub fn interactive(
        package: &Value,
        config: &Value,
        timestep: f64,
        initial: Feedback,
        epoch: String,
        allowed_axes: std::collections::BTreeSet<String>,
        allowed_actions: std::collections::BTreeSet<String>,
    ) -> Result<Self, Error> {
        if sequence::pinned(config) {
            return Err(fail("Process requires scoped observation"));
        }
        if config.get("live_program").is_some() {
            return Err(fail("Gantry programs require scoped observation"));
        }
        let session = Interactive {
            program: None,
            batch: None,
            sequence: None,
            transfer: None,
            inventory: None,
            stock: None,
            production: None,
            agents: Default::default(),
            lineage: vec![],
            target: None,
            epoch,
            revision: 0,
            pause_revisions: vec![],
            definitions: vec![],
            requests: BTreeMap::new(),
            active: None,
            allowed_axes,
            allowed_actions,
        };
        Self::start_interactive(package, config, timestep, initial, session)
    }

    fn start_interactive(
        package: &Value,
        config: &Value,
        timestep: f64,
        initial: Feedback,
        session: Interactive,
    ) -> Result<Self, Error> {
        if config.get("stock_pulls").is_some() != session.stock.is_some() {
            return Err(fail("Pull stations require scoped observation"));
        }
        if config.get("instance_controls").is_some() != session.target.is_some() {
            return Err(fail("Explicit instance selection required"));
        }
        if session.epoch.trim().is_empty()
            || session.epoch.len() > 128
            || session.allowed_axes.is_empty()
            || session.allowed_actions.is_empty()
        {
            return Err(fail("Invalid interactive authorization"));
        }
        let task = json!({
            "format": "forma.native-runtime-task", "version": 1,
            "machine_id": package["definition"]["machine_id"],
            "configuration_sha256": package["adapter"]["configuration_sha256"],
            "actions": []
        });
        Self::construct(package, &task, config, timestep, initial, Some(session))
    }

    fn construct(
        package: &Value,
        task: &Value,
        config: &Value,
        timestep: f64,
        initial: Feedback,
        mut interactive: Option<Interactive>,
    ) -> Result<Self, Error> {
        if config["format"] != "forma.mujoco-joints"
            || config["version"] != 1
            || config["definition"] != package["definition"]
            || package["format"] != "forma.machine-package"
            || task["format"] != "forma.native-runtime-task"
            || package["version"] != 1
            || task["version"] != 1
            || package["definition"]["machine_id"] != task["machine_id"]
            || task["configuration_sha256"]
                .as_str()
                .is_none_or(|s| s.len() != 64)
            || package["adapter"]["configuration_sha256"] != task["configuration_sha256"]
            || !timestep.is_finite()
            || timestep <= 0.0
            || timestep > 0.1
        {
            return Err(fail("Incompatible package, task pin, or timestep"));
        }
        let actual_pin = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(config).map_err(|e| fail(&e.to_string()))?)
        );
        if task["configuration_sha256"] != actual_pin {
            return Err(fail("Configuration content does not match its task pin"));
        }
        let decode = |e: serde_json::Error| fail(&e.to_string());
        let axes: Vec<Axis> =
            serde_json::from_value(package["definition"]["axes"].clone()).map_err(decode)?;
        let definitions: Vec<Action> =
            serde_json::from_value(package["actions"].clone()).map_err(decode)?;
        // A regulated action must match the configuration-pinned machine policy.
        for action in &definitions {
            let pinned = &config["contact_control"][&action.action_id];
            if let Some(policy) = &action.completion.contact_control {
                if serde_json::from_value::<ContactControl>(pinned.clone())
                    .ok()
                    .as_ref()
                    != Some(policy)
                    || config["physical_limits"]["penetration_mm"]
                        .as_f64()
                        .is_none_or(|v| !v.is_finite() || v <= 0.0)
                {
                    return Err(fail(
                        "Contact policy must be configuration-pinned with physical limits",
                    ));
                }
            } else if !pinned.is_null() {
                return Err(fail("Pinned contact policy missing from action"));
            }
        }
        let invocations: Vec<Invocation> =
            serde_json::from_value(task["actions"].clone()).map_err(decode)?;
        let controls: Map = axes
            .iter()
            .map(|a| (a.axis_id.clone(), a.neutral))
            .collect();
        if axes.is_empty()
            || controls.len() != axes.len()
            || (invocations.is_empty() && interactive.is_none())
            || initial.fault.is_some()
        {
            return Err(fail("Empty task, duplicate axes, or initial physics fault"));
        }
        for a in &axes {
            if ![a.minimum, a.maximum, a.neutral, a.max_rate]
                .iter()
                .all(|n| n.is_finite())
                || a.minimum > a.neutral
                || a.neutral > a.maximum
                || a.max_rate <= 0.0
            {
                return Err(fail("Invalid axis limits"));
            }
        }
        let mut actions = Vec::new();
        for call in invocations {
            actions.push(validate_invocation(&definitions, &axes, &initial, call)?);
        }
        if let Some(session) = interactive.as_mut() {
            if session
                .allowed_axes
                .iter()
                .any(|id| !axes.iter().any(|a| &a.axis_id == id))
                || session
                    .allowed_actions
                    .iter()
                    .any(|id| definitions.iter().filter(|a| &a.action_id == id).count() != 1)
            {
                return Err(fail("Unknown or ambiguous authorized capability"));
            }
            for action in definitions
                .iter()
                .filter(|a| session.allowed_actions.contains(&a.action_id))
            {
                let parameters = action
                    .parameters
                    .iter()
                    .map(|(id, p)| (id.clone(), p.minimum))
                    .collect();
                let validated = validate_invocation(
                    &definitions,
                    &axes,
                    &initial,
                    Invocation {
                        action_id: action.action_id.clone(),
                        parameters,
                    },
                )?;
                if session.target.is_some()
                    && (action.handler != "move" || validated.1.len() != session.allowed_axes.len())
                {
                    return Err(fail("Expected one position target per selected axis"));
                }
                if validated
                    .1
                    .keys()
                    .any(|id| !session.allowed_axes.contains(id))
                    || (!action.completion.positions && !contact_completion(action))
                    || action.completion.timeout_s > 30.0
                {
                    return Err(fail("Unsupported or unauthorized interactive capability"));
                }
            }
            session.definitions = definitions;
        }
        let status = if interactive.is_some() {
            "waiting_for_action"
        } else {
            "ready"
        };
        let mut clearances = Vec::new();
        let mut legs = BTreeMap::new();
        let mut docks = BTreeMap::new();
        let factory = if task.get("factory").is_some() {
            let (binding, bodies) = crate::factory::Transfer::bind(task, package)?;
            let ids = binding.ids();
            let parallel = ids.len() > 1;
            if parallel && (actions.len() != ids.len() || interactive.is_some()) {
                return Err(fail("Expected one transfer action per parallel job"));
            }
            if let Some(contacts) = config.get("transfer_contacts") {
                docks = transfer_contacts::validate(contacts, &ids, &bodies, &actions, &initial)?;
                if !docks.is_empty() && (!parallel || binding.pipeline.is_some()) {
                    return Err(fail(
                        "Dock evidence requires independent parallel transfers",
                    ));
                }
            }
            let mut owners = BTreeMap::new();
            for (index, body) in bodies.into_iter().enumerate() {
                let (last, targets) = if parallel {
                    &actions[index]
                } else {
                    actions.last().ok_or_else(|| fail("No transfer action"))?
                };
                let completion = &last.completion;
                if parallel
                    && (completion.contact_control.is_some()
                        || completion.bilateral.is_some()
                        || targets.keys().any(|axis| {
                            owners.insert(axis.clone(), index).is_some_and(|old| {
                                binding.pipeline.is_none()
                                    || binding.carrier(&ids[old]) != binding.carrier(&ids[index])
                            })
                        }))
                {
                    return Err(fail("Expected independent position actuators"));
                }
                // Reuse the action's validated dwell and live observations. A servo position
                // alone cannot prove that the declared inventory entity moved or settled.
                let bound = |field: &str, op: &str| {
                    completion
                        .conditions
                        .iter()
                        .find(|c| {
                            c.observation == format!("body:{body}:{field}") && c.operator == op
                        })
                        .map(|c| c.value)
                };
                for axis in ["x_mm", "y_mm", "z_mm"] {
                    if !matches!((bound(axis,"gte"),bound(axis,"lte")),(Some(lo),Some(hi)) if lo<hi)
                    {
                        return Err(fail("Expected payload destination bounds"));
                    }
                }
                if !completion.positions
                    || completion.dwell_s <= 0.0
                    || !bound("travel_mm", "gte").is_some_and(|x| x > 0.0)
                    || !bound("linear_speed_m_s", "lte").is_some_and(|x| x > 0.0)
                    || !bound("angular_speed_rad_s", "lte").is_some_and(|x| x > 0.0)
                {
                    return Err(fail("Expected payload displacement and settling gates"));
                }
                if let Some(line) = &binding.pipeline {
                    let id = &ids[index];
                    let driver = binding.carrier(id);
                    let contact = |other: &str| {
                        crate::observation::contact_key(&body, other).replacen(
                            "contact:",
                            "body_contact:",
                            1,
                        )
                    };
                    if driver == line.support
                        || driver == body
                        || line.support == body
                        || last.action_id != *id
                        || targets.is_empty()
                        || observed(&initial, &contact(driver)).is_none()
                        || observed(&initial, &contact(&line.support)).is_none()
                    {
                        return Err(fail("Invalid pipeline action or contact participant"));
                    }
                    legs.insert(
                        id.clone(),
                        Leg {
                            xyz: ["x", "y", "z"].map(|axis| format!("body:{body}:{axis}_mm")),
                            origin: [0.; 3],
                            drive: contact(driver),
                            support: contact(&line.support),
                            minimum_support: line.minimum_support_n,
                            travel_key: format!("body:{body}:travel_mm"),
                            started: 0.,
                            peak: 0.,
                            travel: 0.,
                        },
                    );
                }
                if let Some(raw) = config.get("transfer_clearances") {
                    let options: Vec<Clearance> =
                        serde_json::from_value(raw.clone()).map_err(decode)?;

                    if options.len() > 16
                        || completion.contact_control.is_some()
                        || completion.bilateral.is_some()
                        || interactive.is_some()
                    {
                        return Err(fail("Unsupported transfer clearance policy"));
                    }
                    for option in options {
                        if parallel && option.job.is_none()
                            || option.job.as_ref().is_some_and(|id| !ids.contains(id))
                        {
                            return Err(fail("Unknown clearance owner"));
                        }
                        if option.job.as_ref().is_some_and(|id| id != &ids[index]) {
                            continue;
                        }
                        if owners
                            .insert(option.axis.clone(), index)
                            .is_some_and(|old| old != index)
                        {
                            return Err(fail("Shared clearance axis"));
                        }

                        let axis = axes
                            .iter()
                            .find(|a| a.axis_id == option.axis)
                            .ok_or_else(|| fail("Unknown clearance axis"))?;
                        if targets.contains_key(&option.axis)
                            || last.rates.get(&option.axis).is_some_and(|rate| {
                                !rate.is_finite() || *rate <= 0.0 || *rate > axis.max_rate
                            })
                            || !(axis.minimum..=axis.maximum).contains(&option.target)
                            || option.obstacle == body
                            || !initial
                                .observations
                                .contains_key(&format!("body:{}:x_mm", option.obstacle))
                        {
                            return Err(fail("Invalid clearance capability"));
                        }
                        clearances.push((body.clone(), option));
                    }
                }
            }
            Some(binding)
        } else {
            None
        };
        let mut result = Self {
            integrated_steps: 0,
            truck: None,
            lanes: BTreeMap::new(),
            leg: None,
            dock: None,
            factory,
            clearances,
            recovery: None,
            limits: config["physical_limits"].clone(),
            motion: motion::Motion::compile(config)?,
            cycle: None,
            interactive,
            axes,
            actions,
            starts: controls.clone(),
            controls,
            current: 0,
            elapsed: 0.0,
            duration: 0.0,
            satisfied: None,
            contact_candidate: None,
            timestep,
            remainder: 0.0,
            status: status.into(),
            feedback: initial,
            receipts: vec![],
            error: None,
            fault_diagnostic: None,
            closure_summary: None,
            release: None,
            closure_measurements: None,
            held_grasp: None,
        };
        result.validate_feedback(&result.feedback)?;
        if result.interactive.is_none() {
            result.begin();
        }
        if let Some(binding) = &result.factory {
            let ids = binding.ids();
            if ids.len() > 1 {
                let mut template = result.clone();
                template.factory = None;
                template.actions.clear();
                template.status = "running".into();
                for (id, action) in ids.into_iter().zip(&result.actions) {
                    let mut lane = template.clone();
                    lane.actions.push(action.clone());
                    lane.dock = docks.remove(&id).map(Box::new);
                    lane.clearances
                        .retain(|(_, option)| option.job.as_ref() == Some(&id));
                    if let Some(leg) = legs.remove(&id) {
                        lane.leg = Some(leg);
                        lane.status = "pending".into();
                    } else {
                        lane.begin();
                    }
                    result.lanes.insert(id, lane);
                }
            }
        }
        if config.get("truck_dispatch").is_some() {
            result.truck = Some(Box::new(truck::Dispatch::bind(config, &result)?));
        }
        result.admit_reserved()?;
        Ok(result)
    }
    /// Fork the scheduler for a disposable, non-authoritative physics experiment.
    /// The caller must supply independent engine data copied from the same live instant.
    /// Existing receipts are not needed for a hypothetical action and are discarded.
    pub fn fork_preview(&self) -> Result<Self, Error> {
        let session = self
            .interactive
            .as_ref()
            .filter(|_| self.status == "waiting_for_action")
            .ok_or_else(|| fail("Preview requires idle interactive execution"))?;
        // Keep ordinary Clone lossless for live checkpoints. Build this branch
        // explicitly so neither history is even temporarily materialized.
        Ok(Self {
            integrated_steps: self.integrated_steps,
            truck: None,
            lanes: self.lanes.clone(),
            leg: self.leg.clone(),
            dock: self.dock.clone(),
            factory: self.factory.clone(),
            clearances: self.clearances.clone(),
            recovery: self.recovery.clone(),
            limits: self.limits.clone(),
            motion: self.motion.clone(),
            cycle: self.cycle.clone(),
            interactive: Some(Interactive {
                program: None,
                batch: session.batch.clone(),
                sequence: session.sequence.clone(),
                transfer: session.transfer.clone(),
                inventory: session.inventory.clone(),
                stock: session.stock.clone(),
                production: session.production.clone(),
                agents: Default::default(),
                lineage: session.lineage.clone(),
                target: session.target.clone(),
                epoch: session.epoch.clone(),
                revision: session.revision,
                pause_revisions: session.pause_revisions.clone(),
                definitions: session.definitions.clone(),
                requests: BTreeMap::new(),
                active: None,
                allowed_axes: session.allowed_axes.clone(),
                allowed_actions: session.allowed_actions.clone(),
            }),
            actions: self.actions.clone(),
            axes: self.axes.clone(),
            controls: self.controls.clone(),
            starts: self.starts.clone(),
            current: self.current,
            elapsed: self.elapsed,
            duration: self.duration,
            satisfied: self.satisfied,
            contact_candidate: self.contact_candidate.clone(),
            timestep: self.timestep,
            remainder: self.remainder,
            status: self.status.clone(),
            feedback: self.feedback.clone(),
            receipts: Vec::new(),
            error: self.error.clone(),
            fault_diagnostic: self.fault_diagnostic.clone(),
            closure_summary: self.closure_summary.clone(),
            release: self.release,
            closure_measurements: self.closure_measurements.clone(),
            held_grasp: self.held_grasp.clone(),
        })
    }

    /// Validated physics samples on this timeline, including restored steps.
    pub fn integrated_steps(&self) -> u64 {
        self.integrated_steps
    }

    /// Current validated simulation time, without serializing execution history.
    pub fn time_s(&self) -> f64 {
        self.feedback.time_s
    }
    /// Model timestep shared by live execution and disposable previews.
    pub fn timestep_s(&self) -> f64 {
        self.timestep
    }

    /// Current scheduler state, without constructing a report.
    pub fn status(&self) -> &str {
        &self.status
    }

    /// Interactive epoch, absent for batch tasks.
    pub fn runtime_epoch(&self) -> Option<&str> {
        self.interactive
            .as_ref()
            .map(|session| session.epoch.as_str())
    }

    /// Revision of the current interactive state, absent for batch tasks.
    pub fn runtime_revision(&self) -> Option<u64> {
        self.interactive.as_ref().map(|session| session.revision)
    }

    /// Borrow one accepted or terminal receipt without copying the session history.
    pub fn request_receipt(&self, id: &str) -> Option<&Value> {
        self.interactive
            .as_ref()?
            .requests
            .get(id)
            .map(|(_, receipt)| receipt)
    }

    /// True while the canonical scheduler is executing an accepted action.
    pub fn is_running(&self) -> bool {
        self.status == "running"
    }

    /// Resolve one hypothetical action using the same authorization and bounds as live dispatch.
    /// This does not allocate a request, advance a revision, or change actuator controls.
    pub fn preview_action(
        &self,
        action_id: &str,
        parameters: BTreeMap<String, f64>,
        permitted_axes: &std::collections::BTreeSet<String>,
    ) -> Result<BTreeMap<String, f64>, Error> {
        let session = self
            .interactive
            .as_ref()
            .ok_or_else(|| fail("Not interactive"))?;
        if self.status != "waiting_for_action" || !session.allowed_actions.contains(action_id) {
            return Err(fail("Runtime not idle or action not authorized"));
        }
        let (_, targets) = validate_invocation(
            &session.definitions,
            &self.axes,
            &self.feedback,
            Invocation {
                action_id: action_id.to_owned(),
                parameters,
            },
        )?;
        if targets
            .keys()
            .any(|id| !session.allowed_axes.contains(id) || !permitted_axes.contains(id))
        {
            return Err(fail("Preview action targets unauthorized axis"));
        }
        Ok(targets)
    }

    /// Discover the host-authorized package actions and their parameter constraints.
    /// This reports declared capabilities; individual invocations still require validation.
    pub fn interactive_capabilities(&self) -> Result<Value, Error> {
        let session = self
            .interactive
            .as_ref()
            .ok_or_else(|| fail("Not interactive"))?;
        let actions: Vec<Value> = session.definitions.iter()
            .filter(|a| session.allowed_actions.contains(&a.action_id))
            .map(|a| json!({
                "action_id": a.action_id,
                "handler": a.handler,
                "parameters": a.parameters.iter().map(|(id,p)| (id.clone(), json!({"minimum":p.minimum,"maximum":p.maximum,"axis_id":a.parameter_axes.get(id)}))).collect::<BTreeMap<_,_>>(),
                "fixed_targets": a.targets,
                "rates": a.rates,
                "completion": a.completion
            })).collect();
        let mut capabilities =
            json!({"epoch":session.epoch,"runtime_revision":session.revision,"actions":actions});
        if let Some(target) = &session.target {
            capabilities["target"] = target.clone();
        }
        Ok(capabilities)
    }

    /// Accept one authorized action on the existing engine. Exact retries return
    /// the original/current request receipt without stepping or dispatching twice.
    pub fn dispatch_gripper(
        &mut self,
        request: ActionRequest,
        gripper_axes: &std::collections::BTreeSet<String>,
    ) -> Result<Value, Error> {
        let definition = self
            .interactive
            .as_ref()
            .and_then(|s| {
                s.definitions
                    .iter()
                    .find(|a| a.action_id == request.action_id)
            })
            .ok_or_else(|| fail("Gripper action not authorized"))?;
        if definition
            .targets
            .keys()
            .chain(definition.parameter_axes.values())
            .any(|axis| !gripper_axes.contains(axis))
        {
            return Err(fail("Action is not a scoped gripper action"));
        }
        self.dispatch(request)
    }

    /// Accept one revision-checked package invocation without host-specific task logic.
    pub fn dispatch(&mut self, request: ActionRequest) -> Result<Value, Error> {
        self.dispatch_bound(request, None)
    }

    fn dispatch_bound(
        &mut self,
        request: ActionRequest,
        agent: Option<&instance::Binding>,
    ) -> Result<Value, Error> {
        let session = self
            .interactive
            .as_ref()
            .ok_or_else(|| fail("Not interactive"))?;
        if session.program.is_some() {
            return Err(fail("Gantry program owns dispatch"));
        }
        if session.agents.active.is_some() != agent.is_some() {
            return Err(fail("Active agent owns dispatch"));
        }
        if request.epoch != session.epoch
            || request.request_id.trim().is_empty()
            || request.request_id.len() > 128
            || request.parameters.values().any(|v| !v.is_finite())
        {
            return Err(fail("Invalid action identity or parameters"));
        }
        if let Some((previous, receipt)) = session.requests.get(&request.request_id) {
            if previous == &request
                && receipt["target"]["session_id"].as_str()
                    == agent.and_then(|b| b.target["session_id"].as_str())
            {
                return Ok(receipt.clone());
            }
            return Err(fail("Request ID reused with different payload"));
        }
        if session
            .lineage
            .last()
            .is_some_and(|edge| request.request_id != edge.request_id(request.expected_revision))
        {
            return Err(fail("Request belongs to another run"));
        }
        if self.status != "waiting_for_action"
            || request.expected_revision != session.revision
            || session.requests.len() >= 256
            || session.revision == u64::MAX
        {
            return Err(fail(
                "Runtime busy, terminal, stale or action budget exhausted",
            ));
        }
        if !agent.map_or_else(
            || session.allowed_actions.contains(&request.action_id),
            |a| a.action == request.action_id,
        ) {
            return Err(fail("Action not authorized"));
        }
        let action = validate_invocation(
            &session.definitions,
            &self.axes,
            &self.feedback,
            Invocation {
                action_id: request.action_id.clone(),
                parameters: request.parameters.clone(),
            },
        )?;
        if (!action.0.completion.positions && !contact_completion(&action.0))
            || action.0.completion.timeout_s > 30.0
        {
            return Err(fail(
                "Interactive action requires measured position completion and a bounded timeout",
            ));
        }
        if action.1.keys().any(|id| {
            !agent.map_or_else(
                || session.allowed_axes.contains(id),
                |a| a.parameters.contains_key(id),
            )
        }) {
            return Err(fail("Action targets unauthorized axis"));
        }
        if let Some(batch) = &session.batch {
            batch.authorize(agent, &request)?;
        }
        if let Some(sequence) = &session.sequence {
            sequence.authorize(agent, &request)?;
        }
        if let Some(transfer) = &session.transfer {
            transfer.authorize(agent.and_then(|b| b.target["instance_id"].as_str()))?;
        }
        let pending = if let Some(stock) = &session.stock {
            stock.stage(&request, &action.1, self.integrated_steps)?
        } else {
            None
        };
        self.actions = vec![action];
        self.current = 0;
        self.error = None;
        self.fault_diagnostic = None;
        self.remainder = 0.0;
        self.begin();
        self.status = "running".into();
        let session = self.interactive.as_mut().expect("interactive session");
        if let Some(stock) = &mut session.stock {
            stock.pending = pending;
        }
        session.revision += 1;
        let mut receipt = json!({"request_id":request.request_id,"action_id":request.action_id,
            "status":"accepted","runtime_revision":session.revision,"time_s":self.feedback.time_s});
        if let Some(target) = agent.map(|a| &a.target).or(session.target.as_ref()) {
            receipt["target"] = target.clone();
            if let Some(factory) = &mut session.production {
                factory.dispatched(
                    target["instance_id"].as_str().expect("verified target"),
                    &self.actions[0].1,
                );
            }
        }
        session.active = Some(request.request_id.clone());
        session
            .requests
            .insert(request.request_id.clone(), (request, receipt.clone()));
        Ok(receipt)
    }

    fn bump_revision(&mut self) {
        if let Some(session) = self.interactive.as_mut() {
            session.revision = session.revision.saturating_add(1);
        }
    }

    fn finish_request(&mut self, status: &str, message: Option<String>) {
        if let Some(session) = self.interactive.as_mut() {
            if let Some(id) = session.active.take() {
                if let Some(stock) = &mut session.stock {
                    stock.finish(status == "completed");
                }
                if let Some((request, receipt)) = session.requests.get_mut(&id) {
                    let accepted_target = receipt.get("target").cloned();
                    *receipt = json!({"request_id":id,"action_id":request.action_id,
                        "status":status,"runtime_revision":session.revision,
                        "time_s":self.feedback.time_s,"error":message,
                        "feedback_valid":status != "faulted","feedback":self.feedback});
                    if let Some(target) = accepted_target {
                        receipt["target"] = target;
                    }
                    if !matches!(status, "faulted" | "cancelled") {
                        if let Some(held) = &self.held_grasp {
                            receipt["grasp_hold"] = held.report.clone();
                        }
                    }
                    if let Some(summary) = &self.closure_summary {
                        receipt["contact_control"] = summary.clone();
                    }
                    if let Some(measurements) = &self.closure_measurements {
                        receipt["closure_measurements"] = measurements.clone();
                    }
                    if status == "faulted" {
                        receipt["fault_diagnostic"] = json!(self.fault_diagnostic);
                    }
                }
            }
        }
    }

    fn begin(&mut self) {
        if let Some(held) = &self.held_grasp {
            if self.actions[self.current]
                .1
                .keys()
                .any(|id| held.targets.contains_key(id))
            {
                self.held_grasp = None;
            }
        }
        self.starts = self.controls.clone();
        self.elapsed = 0.0;
        self.satisfied = None;
        if let Some(dock) = &mut self.dock {
            dock.reset_attempt();
        }
        self.contact_candidate = None;
        self.closure_summary = None;
        self.release = None;
        self.closure_measurements = None;
        let (action, targets) = &self.actions[self.current];
        if let Some(cycle) = &self.cycle {
            self.duration = 360. / f64::from(cycle.rate);
            return;
        }
        self.duration = targets
            .iter()
            .map(|(id, v)| {
                let axis = self.axes.iter().find(|a| a.axis_id == *id).unwrap();
                (v - self.controls[id]).abs() / action.rates.get(id).unwrap_or(&axis.max_rate)
            })
            .fold(0.0, f64::max);
    }
    fn validate_feedback(&self, f: &Feedback) -> Result<(), Error> {
        if let Some(error) = &f.fault {
            return Err(fail(error));
        }
        if !self.limits.is_null() {
            let penetration = self.limits["penetration_mm"]
                .as_f64()
                .ok_or_else(|| fail("Missing penetration limit"))?;
            if f.observations
                .get("max_penetration_mm")
                .is_none_or(|v| *v > penetration)
            {
                return Err(fail("Physical penetration limit exceeded"));
            }
            for [position, lower, upper, factor] in &f.joints {
                let key = if *factor == 0.001 {
                    "joint_linear_mm"
                } else {
                    "joint_angular_degree"
                };
                let tolerance = self.limits[key]
                    .as_f64()
                    .ok_or_else(|| fail("Missing native excursion limit"))?
                    * factor;
                if ![position, lower, upper, factor]
                    .iter()
                    .all(|v| v.is_finite())
                    || *position < lower - tolerance
                    || *position > upper + tolerance
                {
                    return Err(fail("Native joint excursion limit exceeded"));
                }
            }
        }
        if !f.time_s.is_finite()
            || f.positions.len() != self.axes.len()
            || self
                .axes
                .iter()
                .any(|a| !f.positions.get(&a.axis_id).is_some_and(|v| v.is_finite()))
            || f.observations.values().any(|v| !v.is_finite())
        {
            return Err(fail("Incomplete or nonfinite physics feedback"));
        }
        self.motion.check(&self.axes, f)
    }
    /// Start or resume. Completed and faulted runs require a new instance.
    pub fn start(&mut self) -> Result<(), Error> {
        if !["ready", "paused"].contains(&self.status.as_str()) {
            return Err(fail("Run cannot start in this state"));
        }
        self.status = "running".into();
        self.bump_revision();
        Ok(())
    }
    /// Pause without advancing simulation or dwell clocks.
    pub fn pause(&mut self) {
        if self.status == "running" {
            self.status = "paused".into();
            if let Some(session) = &mut self.interactive {
                // Bound history even for an unsaved run. The cursor's revision
                // check prevents capture if the history no longer fits.
                if session.pause_revisions.len() < live::MAX_TICKS as usize {
                    session.pause_revisions.push(session.revision);
                }
            } else {
                self.remainder = 0.0;
            }
            self.bump_revision();
        }
    }
    /// Cancel irreversibly; no later action can be dispatched.
    pub fn cancel(&mut self) {
        if ["ready", "paused", "running", "waiting_for_action"].contains(&self.status.as_str()) {
            self.status = "cancelled".into();
            self.remainder = 0.0;
            self.bump_revision();
            self.finish_request("cancelled", None);
        }
    }
    /// Consume a bounded wall interval; no network or UI polling controls physics.
    pub fn advance<P: Physics>(&mut self, seconds: f64, physics: &mut P) -> Result<(), Error> {
        if !seconds.is_finite() || !(0.0..=0.1).contains(&seconds) {
            return Err(fail("Advance must be between zero and 100 ms"));
        }
        if self.status != "running" {
            return Ok(());
        }
        self.remainder += seconds;
        while self.remainder + 1e-12 >= self.timestep && self.status == "running" {
            self.tick(physics)?;
            self.remainder = (self.remainder - self.timestep).max(0.0);
        }
        Ok(())
    }
    fn regulated_contact_state(
        &self,
        contract: &BilateralContact,
        policy: &ContactControl,
    ) -> (bool, bool, bool) {
        let forces = contract.forces(&self.feedback);
        let observations = &self.feedback.observations;
        let mut complete = observations.get("body_contact_pairs_complete") == Some(&1.0)
            && observations.get("contact_pairs_complete") == Some(&1.0)
            && forces
                .values()
                .all(|f| f.is_some_and(|f| f.iter().all(|v| v.is_finite() && *v >= 0.0)));
        let depth = observations
            .get("max_penetration_mm")
            .copied()
            .zip(self.limits["penetration_mm"].as_f64())
            .filter(|(p, l)| p.is_finite() && *p >= 0.0 && l.is_finite() && *l > 0.0);
        let mut overload = forces
            .values()
            .flatten()
            .any(|f| f.iter().any(|v| *v > policy.maximum_force_n));
        // Contacts with a support, obstacle, another jaw, or any noneligible
        // body are not authorized grasp contacts. Do not tighten into them.
        for (key, force) in observations {
            let Some(encoded) = key.strip_prefix("body_contact:") else {
                continue;
            };
            let Ok(pair) = serde_json::from_str::<[String; 2]>(encoded) else {
                complete = false;
                continue;
            };
            if !force.is_finite() || *force < 0.0 {
                complete = false;
            }
            if *force > 0.0
                && pair
                    .iter()
                    .any(|b| contract.jaw_groups.iter().any(|g| g.contains(b)))
                && !pair.iter().any(|b| contract.objects.contains(b))
            {
                overload = true;
            }
        }
        let count = forces
            .values()
            .flatten()
            .filter(|f| f.iter().all(|v| *v >= contract.minimum_force_n))
            .count();
        let touched = forces
            .values()
            .flatten()
            .filter(|f| f.iter().any(|v| *v >= contract.minimum_force_n))
            .count();
        let unload = overload
            || count > 1
            || touched > 1
            || depth.is_some_and(|(p, l)| p >= l * policy.penetration_stop_fraction);
        let known = complete && depth.is_some();
        (known, unload, known && !unload && count == 1)
    }

    fn release_window(&self, action: &Action, policy: &ContactControl) -> ReleaseWindow {
        // Parallel axes start from the last commanded values, including any prior
        // unloading. Use exactly the rates used by regulated_controls.
        let mut steps = 0.0_f64;
        for (id, open) in &policy.opening_targets {
            let axis = self
                .axes
                .iter()
                .find(|a| a.axis_id == *id)
                .expect("axis validated");
            let rate = *action.rates.get(id).unwrap_or(&axis.max_rate);
            let increment = rate * policy.unload_rate_fraction * self.timestep;
            let travel = (open - self.controls[id]).abs();
            if travel > 0.0 {
                steps = steps.max((travel / increment).ceil());
            }
        }
        // Allow one rounding step, even when already open. Cap at the runtime's
        // 30 s interactive horizon and bound work for tiny model timesteps.
        let cap = (30.0 / self.timestep).floor().min(100_000.0);
        ReleaseWindow {
            limit: (steps + 1.0).min(cap) as u64,
            accepted: 0,
        }
    }

    // A regulated closure uses bounded position-servo increments and measured
    // forces. Both hosts execute this same policy through the Physics boundary.
    fn regulated_controls(&mut self) {
        let (action, targets) = &self.actions[self.current];
        let policy = action
            .completion
            .contact_control
            .as_ref()
            .expect("policy checked");
        let contract = action
            .completion
            .bilateral
            .as_ref()
            .expect("contract validated");
        let (complete, unload, bilateral) = self.regulated_contact_state(contract, policy);
        // Unload toward the declared opening control, never beyond that side.
        // No guessed mapping of a jaw to a particular actuator is required.
        for (id, target) in targets {
            let start = policy.opening_targets[id];
            let current = self.controls[id];
            let axis = self
                .axes
                .iter()
                .find(|a| a.axis_id == *id)
                .expect("axis validated");
            let rate = *action.rates.get(id).unwrap_or(&axis.max_rate);
            let closing_direction = (*target - start).signum();
            let beyond_target = (current - *target) * closing_direction > 0.0;
            let opening = self.release.is_some() || unload || beyond_target || !complete;
            let (goal, fraction) = if opening {
                (start, policy.unload_rate_fraction)
            } else if bilateral
                && policy.hold.as_ref().is_none_or(|h| {
                    contract
                        .forces(&self.feedback)
                        .values()
                        .flatten()
                        .any(|f| f.iter().all(|v| *v >= h.minimum_hold_force_n))
                })
            {
                (current, 0.0)
            } else {
                (*target, policy.approach_rate_fraction)
            };
            let delta = rate * fraction * self.timestep;
            let next = if self.release.is_some() && (goal - current).abs() <= delta {
                goal
            } else {
                current + (goal - current).clamp(-delta, delta)
            };
            self.controls
                .insert(id.clone(), next.clamp(axis.minimum, axis.maximum));
        }
    }

    // Only a final action timeout may spend the single recovery attempt.
    // Preserve the running physics world, original targets and all completion gates.
    fn try_clearance(&mut self) -> bool {
        if self.current + 1 != self.actions.len()
            || self.clearances.is_empty()
            || self.recovery.is_some()
        {
            return false;
        }
        let (action, targets) = &self.actions[self.current];
        let c = &action.completion;
        let f = &self.feedback;
        let stalled = targets
            .iter()
            .any(|(id, goal)| (f.positions[id] - goal).abs() > c.tolerance);
        let best = self
            .clearances
            .iter()
            .filter_map(|(body, option)| {
                let mut pair = [body, &option.obstacle];
                pair.sort();
                let key = format!("body_contact:{}", serde_json::to_string(&pair).ok()?);
                if observed(f, "contact_pairs_complete") != Some(1.)
                    || observed(f, "body_contact_pairs_complete") != Some(1.)
                {
                    return None;
                }
                let force = observed(f, &key)?;
                let axis = self.axes.iter().find(|a| a.axis_id == option.axis)?;
                let rate = action.rates.get(&option.axis).unwrap_or(&axis.max_rate);
                let seconds = (self.controls[&option.axis] - option.target).abs() / rate;
                if !stalled
                    || self.elapsed < self.duration
                    || force <= 0.
                    || seconds + c.dwell_s >= c.timeout_s
                    || (f.positions[&option.axis] - option.target).abs() <= c.tolerance
                    || seconds == 0.
                {
                    return None;
                }
                Some((seconds, option, force))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let (seconds, option, force) = match best {
            Some(choice) => choice,
            None => {
                self.recovery = Some(
                    json!({"decision":"escalate","reason":if stalled {"no_feasible_clearance"} else {"payload_unconfirmed"},"feedback":f}),
                );
                return false;
            }
        };
        self.recovery = Some(
            json!({"decision":"clear","axis":option.axis,"target":option.target,
            "obstacle":option.obstacle,"force_n":force,"command_s":seconds,"feedback":f}),
        );
        self.actions[self.current]
            .1
            .insert(option.axis.clone(), option.target);
        self.begin();
        true
    }

    // Reproject only at admission and receipt boundaries. Pipeline projects
    // contain exclusively physical jobs, so the clock alone cannot free a slot.
    fn admit_reserved(&mut self) -> Result<(), Error> {
        let Some(binding) = self.factory.as_ref().filter(|b| b.pipeline.is_some()) else {
            return Ok(());
        };
        let state = binding.snapshot("running", self.feedback.time_s, &self.receipts);
        let active = state["running"]
            .as_object()
            .ok_or_else(|| fail("Invalid pipeline reservations"))?;
        for id in active.keys() {
            let lane = self
                .lanes
                .get_mut(id)
                .ok_or_else(|| fail("Unknown transfer"))?;
            if lane.status != "pending" {
                continue;
            }
            let leg = lane
                .leg
                .as_mut()
                .ok_or_else(|| fail("Missing transfer contract"))?;
            leg.origin = leg.position(&self.feedback)?;
            leg.started = self.feedback.time_s;
            lane.controls.clone_from(&self.controls);
            lane.integrated_steps = self.integrated_steps;
            lane.feedback = self.feedback.clone();
            lane.status = "running".into();
            lane.begin();
        }
        Ok(())
    }

    // Both clocks and idle waits must publish a terminal fault before returning
    // the step error. Recoverable interactive timeouts finish normally in consume.
    fn fault_step(&mut self, error: &Error) {
        self.error = Some(error.to_string());
        self.status = "faulted".into();
        self.remainder = 0.0;
        self.bump_revision();
        self.finish_request("faulted", self.error.clone());
    }

    fn tick<P: Physics>(&mut self, physics: &mut P) -> Result<(), Error> {
        self.try_tick(physics).inspect_err(|e| self.fault_step(e))
    }

    fn try_tick<P: Physics>(&mut self, physics: &mut P) -> Result<(), Error> {
        if self
            .interactive
            .as_ref()
            .is_some_and(|s| s.program.is_some())
        {
            return self.tick_program(physics);
        }
        self.integrate_tick(physics)?;
        // Replay verifies each stored request separately. Both live clock
        // owners queue the next goal at the same measured boundary.
        if self.status == "waiting_for_action"
            && self
                .interactive
                .as_ref()
                .is_some_and(|s| s.batch.is_some() || s.sequence.is_some())
        {
            let remainder = self.remainder;
            self.continue_sequence()?;
            self.remainder = remainder;
        }
        Ok(())
    }

    fn integrate_tick<P: Physics>(&mut self, physics: &mut P) -> Result<(), Error> {
        if self.lanes.is_empty() {
            let fraction = self.command();
            self.sample(physics)?;
            let result = self.consume(fraction);
            if result.is_ok() {
                if let Some(s) = &mut self.interactive {
                    let tick = self.integrated_steps;
                    let boundary =
                        (self.status == "waiting_for_action").then_some(self.error.is_none());
                    if let Some(batch) = &mut s.batch {
                        batch.sample(
                            &self.feedback,
                            s.inventory.as_mut().expect("bound inventory"),
                            tick,
                            boundary,
                        )?;
                    }
                    if let Some(sequence) = &mut s.sequence {
                        sequence.sample(&self.feedback, tick, boundary)?;
                    }
                }
            }
            if let Some(factory) = self
                .interactive
                .as_mut()
                .and_then(|s| s.production.as_mut())
            {
                factory.step(result.is_ok() && self.status == "waiting_for_action")?;
            }
            return result;
        }
        if self.truck.as_ref().is_some_and(|truck| truck.active()) {
            self.sample(physics)?;
            let truck = self.truck.as_mut().unwrap();
            if truck.step(&self.feedback, &mut self.controls)? {
                // The departure gate and the inventory commit must agree.
                self.check_dock_receipts()?;
                let truck = self.truck.as_mut().unwrap();
                truck.commit(
                    self.factory.as_ref().unwrap(),
                    self.feedback.time_s,
                    &self.receipts,
                )?;
                self.status = "completed".into();
            }
            return Ok(());
        }
        let fractions = self.prepare_lanes();
        self.sample(physics)?;
        self.finish_lanes(fractions)
    }

    fn prepare_lanes(&mut self) -> Map {
        // Combine disjoint commands before the only physics step. All controllers
        // receive the same validated sample, even when their deadlines differ.
        let mut fractions = BTreeMap::new();
        for (job, lane) in &mut self.lanes {
            if lane.status != "running" {
                continue;
            }
            fractions.insert(job.clone(), lane.command());
            for axis in lane.actions[0].1.keys() {
                self.controls.insert(axis.clone(), lane.controls[axis]);
            }
        }
        fractions
    }

    fn finish_lanes(&mut self, fractions: Map) -> Result<(), Error> {
        // A slow or obstructed lane must not mask a load that left its bed.
        // The truck takes over retention checks only after the handoff.
        self.check_waiting_docks()?;
        let previous = self.current;
        for (job, fraction) in fractions {
            let lane = self.lanes.get_mut(&job).unwrap();
            lane.integrated_steps = self.integrated_steps;
            lane.feedback = self.feedback.clone();
            if let Err(error) = lane.consume(fraction) {
                lane.status = "faulted".into();
                lane.error = Some(error.to_string());
            }
            if lane.status == "completed" {
                let receipt = &mut lane.receipts[0];
                receipt["job"] = json!(job);
                if let Some(dock) = &lane.dock {
                    let binding = self.factory.as_ref().unwrap();
                    dock.stamp(binding, &job, receipt, &self.feedback, lane.satisfied)?;
                }
                if let Some(leg) = &lane.leg {
                    receipt["leg"] = json!({"start_s":leg.started, "origin_mm":leg.origin,
                        "displacement_mm":leg.travel, "peak_contact_n":leg.peak,
                        "support_n":observed(&lane.feedback,&leg.support)});
                }
                self.receipts.push(receipt.clone());
                self.current += 1;
            }
        }
        if self.current != previous {
            self.check_dock_receipts()?;
            self.admit_reserved()?;
        }
        if self.lanes.values().all(|l| l.status != "running") {
            if self.current != self.lanes.len() {
                return Err(fail("Unconfirmed transfers require reconciliation"));
            }
            if let Some(truck) = &mut self.truck {
                truck.begin(&self.feedback)?;
            } else {
                self.status = "completed".into();
            }
        }
        Ok(())
    }

    fn command(&mut self) -> f64 {
        self.elapsed += self.timestep;
        let (_, targets) = &self.actions[self.current];
        let fraction = if self.duration == 0.0 {
            1.0
        } else {
            (self.elapsed / self.duration).min(1.0)
        };
        let action = &self.actions[self.current].0;

        if let Some(policy) = &action.completion.contact_control {
            if self.elapsed >= action.completion.timeout_s && self.release.is_none() {
                self.release = Some(self.release_window(action, policy));
            }
            self.regulated_controls();
        } else {
            for (id, target) in targets {
                self.controls.insert(
                    id.clone(),
                    self.starts[id] + (target - self.starts[id]) * fraction,
                );
            }
        }
        fraction
    }
    fn consume(&mut self, fraction: f64) -> Result<(), Error> {
        let regulated = self.actions[self.current]
            .0
            .completion
            .contact_control
            .is_some();
        if let Some(window) = &mut self.release {
            window.accepted += 1;
        }
        let (action, targets) = &self.actions[self.current];
        let c = &action.completion;
        let candidate = c.bilateral.as_ref().and_then(|contract| {
            contract
                .forces(&self.feedback)
                .into_iter()
                .find_map(|(object, forces)| {
                    forces
                        .filter(|f| f.iter().all(|v| *v >= contract.minimum_force_n))
                        .map(|_| object)
                })
        });
        if candidate != self.contact_candidate {
            self.satisfied = None;
            self.contact_candidate = candidate.clone();
        }
        if let Some(policy) = &c.contact_control {
            let contract = c.bilateral.as_ref().expect("contract validated");
            let (known, unload, bilateral) = self.regulated_contact_state(contract, policy);
            // No native body identities are exposed through this control summary.
            // Counts and maxima are measured evidence, not a stability guarantee.
            let peak = contract
                .forces(&self.feedback)
                .values()
                .flatten()
                .flat_map(|f| f.iter().copied())
                .filter(|v| v.is_finite())
                .fold(0.0_f64, f64::max);
            let old = self.closure_summary.as_ref();
            let previous = old
                .and_then(|v| v["peak_sampled_jaw_force_n"].as_f64())
                .unwrap_or(0.0);
            let warning_steps = old.and_then(|v| v["unload_samples"].as_u64()).unwrap_or(0);
            let unknown_steps = old.and_then(|v| v["unknown_samples"].as_u64()).unwrap_or(0);
            self.closure_summary = Some(json!({
                "mode":"regulated_position_servo",
                "peak_sampled_jaw_force_n":previous.max(peak),
                "last_sample_telemetry_complete":known,
                "force_threshold_n":policy.maximum_force_n,
                "unload_samples":warning_steps+u64::from(unload),
                "unknown_samples":unknown_steps+u64::from(!known),
                "last_sample_bilateral":bilateral,
                "timeout_release":self.release.is_some(),
                "release_step_limit":self.release.map(|w| w.limit),
                "release_accepted_steps":self.release.map(|w| w.accepted),
                "opening_controls_applied":self.release.is_some()
                    && policy.opening_targets.iter().all(|(id,v)| self.controls[id] == *v),
                "stable_grasp_verified":false
            }));
        }
        let regulated_match = c.contact_control.as_ref().is_some_and(|policy| {
            let contract = c.bilateral.as_ref().expect("contract validated");
            self.regulated_contact_state(contract, policy).2
                && candidate.as_ref().is_some_and(|object| {
                    policy.hold.as_ref().is_none_or(|h| {
                        contract
                            .forces(&self.feedback)
                            .get(object)
                            .and_then(|f| *f)
                            .is_some_and(|f| f.iter().all(|v| *v >= h.minimum_hold_force_n))
                            && relative_mm(&self.feedback, object, &h.reference_body).is_some()
                            && relative_rotation(&self.feedback, object, &h.reference_body)
                                .is_some()
                    })
                })
        });
        let settled = match &mut self.leg {
            Some(leg) => leg.settled(&self.feedback)?,
            None => true,
        };
        let dock_ready = self
            .dock
            .as_mut()
            .is_none_or(|dock| dock.observe(&self.feedback));
        let matches = settled
            && dock_ready
            && (if regulated {
                regulated_match && self.release.is_none()
            } else {
                fraction >= 1.0
            })
            && (c.bilateral.is_none() || candidate.is_some())
            && (!c.positions
                || targets
                    .iter()
                    .all(|(id, v)| (self.feedback.positions[id] - v).abs() <= c.tolerance))
            && c.conditions.iter().all(|p| {
                // A later leg may return toward the initial position. Evaluate
                // displacement from admission, preserving raw engine readings.
                let value = match &self.leg {
                    Some(leg) if p.observation == leg.travel_key => Some(leg.travel),
                    _ => observed(&self.feedback, &p.observation),
                };
                value.is_some_and(|v| match p.operator.as_str() {
                    "gte" => v >= p.value,
                    "lte" => v <= p.value,
                    "gt" => v > p.value,
                    "lt" => v < p.value,
                    "eq" => v == p.value,
                    _ => false,
                })
            });
        if !matches {
            self.satisfied = None;
        } else {
            let since = *self.satisfied.get_or_insert(self.feedback.time_s);
            if self.feedback.time_s - since + 1e-9 >= c.dwell_s {
                if let (Some(policy), Some(object)) = (&c.contact_control, &self.contact_candidate)
                {
                    if let Some(hold) = &policy.hold {
                        if let (Some(baseline), Some(rotation)) = (
                            relative_mm(&self.feedback, object, &hold.reference_body),
                            relative_rotation(&self.feedback, object, &hold.reference_body),
                        ) {
                            self.held_grasp = Some(HeldGrasp {
                                action: action.clone(),
                                targets: targets.clone(),
                                object: object.clone(),
                                baseline_mm: baseline,
                                baseline_rotation: rotation,
                                missing_since: None,
                                lost: false,
                                report: json!({"status":"holding","relative_translation_mm":0.0,"relative_rotation_deg":0.0,"stable_grasp_verified":false}),
                            });
                        }
                    }
                }
                if self.cycle.is_some() {
                    self.next_stroke();
                    return Ok(());
                }
                self.receipts.push(json!({"action_id":action.action_id,"status":"completed","time_s":self.feedback.time_s,"positions":self.feedback.positions,"observations":self.feedback.observations,"dwell_s":self.feedback.time_s-since,"contact_object":self.contact_candidate}));
                self.current += 1;
                if self.current == self.actions.len() {
                    if self.interactive.is_some() {
                        self.status = "waiting_for_action".into();
                        self.finish_request("completed", None);
                    } else {
                        self.status = "completed".into();
                    }
                } else {
                    self.begin();
                }
                return Ok(());
            }
        }
        if self.elapsed >= c.timeout_s {
            if let Some(window) = self.release {
                let policy = c.contact_control.as_ref().expect("regulated release");
                if !policy
                    .opening_targets
                    .iter()
                    .all(|(id, v)| self.controls[id] == *v)
                {
                    if window.accepted >= window.limit {
                        return Err(fail(
                            "Regulated timeout release exceeded its travel budget; reset required",
                        ));
                    }
                    return Ok(());
                }
            }
            if self.interactive.is_some() {
                let message = "Action timed out without satisfying physical completion conditions";
                self.status = "waiting_for_action".into();
                self.error = Some(message.into());
                self.finish_request("timed_out", Some(message.into()));
                return Ok(());
            }
            if self.try_clearance() {
                return Ok(());
            }
            return Err(fail(
                "Action timed out without satisfying physical completion conditions",
            ));
        }
        Ok(())
    }
    // Capture only diagnostic measurements from the rejected sample. Never
    // replace the last validated feedback or allow a faulted engine to resume.
    fn record_fault(&mut self, code: &str, error: &Error, sample: Option<&Feedback>) {
        let session = self.interactive.as_ref();
        let mut diagnostic = json!({
            "version": 1,
            "code": code,
            "message": error.to_string(),
            "source": if sample.is_some() { "rejected_physics_sample" } else { "engine_step_error" },
            "feedback_valid": false,
            "epoch": session.map(|s| &s.epoch),
            "fault_revision": session.map(|s| s.revision.saturating_add(1)),
            "last_valid_revision": session.map(|s| s.revision),
            "request_id": session.and_then(|s| s.active.as_ref()),
            "action_id": if self.status == "running" {
                self.actions.get(self.current).map(|(a, _)| &a.action_id)
            } else { None },
            "last_valid_time_s": self.feedback.time_s,
            "sample_time_s": sample.map(|f| f.time_s).filter(|v| v.is_finite()),
        });
        if let Some(f) = sample {
            if code == "penetration_limit" {
                let limit = self.limits["penetration_mm"].as_f64();
                let measured = f
                    .observations
                    .get("max_penetration_mm")
                    .copied()
                    .filter(|v| v.is_finite());
                let mut pairs = Vec::new();
                for (key, depth) in &f.observations {
                    let Some(encoded) = key.strip_prefix("penetration_pair_mm:") else {
                        continue;
                    };
                    let Ok(pair) = serde_json::from_str::<[String; 2]>(encoded) else {
                        continue;
                    };
                    if !depth.is_finite() || !limit.is_some_and(|v| *depth > v) {
                        continue;
                    }
                    let force = f
                        .observations
                        .get(&format!("contact:{encoded}"))
                        .copied()
                        .filter(|v| {
                            v.is_finite()
                                && *v >= 0.0
                                && f.observations.get("contact_pairs_complete") == Some(&1.0)
                        });
                    pairs.push(
                        json!({"geometry_pair":pair,"penetration_mm":depth,"normal_force_n":force}),
                    );
                }
                pairs.sort_by(|a, b| {
                    b["penetration_mm"]
                        .as_f64()
                        .unwrap()
                        .total_cmp(&a["penetration_mm"].as_f64().unwrap())
                });
                let count = pairs.len();
                pairs.truncate(32);
                diagnostic["penetration"] = json!({"measured_max_mm":measured,"limit_mm":limit,
                    "violating_pairs":pairs,"known_violating_pair_count":count,
                    "pair_telemetry_complete": f.observations.get("penetration_pairs_complete")==Some(&1.0),
                    "normal_force_semantics":"aggregate_pair_normal_force_n",
                    "truncated":count>32});
            }
            if code == "joint_excursion_limit" {
                let mut violations = Vec::new();
                for (index, [position, lower, upper, factor]) in f.joints.iter().enumerate() {
                    let (key, unit) = if *factor == 0.001 {
                        ("joint_linear_mm", "mm")
                    } else {
                        ("joint_angular_degree", "degree")
                    };
                    let limit = self.limits[key].as_f64();
                    if ![position, lower, upper, factor]
                        .iter()
                        .all(|v| v.is_finite())
                        || *factor <= 0.0
                    {
                        violations
                            .push(json!({"limited_joint_index":index,"measurement_valid":false}));
                        continue;
                    }
                    let excursion = (lower - position).max(position - upper).max(0.0) / factor;
                    if limit.is_some_and(|v| excursion > v) {
                        violations.push(
                            json!({"limited_joint_index":index,"measurement_valid":true,"unit":unit,
                            "position":position/factor,"lower":lower/factor,"upper":upper/factor,
                            "excursion":excursion,"limit":limit}),
                        );
                    }
                }
                diagnostic["joint_violations"] = json!(violations);
            }
        }
        self.fault_diagnostic = Some(diagnostic);
    }

    /// Diagnostic-only rejected sample information; never authoritative state.
    pub fn fault_diagnostic(&self) -> Option<&Value> {
        self.fault_diagnostic.as_ref()
    }

    /// Report monitored holding state without exposing native object identities.
    pub fn grasp_hold_report(&self) -> Option<&Value> {
        if self.status == "faulted" || self.status == "cancelled" {
            return None;
        }
        self.held_grasp.as_ref().map(|h| &h.report)
    }

    fn maintain_grasp(&mut self, apply_controls: bool) {
        let Some(mut held) = self.held_grasp.take() else {
            return;
        };
        let policy = held
            .action
            .completion
            .contact_control
            .as_ref()
            .expect("hold policy");
        let hold = policy.hold.as_ref().expect("persistent hold");
        let contract = held
            .action
            .completion
            .bilateral
            .as_ref()
            .expect("bilateral");
        let (known, unload, _) = self.regulated_contact_state(contract, policy);
        let forces = contract.forces(&self.feedback);
        let pair = forces.get(&held.object).and_then(|f| *f);
        let relative = relative_mm(&self.feedback, &held.object, &hold.reference_body);
        let slip = relative.map(|p| {
            p.iter()
                .zip(held.baseline_mm)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt()
        });
        let rotation = relative_rotation(&self.feedback, &held.object, &hold.reference_body)
            .map(|r| rotation_delta_deg(held.baseline_rotation, r));
        let complete = known && relative.is_some() && rotation.is_some() && pair.is_some();
        let contact =
            complete && pair.is_some_and(|f| f.iter().all(|v| *v >= contract.minimum_force_n));
        let adequate =
            contact && pair.is_some_and(|f| f.iter().all(|v| *v >= hold.minimum_hold_force_n));
        if !contact {
            let since = *held.missing_since.get_or_insert(self.feedback.time_s);
            if self.feedback.time_s - since >= hold.loss_dwell_s {
                held.lost = true;
            }
        } else {
            held.missing_since = None;
        }
        if slip.is_some_and(|v| v >= hold.slip_loss_mm)
            || rotation.is_some_and(|v| v >= hold.slip_loss_deg)
        {
            held.lost = true;
        }
        let warning = slip.is_some_and(|v| v >= hold.slip_warning_mm)
            || rotation.is_some_and(|v| v >= hold.slip_warning_deg);
        let other_contact = forces.iter().any(|(object, f)| {
            object != &held.object
                && f.is_some_and(|f| f.iter().any(|v| *v >= contract.minimum_force_n))
        });
        if other_contact {
            held.lost = true;
        }
        let response = if unload || !complete || other_contact {
            "unload"
        } else if held.lost || !contact {
            "freeze"
        } else if !adequate || warning {
            "tighten"
        } else {
            "hold"
        };
        let mut response_counts = held.report["response_counts"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        if apply_controls {
            let count = response_counts
                .get(response)
                .and_then(Value::as_u64)
                .unwrap_or(0);
            response_counts.insert(response.into(), json!(count + 1));
        }
        let peak = |key: &str, value: Option<f64>| match (held.report[key].as_f64(), value) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        let peak_translation = peak("peak_translation_mm", slip);
        let peak_rotation = peak("peak_rotation_deg", rotation);
        let peak_force = peak("peak_jaw_force_n", pair.map(|f| f[0].max(f[1])));
        let peak_depth = peak(
            "peak_penetration_mm",
            self.feedback
                .observations
                .get("max_penetration_mm")
                .copied(),
        );
        let sample_count =
            held.report["sample_count"].as_u64().unwrap_or(0) + u64::from(!apply_controls);
        let applied_response = if apply_controls {
            json!(response)
        } else {
            held.report["applied_response"].clone()
        };
        for (id, target) in &held.targets {
            if !apply_controls {
                break;
            }
            let current = self.controls[id];
            let opening = policy.opening_targets[id];
            let axis = self
                .axes
                .iter()
                .find(|a| &a.axis_id == id)
                .expect("axis validated");
            let rate = *held.action.rates.get(id).unwrap_or(&axis.max_rate);
            let (goal, fraction) = if unload || !complete || other_contact {
                (opening, policy.unload_rate_fraction)
            } else if held.lost || !contact {
                (current, 0.0)
            } else if !adequate || warning {
                (*target, policy.approach_rate_fraction)
            } else {
                (current, 0.0)
            };
            let delta = rate * fraction * self.timestep;
            self.controls.insert(
                id.clone(),
                (current + (goal - current).clamp(-delta, delta)).clamp(axis.minimum, axis.maximum),
            );
        }
        held.report = json!({
            "status":if held.lost {"grasp_lost"} else if !complete {"telemetry_unknown"} else if unload {"unloading"} else if !contact {"contact_interrupted"} else if warning {"slip_warning"} else if !adequate {"correcting_force"} else {"holding"},
            "time_s":self.feedback.time_s,
            "relative_translation_mm":slip,
            "relative_rotation_deg":rotation,
            "jaw_forces_n":if complete {pair} else {None},
            "minimum_hold_force_n":hold.minimum_hold_force_n,
            "loss_latched":held.lost,
            "applied_response":applied_response,
            "response_counts":response_counts,
            "sample_count":sample_count,
            "peak_translation_mm":peak_translation,
            "peak_rotation_deg":peak_rotation,
            "peak_jaw_force_n":peak_force,
            "peak_penetration_mm":peak_depth,
            "stable_grasp_verified":false
        });
        self.held_grasp = Some(held);
    }

    fn sample<P: Physics>(&mut self, physics: &mut P) -> Result<(), Error> {
        self.maintain_grasp(true);
        let feedback = match physics.step(&self.controls) {
            Ok(feedback) => feedback,
            Err(error) => {
                self.record_fault("engine_step_error", &error, None);
                return Err(error);
            }
        };
        physics.recycle(self.accept_sample(feedback)?);
        Ok(())
    }

    fn accept_sample(&mut self, feedback: Feedback) -> Result<Feedback, Error> {
        let validation = self.validate_feedback(&feedback);
        // Diagnostic measurements only; rejected samples never become authoritative state.
        if self.status == "running" {
            if let Some(contract) = self
                .actions
                .get(self.current)
                .and_then(|(a, _)| a.completion.bilateral.as_ref())
            {
                let forces = contract.forces(&feedback);
                let jaw = forces
                    .values()
                    .flatten()
                    .flatten()
                    .copied()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .fold(0.0_f64, f64::max);
                let mut nonjaw = BTreeMap::<String, f64>::new();
                for (key, force) in &feedback.observations {
                    if !force.is_finite() || *force < 0.0 {
                        continue;
                    }
                    if let Some(pair) = key
                        .strip_prefix("body_contact:")
                        .and_then(|v| serde_json::from_str::<[String; 2]>(v).ok())
                    {
                        if !pair
                            .iter()
                            .any(|b| contract.jaw_groups.iter().any(|g| g.contains(b)))
                        {
                            for object in pair.iter().filter(|b| contract.objects.contains(b)) {
                                *nonjaw.entry(object.clone()).or_default() += force;
                            }
                        }
                    }
                }
                let old = self.closure_measurements.as_ref();
                let peak = |key: &str, value: f64| {
                    old.and_then(|v| v[key].as_f64()).unwrap_or(0.0).max(value)
                };
                self.closure_measurements = Some(json!({
                    "peak_sampled_jaw_force_n":peak("peak_sampled_jaw_force_n",jaw),
                    "peak_sampled_object_nonjaw_force_n":peak("peak_sampled_object_nonjaw_force_n",nonjaw.values().copied().fold(0.0_f64,f64::max)),
                    "peak_sampled_penetration_mm":peak("peak_sampled_penetration_mm",feedback.observations.get("max_penetration_mm").copied().filter(|v|v.is_finite()).unwrap_or(0.0)),
                    "sample_count":old.and_then(|v|v["sample_count"].as_u64()).unwrap_or(0)+1,
                    "includes_rejected_sample":validation.is_err(),
                    "force_telemetry_complete":feedback.observations.get("body_contact_pairs_complete")==Some(&1.0)
                        && forces.values().all(|f|f.is_some()),
                    "not_authoritative_state":true
                }));
            }
        }
        if let Err(error) = validation {
            let code = match error.message.as_str() {
                "Physical penetration limit exceeded" => "penetration_limit",
                "Native joint excursion limit exceeded" => "joint_excursion_limit",
                "Incomplete or nonfinite physics feedback" => "invalid_feedback",
                msg if msg.starts_with("Motion axis ") => "axis_envelope",
                msg if msg.starts_with("Motion projection ") => "projection_envelope",
                _ => "engine_or_validation_fault",
            };
            self.record_fault(code, &error, Some(&feedback));
            return Err(error);
        }
        let delta = feedback.time_s - self.feedback.time_s;
        if delta <= 0. || (delta - self.timestep).abs() > 1e-7_f64.min(self.timestep * 0.01) {
            let error = fail("Physics clock did not advance exactly one step");
            self.record_fault("physics_clock", &error, Some(&feedback));
            return Err(error);
        }
        // Commit the clock and feedback together. Trial executions advance
        // only their own copy until the host accepts the candidate.
        self.integrated_steps = self
            .integrated_steps
            .checked_add(1)
            .ok_or_else(|| fail("Physics step counter exhausted"))?;
        let previous = std::mem::replace(&mut self.feedback, feedback);
        // Refresh evidence from the accepted sample without applying a second control step.
        self.maintain_grasp(false);
        if let Some(transfer) = self.interactive.as_mut().and_then(|s| s.transfer.as_mut()) {
            transfer.sample(&self.feedback);
        }
        self.bump_revision();
        Ok(previous)
    }
    /// Maximum requested and simulated duration of one idle wait.
    pub const WAIT_MAX_SECONDS: f64 = 2.0;
    /// Bound work per public wait, including unusually small model timesteps.
    pub const WAIT_MAX_TICKS: u64 = 100_000;

    /// Round a positive duration up to a model tick, without exceeding the
    /// two-second simulated ceiling. Use the represented tick duration to
    /// avoid rounding an exact multiple up because of division noise.
    pub fn wait_duration_ticks(&self, seconds: f64) -> Result<u64, Error> {
        if !seconds.is_finite() || seconds <= 0.0 || seconds > Self::WAIT_MAX_SECONDS {
            return Err(fail("Wait requires 0 < seconds <= 2"));
        }
        let whole = (seconds / self.timestep).floor();
        let mut ticks = if whole * self.timestep >= seconds {
            whole
        } else {
            whole + 1.0
        };
        if ticks * self.timestep > Self::WAIT_MAX_SECONDS {
            ticks -= 1.0;
        }
        if !(1.0..=Self::WAIT_MAX_TICKS as f64).contains(&ticks) {
            return Err(fail("Wait exceeds the physics step budget"));
        }
        Ok(ticks as u64)
    }

    /// Hold current controls for a duration converted once by the Rust scheduler.
    pub fn wait<P: Physics>(&mut self, seconds: f64, physics: &mut P) -> Result<(), Error> {
        let ticks = self.wait_duration_ticks(seconds)?;
        self.wait_ticks(ticks, physics)
    }

    /// Hold for an exact number of ticks; never convert ticks back to seconds.
    pub fn wait_ticks<P: Physics>(&mut self, ticks: u64, physics: &mut P) -> Result<(), Error> {
        self.wait_tick_samples(ticks, 0, physics, |_| ())?;
        Ok(())
    }

    /// Observe a duration wait at nominal 20 ms intervals, including its end.
    /// Samples are read-only results, not additional waits. If there are fewer
    /// ticks than requested samples, emit one observation per integrated tick.
    /// Returning observation results as data also prevents a projection error
    /// from interrupting the physical schedule.
    pub fn wait_recorded<P: Physics, T>(
        &mut self,
        seconds: f64,
        physics: &mut P,
        observe: impl FnMut(&Self) -> T,
    ) -> Result<Vec<T>, Error> {
        let ticks = self.wait_duration_ticks(seconds)?;
        // Compare against the nominal sample duration represented as n / 50.
        let whole = (seconds * 50.0).floor();
        let samples = if whole / 50.0 >= seconds {
            whole
        } else {
            whole + 1.0
        };
        self.wait_tick_samples(ticks, samples as u64, physics, observe)
    }

    fn wait_tick_samples<P: Physics, T>(
        &mut self,
        ticks: u64,
        samples: u64,
        physics: &mut P,
        mut observe: impl FnMut(&Self) -> T,
    ) -> Result<Vec<T>, Error> {
        if self.status != "waiting_for_action"
            || self
                .interactive
                .as_ref()
                .is_some_and(|s| s.program.is_some() || s.sequence.is_some())
            || !(1..=Self::WAIT_MAX_TICKS).contains(&ticks)
            || ticks as f64 * self.timestep > Self::WAIT_MAX_SECONDS
        {
            return Err(fail(
                "Wait requires an idle runtime and 1 tick to 2 seconds",
            ));
        }
        let samples = samples.min(ticks);
        let mut recorded = Vec::with_capacity(samples as usize);
        for step in 1..=ticks {
            self.sample(physics)
                .and_then(|()| {
                    if let Some(factory) = self
                        .interactive
                        .as_mut()
                        .and_then(|s| s.production.as_mut())
                    {
                        factory.step(false)?;
                    }
                    Ok(())
                })
                .inspect_err(|e| self.fault_step(e))?;
            // ceil(i * ticks / samples), expressed entirely in integers.
            // The final sample is always exactly the final integrated step.
            if samples != 0 && step * samples >= (recorded.len() as u64 + 1) * ticks {
                recorded.push(observe(self));
            }
        }
        Ok(recorded)
    }
    /// Return diagnostic evidence with geometry identities limited to the trusted scope.
    /// Unscoped joint indices and measurements are withheld from interactive callers.
    pub fn scoped_fault_diagnostic(
        &self,
        geoms: &std::collections::BTreeSet<String>,
    ) -> Option<Value> {
        let mut diagnostic = self.fault_diagnostic()?.clone();
        if let Some(penetration) = diagnostic.get_mut("penetration") {
            if let Some(pairs) = penetration["violating_pairs"].as_array_mut() {
                let before = pairs.len();
                pairs.retain(|pair| {
                    pair["geometry_pair"].as_array().is_some_and(|names| {
                        names
                            .iter()
                            .all(|name| name.as_str().is_some_and(|g| geoms.contains(g)))
                    })
                });
                let withheld = before - pairs.len();
                penetration["withheld_pair_count"] = json!(withheld);
            }
        }
        if let Some(object) = diagnostic.as_object_mut() {
            if object.remove("joint_violations").is_some() {
                object.insert("joint_details_withheld".into(), json!(true));
            }
        }
        Some(diagnostic)
    }

    /// Shared native/WASM identity projection from compiled geometry metadata.
    /// A visible geometry does not imply authorization to identify its body.
    pub fn scoped_fault_diagnostic_with_bodies(
        &self,
        geoms: &std::collections::BTreeSet<String>,
        bodies: &BTreeMap<String, String>,
        geometry_bodies: &BTreeMap<String, String>,
    ) -> Option<Value> {
        let mut diagnostic = self.scoped_fault_diagnostic(geoms)?;
        if let Some(pairs) = diagnostic
            .get_mut("penetration")
            .and_then(|p| p["violating_pairs"].as_array_mut())
        {
            for pair in pairs {
                let names: [String; 2] =
                    serde_json::from_value(pair["geometry_pair"].clone()).ok()?;
                let scoped: Vec<Option<String>> = names
                    .iter()
                    .map(|name| {
                        let native = geometry_bodies.get(name)?;
                        bodies
                            .iter()
                            .find_map(|(id, body)| (body == native).then(|| id.clone()))
                    })
                    .collect();
                pair["scoped_body_pair"] = json!(scoped);
            }
        }
        Some(diagnostic)
    }

    /// Last validated feedback, unavailable after a terminal fault because the engine may have advanced.
    pub fn observation_feedback(&self) -> Result<&Feedback, Error> {
        if self.status == "faulted" {
            return Err(fail("Current physics feedback unavailable after fault"));
        }
        Ok(&self.feedback)
    }
    fn recovery_report(&self, status: &str) -> Value {
        let Some(mut report) = self.recovery.clone() else {
            return Value::Null;
        };
        report["outcome"] = json!(match status {
            "completed" => "verified",
            "faulted" | "cancelled" => "escalated",
            _ => "pending",
        });
        report
    }

    /// Immutable execution report. Display code cannot advance or mutate it.
    pub fn snapshot(&self) -> Value {
        let mut report = json!({"tick":self.integrated_steps,"status":self.status,"action_index":self.current,"action_count":self.actions.len(),"feedback":self.feedback,"receipts":self.receipts,"error":self.error});
        if self.recovery.is_some() {
            report["recovery"] = self.recovery_report(&self.status);
        }
        for (id, lane) in &self.lanes {
            let status = if lane.status == "running" {
                &self.status
            } else {
                &lane.status
            };
            report["machines"][id] = json!({"status":status,"error":lane.error,"recovery":lane.recovery_report(status),"time_s":lane.feedback.time_s});
        }
        if let Some(binding) = &self.factory {
            if let Err(error) = self.check_dock_receipts() {
                report["status"] = json!("faulted");
                report["error"] = json!(error.to_string());
                report["factory"] = json!({"status":"reconciliation_required","error":error});
                return report;
            }
            report["factory"] = if let Some(truck) = &self.truck {
                report["truck_dispatch"] = truck.report(&self.status, &self.feedback);
                truck
                    .snapshot(binding, &self.status, self.feedback.time_s, &self.receipts)
                    .unwrap_or_else(|error| json!({"status":"faulted","error":error.to_string()}))
            } else {
                binding.snapshot(&self.status, self.feedback.time_s, &self.receipts)
            };
        }
        if let Some(evidence) = self.dock_evidence(&report["factory"]) {
            report["transfer_evidence"] = evidence;
        }
        if let Some(held) = self.grasp_hold_report() {
            report["grasp_hold"] = held.clone();
        }
        if let Some(diagnostic) = &self.fault_diagnostic {
            report["fault_diagnostic"] = diagnostic.clone();
        }
        if let Some(session) = &self.interactive {
            if let Some(factory) = &session.production {
                report["factory"] = factory.snapshot();
            }
            if let Some(stock) = &session.stock {
                report["stock"] = stock.snapshot();
            }
            if let Some(target) = &session.target {
                report["target"] = target.clone();
            }
            let mut requests: Vec<_> = session.requests.values().collect();
            if !session.lineage.is_empty() {
                report["lineage"] = json!(session.lineage);
                // Branch IDs do not sort chronologically. Pair measured action
                // completions with the original dispatch, including inherited work.
                requests.sort_by_key(|(request, _)| request.expected_revision);
                let completed = requests.iter().filter(|(_, r)| r["status"] == "completed");
                for (i, (_, r)) in completed.enumerate() {
                    report["receipts"][i]["request_id"] = r["request_id"].clone();
                    report["receipts"][i]["run_id"] = r["target"]["run_id"].clone();
                }
            }
            if session.batch.is_some() || session.sequence.is_some() {
                requests.sort_by_key(|(r, _)| r.expected_revision);
                report["inventory"] = json!(session.inventory_snapshot());
            }
            if let Some(program) = &session.program {
                report["program"] = program.snapshot();
            }
            report["epoch"] = json!(session.epoch);
            report["runtime_revision"] = json!(session.revision);
            report["requests"] = json!(requests
                .iter()
                .map(|(_, receipt)| receipt)
                .collect::<Vec<_>>());
            report["feedback_valid"] = json!(self.status != "faulted");
        }
        report
    }
}
