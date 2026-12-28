//! One data-only job contract for native and browser hosts.
//! Keep compatibility and lineage checks here, outside the HTML and CLI adapters.
use crate::{
    execution::DwellCheckpoint,
    guided::{registry::Registry, Run},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Each revision contains one state and only the hashes of preceding states.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    format: String,
    version: u32,
    job_id: String,
    revision: usize,
    ancestors: Vec<String>,
    forked_from: Option<String>,
    registry_sha256: String,
    guided: Option<Value>,
    simulation: DwellCheckpoint,
}

pub(crate) fn credential_key(key: &str) -> bool {
    let normalized = key.to_ascii_lowercase().replace(['_', '-', '.', ' '], "");
    matches!(
        normalized.as_str(),
        "credential"
            | "credentials"
            | "authorization"
            | "proxyauthorization"
            | "secret"
            | "token"
            | "bearer"
            | "cookie"
            | "setcookie"
            | "passphrase"
            | "password"
            | "auth"
            | "idtoken"
            | "sessionkey"
            | "accesskey"
            | "secretaccesskey"
    ) || [
        "apikey",
        "accesstoken",
        "refreshtoken",
        "authtoken",
        "bearertoken",
        "sessiontoken",
        "clientsecret",
        "apisecret",
        "privatekey",
        "password",
    ]
    .iter()
    .any(|suffix| normalized.ends_with(suffix))
}

fn sensitive(v: &Value) -> bool {
    match v {
        Value::Object(fields) => fields.iter().any(|(k, v)| {
            credential_key(k)
                || matches!(
                    k.to_ascii_lowercase().replace(['_', '-'], "").as_str(),
                    "reasoningcontent" | "reasoning" | "chainofthought" | "privatereasoning"
                )
                || sensitive(v)
        }),
        Value::Array(items) => items.iter().any(sensitive),
        _ => false,
    }
}

fn verify_turn(turn: &Value) -> Result<(), String> {
    if sensitive(turn) {
        return Err("Remove credentials or private reasoning before export".into());
    }
    if Run::restore(turn)?.turn() != *turn {
        return Err("Guided result or pending action differs from replay".into());
    }
    Ok(())
}

impl Job {
    /// Bind the current validated turn and engine save point under one identity.
    pub fn new(
        job_id: String,
        guided: Option<Value>,
        simulation: DwellCheckpoint,
    ) -> Result<Self, String> {
        let job = Self {
            format: "forma.portable-job".into(),
            version: 1,
            job_id,
            revision: 0,
            ancestors: vec![],
            forked_from: None,
            registry_sha256: Registry::native().digest().into(),
            guided,
            simulation,
        };
        job.validate()?;
        Ok(job)
    }
    fn validate(&self) -> Result<(), String> {
        if self.format != "forma.portable-job"
            || self.version != 1
            || self.job_id.trim().is_empty()
            || self.revision != self.ancestors.len()
            || self
                .ancestors
                .iter()
                .any(|h| h.len() != 64 || !h.bytes().all(|v| v.is_ascii_hexdigit()))
        {
            return Err("Invalid portable job or revision".into());
        }
        if self.registry_sha256 != Registry::native().digest() {
            return Err("Incompatible domain registry".into());
        }
        if let Some(turn) = &self.guided {
            verify_turn(turn)?;
        }
        Ok(())
    }
    /// Reject incompatible capabilities and derived data inconsistent with history.
    pub fn read(raw: &str) -> Result<Self, String> {
        let job: Self = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        job.validate()?;
        Ok(job)
    }
    /// Canonical bytes for persistence and lineage, independent of host JSON formatting.
    pub fn write(&self) -> String {
        serde_json::to_string(self).expect("validated portable job")
    }
    fn digest(&self) -> String {
        format!("{:x}", Sha256::digest(self.write()))
    }
    /// A generated CAD machine must travel with the journal it was built from.
    pub fn verify_cad_source(&self, manifest: &Value) -> Result<(), String> {
        if let Some(pin) = manifest.get("cad_source_sha256") {
            let turn = self
                .guided
                .as_ref()
                .ok_or("CAD job requires its guided source")?;
            if turn["continuation"]["sha256"] != *pin || turn["status"] != "completed" {
                return Err("CAD machine and guided source differ".into());
            }
        }
        Ok(())
    }
    /// Current validated guided journal, absent on a simulation-only job.
    pub fn guided(&self) -> Option<&Value> {
        self.guided.as_ref()
    }
    /// Controller and full physics integration state.
    pub fn simulation(&self) -> &DwellCheckpoint {
        &self.simulation
    }
    fn check_progress(
        &self,
        guided: &Option<Value>,
        simulation: &DwellCheckpoint,
    ) -> Result<(), String> {
        if !simulation.continues(&self.simulation) {
            return Err("Inconsistent simulation history".into());
        }
        match (&self.guided, guided) {
            (Some(old), Some(new)) => {
                verify_turn(new)?;
                let a = &old["continuation"]["state"];
                let b = &new["continuation"]["state"];
                let attempts = a["attempts"].as_array().unwrap();
                let confirmed = attempts.len() - usize::from(old["status"] == "in_flight");
                if ["run_id", "brief", "profile", "max_attempts"]
                    .iter()
                    .any(|k| a[k] != b[k])
                    || !b["attempts"]
                        .as_array()
                        .unwrap()
                        .starts_with(&attempts[..confirmed])
                    || new["revision"].as_u64() < old["revision"].as_u64()
                    || (confirmed < attempts.len()
                        && b["attempts"][confirmed]["model"] != attempts[confirmed]["model"])
                {
                    return Err("Guided history is not a continuation".into());
                }
            }
            (None, None) => {}
            _ => return Err("Cannot detach or inject a guided run".into()),
        }
        Ok(())
    }

    /// Advance the copy while preserving accepted work and attempts.
    pub fn advance(
        &mut self,
        guided: Option<Value>,
        simulation: DwellCheckpoint,
    ) -> Result<(), String> {
        self.check_progress(&guided, &simulation)?;
        self.ancestors.push(self.digest());
        self.revision += 1;
        self.guided = guided;
        self.simulation = simulation;
        Ok(())
    }
    /// Compare the whole ancestry, including siblings with identical revision numbers.
    pub fn accepts(&self, incoming: &Self) -> bool {
        self.job_id == incoming.job_id
            && (self.digest() == incoming.digest()
                || (incoming.ancestors.starts_with(&self.ancestors)
                    && incoming.ancestors.get(self.revision) == Some(&self.digest())
                    && self
                        .check_progress(&incoming.guided, &incoming.simulation)
                        .is_ok()))
    }
    /// Start a distinct copy without rewriting guided action IDs or physics history.
    pub fn fork(&mut self, id: String) {
        self.forked_from = Some(self.digest());
        self.job_id = id;
        self.revision = 0;
        self.ancestors.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_stale_submission_without_spending_another_attempt() {
        let turn: Value = serde_json::from_str(include_str!(
            "../../../evidence/guided-assembly/failed.json"
        ))
        .unwrap();
        let mut run = Run::restore(&turn).unwrap();
        let mut submission = turn["submission_template"].clone();
        submission["response"] = serde_json::json!({
            "material":"aluminum", "dimensions_mm":{"width":60,"height":40,"thickness":12}
        });
        run.submit(&submission).unwrap();
        let accepted = run.turn();
        assert_eq!(accepted["next_action"]["task_id"], "component/cap");
        run.submit(&submission).unwrap();
        submission["response"]["material"] = "brass".into();
        assert!(run.submit(&submission).is_err());
        assert_eq!(accepted, run.turn());
    }
}
