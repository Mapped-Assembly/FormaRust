//! Portable guided generation. Hosts persist the turn before issuing an inference
//! request. Only pure inference may be retried here, never commands or writes.
mod assembly;
pub mod cad;
mod decomposition;
mod mechanical;
mod refinement;
pub mod registry;
pub mod studio;
mod workflow;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn hash(value: &impl Serialize) -> String {
    format!("{:x}", Sha256::digest(serde_json::to_vec(value).unwrap()))
}

/// One local inference outcome. Invalid JSON is repairable on the same action.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Parsed, untrusted model answer.
    Answer(Value),
    /// The model did not return a complete JSON object.
    Malformed,
    /// An attempt spent its budget but did not return a usable reply.
    Unavailable,
    /// The process exited after reservation and before recording the outcome.
    Interrupted,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Attempt {
    action_id: String,
    submission_id: String,
    model: String,
    outcome: Option<Outcome>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    profile: String,
    run_id: String,
    brief: String,
    max_attempts: usize,
    attempts: Vec<Attempt>,
}

/// An append-only sequence of attempts. Cursor, accepted work, findings and
/// results are derived from the journal, never trusted from a display snapshot.
#[derive(Debug)]
pub struct Run {
    workflow: Option<workflow::Workflow>,
    journal: Journal,
    accepted: Vec<Value>,
    spent: usize,
    findings: Vec<String>,
}

impl Run {
    /// Start registry-driven selection. Every task has a separate attempt limit.
    pub fn new(id: &str, brief: &str, limit: usize) -> Result<Self, String> {
        Self::registered(id, brief, limit, "guided-v4")
    }

    /// Preserve the v3 planning-only contract for callers that want no proposals.
    pub fn plan_only(id: &str, brief: &str, limit: usize) -> Result<Self, String> {
        Self::registered(id, brief, limit, "guided-v3")
    }

    fn registered(id: &str, brief: &str, limit: usize, profile: &str) -> Result<Self, String> {
        let mut run = Self::legacy(id, brief, limit)?;
        let refine = profile == "guided-v4";
        let decompose = profile == "guided-v3"
            || (refine
                && !brief
                    .lines()
                    .any(|line| line.trim().starts_with("Component ")));
        run.workflow = Some(workflow::Workflow::new(id, brief, decompose, refine)?);
        run.journal.profile = hash(&(profile, registry::Registry::native().digest()));
        Ok(run)
    }

    /// Reproduce earlier single-part checkpoints without changing their recorded contract.
    pub fn legacy(id: &str, brief: &str, limit: usize) -> Result<Self, String> {
        if id.trim().is_empty() || brief.trim().is_empty() || !(1..=12).contains(&limit) {
            return Err("Expected run ID, nonempty brief and 1–12 attempts per action".into());
        }
        Ok(Self {
            workflow: None,
            journal: Journal {
                profile: hash(&("mechanical-v1", mechanical::actions())),
                run_id: id.into(),
                brief: brief.into(),
                max_attempts: limit,
                attempts: vec![],
            },
            accepted: vec![],
            spent: 0,
            findings: vec![],
        })
    }

    /// Restore and validate the recorded actions without invoking the LLM.
    pub fn restore(turn: &Value) -> Result<Self, String> {
        let c = &turn["continuation"];
        let j: Journal = serde_json::from_value(c["state"].clone()).map_err(|e| e.to_string())?;
        if c["sha256"] != hash(&j) {
            return Err("Damaged continuation".into());
        }
        let mut run = Self::legacy(&j.run_id, &j.brief, j.max_attempts)?;
        if j.profile != run.journal.profile {
            let profile = ["guided-v2", "guided-v3", "guided-v4"]
                .into_iter()
                .find(|profile| {
                    hash(&(profile, registry::Registry::native().digest())) == j.profile
                })
                .ok_or("Incompatible guided profile")?;
            run = Self::registered(&j.run_id, &j.brief, j.max_attempts, profile)?;
        }
        run.replay(j)
    }

    /// Fork a verified v3 concept, keeping all accepted work and used attempts.
    pub fn refine_concept(turn: &Value) -> Result<Self, String> {
        let old = Self::restore(turn)?;
        if old.journal.profile != hash(&("guided-v3", registry::Registry::native().digest()))
            || !old.completed()
            || old.turn()["decomposition"].is_null()
        {
            return Err("Expected a completed v3 mechanical concept".into());
        }
        let j = old.journal;
        let run = Self::new(&j.run_id, &j.brief, j.max_attempts)?.replay(j)?;
        if run.completed() {
            return Err("No refinable components in this checkpoint".into());
        }
        Ok(run)
    }

    fn replay(mut self, j: Journal) -> Result<Self, String> {
        let run = &mut self;
        for a in j.attempts {
            let id = run.begin(&a.model)?;
            if a.submission_id != id || a.action_id != run.action_id() {
                return Err("Inconsistent attempt history".into());
            }
            if let Some(outcome) = a.outcome {
                run.finish(&id, outcome)?;
            }
        }
        Ok(self)
    }

    fn action_id(&self) -> String {
        if let Some(flow) = &self.workflow {
            return flow.pending().unwrap()["action_id"]
                .as_str()
                .unwrap()
                .to_owned();
        }
        hash(&(
            &self.journal.run_id,
            &self.journal.profile,
            &self.journal.brief,
            &self.accepted,
        ))
    }

    fn unsupported(&self) -> bool {
        self.accepted
            .first()
            .is_some_and(|v| v["domain"] == "unsupported")
    }

    // Missing dimensions cannot be repaired by asking the model to guess.
    fn missing_envelope(&self) -> bool {
        self.accepted.len() == 1
            && mechanical::dimensions(&self.journal.brief.to_lowercase()).is_none()
    }

    /// Whether this run has a final result, including unsupported requests.
    pub fn completed(&self) -> bool {
        if let Some(flow) = &self.workflow {
            return flow.pending().is_none();
        }
        self.unsupported() || self.missing_envelope() || self.accepted.len() == 3
    }

    /// Return the reservation that has no durable outcome yet.
    pub fn inflight(&self) -> Option<&str> {
        self.journal
            .attempts
            .last()
            .filter(|a| a.outcome.is_none())
            .map(|a| a.submission_id.as_str())
    }

    fn key(&self) -> String {
        format!("{}:{}", self.action_id(), self.journal.attempts.len())
    }

    /// Reserve and debit an attempt. Persist the turn before external I/O.
    pub fn begin(&mut self, model: &str) -> Result<String, String> {
        if self.completed() || self.inflight().is_some() || model.trim().is_empty() {
            return Err("No action available for dispatch".into());
        }
        if self.spent >= self.journal.max_attempts {
            return Err("Attempt budget exhausted".into());
        }
        let id = self.key();
        self.journal.attempts.push(Attempt {
            action_id: self.action_id(),
            submission_id: id.clone(),
            model: model.into(),
            outcome: None,
        });
        self.spent += 1;
        Ok(id)
    }

    /// Resolve only the reserved attempt. Identical redelivery is a no-op.
    pub fn finish(&mut self, id: &str, outcome: Outcome) -> Result<(), String> {
        let a = self
            .journal
            .attempts
            .iter_mut()
            .find(|a| a.submission_id == id)
            .ok_or("Unknown submission")?;
        if let Some(previous) = &a.outcome {
            return if previous == &outcome {
                Ok(())
            } else {
                Err("Conflicting or stale answer".into())
            };
        }
        match &outcome {
            Outcome::Answer(value) => {
                let validated = if let Some(flow) = &mut self.workflow {
                    flow.accept(value)
                } else {
                    mechanical::validate(self.accepted.len(), value, &self.journal.brief)
                };
                match validated {
                    Ok(()) => {
                        self.accepted.push(value.clone());
                        self.spent = 0;
                        self.findings.clear();
                    }
                    Err(message) => self.findings.push(message),
                }
            }
            Outcome::Malformed => self
                .findings
                .push("Return a complete JSON object matching the response schema".into()),
            Outcome::Interrupted => self.findings.push("Previous inference interrupted".into()),
            Outcome::Unavailable => self
                .findings
                .push("Local inference unavailable or timed out".into()),
        }
        a.outcome = Some(outcome);
        Ok(())
    }

    /// Apply an offline answer to the exact action and revision shown to the user.
    pub fn submit(&mut self, submission: &Value) -> Result<(), String> {
        let id = submission["submission_id"]
            .as_str()
            .ok_or("Missing submission ID")?;
        let answer = Outcome::Answer(
            submission
                .get("response")
                .ok_or("Missing response")?
                .clone(),
        );
        let rev = submission["expected_revision"]
            .as_u64()
            .ok_or("Missing revision")?;
        let action = submission["action_id"].as_str().ok_or("Missing action")?;
        if id != format!("{action}:{rev}") {
            return Err("Inconsistent submission".into());
        }
        if self
            .journal
            .attempts
            .iter()
            .any(|a| a.submission_id == id && a.outcome.is_some())
        {
            return self.finish(id, answer);
        }
        if self.completed() || id != self.key() {
            return Err("Stale action or revision".into());
        }
        self.begin("manual")?;
        self.finish(id, answer)
    }

    /// Transport failures count toward the budget but are not design feedback.
    /// Keep a valid prompt unchanged across a temporary connection failure.
    pub fn model_feedback(&self) -> Vec<&str> {
        self.journal
            .attempts
            .iter()
            .rev()
            .skip(usize::from(self.inflight().is_some()))
            .zip(self.findings.iter().rev())
            .filter_map(|(attempt, finding)| match attempt.outcome {
                Some(Outcome::Answer(_) | Outcome::Malformed) => Some(finding.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Serialize a resumable turn with derived instructions and validation status.
    pub fn turn(&self) -> Value {
        let j = &self.journal;
        let revision = j.attempts.len();
        let remaining = j.max_attempts - self.spent;
        let mut turn = json!({"format":"forma.generation-turn","schema_version":"rust-mechanical-v1",
            "run_id":j.run_id,"revision":revision,"continuation":{"state":j,"sha256":hash(j)},
            "accepted":self.accepted,"next_action":null,"submission_template":null,"result":null,
            "remaining_attempts":remaining,"status":"completed"});
        if let Some(flow) = &self.workflow {
            flow.describe(&mut turn);
        }
        if !self.completed() {
            let action = self.action_id();
            let mut next = if let Some(flow) = &self.workflow {
                flow.pending().unwrap().clone()
            } else {
                let (kind, instructions, schema) = &mechanical::actions()[self.accepted.len()];
                json!({"action_id":action,"kind":kind,"instructions":instructions,"inputs":{"brief":j.brief,"accepted":self.accepted},"response_schema":schema,"can_defer":false})
            };
            next["findings"] = json!(self.findings);
            turn["next_action"] = next;
            turn["status"] = json!(if self.inflight().is_some() {
                "in_flight"
            } else if remaining == 0 {
                "exhausted"
            } else {
                "awaiting_agent"
            });
            if turn["status"] == "awaiting_agent" {
                turn["submission_template"] = json!({"action_id":action,"expected_revision":revision,
                    "submission_id":self.key(),"response":{}});
            }
        } else if self.workflow.is_some() {
            return turn;
        } else if self.unsupported() {
            turn["result"] = json!({"status":"partial","unresolved":[self.accepted[0]["reason"]]});
        } else if self.missing_envelope() {
            turn["result"] = json!({"status":"partial","unresolved":["Provide explicit width, height and thickness in mm for this mechanical profile."]});
        } else if self.completed() {
            let mut artifact = self.accepted[2].clone();
            artifact["domain"] = json!("mechanical");
            artifact["artifact_id"] = json!(format!("{}.mechanical", j.run_id));
            artifact["revision"] = json!(1);
            artifact["schema_version"] = json!("1.0");
            turn["result"] = json!({"status":"partial","artifact":artifact,"sha256":hash(&artifact),
                "validation":{"positive_dimensions":true,"component_reference":true},
                "evaluation":"unsupported","unresolved":["Concept only. Brief compliance, strength and manufacturability require independent verification."]});
        }
        turn
    }
}
