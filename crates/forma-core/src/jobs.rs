//! Versioned asset-authoring jobs. This module owns no scene or CAD implementation.
use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

/// Asset-job wire version, independent of scene schema versions.
pub const JOB_VERSION: &str = "1";
/// Bound memory and persisted ledger growth. Completed IDs are never evicted implicitly.
pub const MAX_JOBS: usize = 256;

/// Immutable authoring identity; the adapter resolves it under the configured workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetVersion {
    /// Stable authoring asset ID.
    pub asset_id: String,
    /// Exact vN version, never an implicit latest version.
    pub version: u64,
}

/// Supported authoring inputs; no executable code or arbitrary command dispatch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AuthoringInput {
    /// Natural-language request for the installed authoring adapter.
    Prompt {
        /// Non-empty user instruction.
        text: String,
    },
    /// Declarative input validated further by the authoring adapter before execution.
    Declarative {
        /// Non-empty JSON object; #10 defines supported OpenForma schemas.
        specification: Value,
    },
}

/// Generation creates an identity; editing must name an immutable base.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum AuthoringRequest {
    /// Generate a new asset.
    Generate {
        /// Authoring instructions.
        input: AuthoringInput,
    },
    /// Author a newer version of an existing asset.
    Edit {
        /// Exact source identity and version.
        base: AssetVersion,
        /// Authoring instructions.
        input: AuthoringInput,
    },
}

/// Explicit intended scene scope, not a copy of scene state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SceneScope {
    /// Insert one generated asset under a caller-chosen instance identity.
    Insert {
        /// Instance identity to create when applying the result.
        instance_id: String,
    },
    /// Replace only these existing instances, never every user of an asset.
    Replace {
        /// Non-empty, unique instance IDs.
        instance_ids: Vec<String>,
    },
}

/// Shared manual/agent submission payload; identity includes every field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobRequest {
    /// Must equal JOB_VERSION.
    pub job_version: String,
    /// Caller-allocated idempotency identity, retained across retries.
    pub job_id: String,
    /// Intended authoritative scene.
    pub scene_id: String,
    /// Scene precondition for eventual application, not generation completion.
    pub expected_scene_revision: u64,
    /// Explicit insertion/replacement scope.
    pub scope: SceneScope,
    /// Asset generation or pinned-version edit.
    pub request: AuthoringRequest,
}

/// Structured job failure; retrying execution requires an explicit new job ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobFailure {
    /// Optional persisted structured remediation report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
    /// Stable category, e.g. INTERRUPTED or REVISION_CONFLICT.
    pub code: String,
    /// Field or dependency responsible for the failure.
    pub path: String,
    /// Human-readable explanation.
    pub message: String,
    /// Whether a new attempt may be useful; never an automatic retry instruction.
    pub retryable: bool,
}

/// Authored output, which is not evidence of scene application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetResult {
    /// Exact immutable output identity.
    pub asset: AssetVersion,
    /// Workspace-relative manifest locator, with no traversal or absolute paths.
    pub manifest_path: String,
    /// Adapter-verified content digest; required, never fabricated here.
    pub source_digest: String,
}

/// Scene application is a separate phase owned by the scene publisher (#11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Application {
    /// Asset exists but no scene commit has been recorded.
    Pending {},
    /// Asset remains available while application needs explicit resolution.
    Blocked {
        /// Conflict or invalidated dependency preventing application.
        error: JobFailure,
    },
    /// Receipt of an authoritative scene commit, recorded by the publisher only.
    Applied {
        /// Scene revision produced by that commit.
        scene_revision: u64,
    },
}

/// Exhaustive lifecycle; cancelled jobs cannot contain successful results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum JobState {
    /// Accepted but not claimed by an executor.
    Queued {},
    /// Claimed once by an executor.
    Running {
        /// Monotonic integer percentage, 0–99 until successful completion.
        progress: u8,
    },
    /// Authoring succeeded; application is explicitly separate.
    Succeeded {
        /// Immutable authored output.
        result: AssetResult,
        /// Independent scene-application outcome.
        application: Application,
    },
    /// Terminal failure; same-ID retry returns this outcome without rerunning.
    Failed {
        /// Structured authoring or recovery failure.
        error: JobFailure,
    },
    /// Terminal cancellation; late executor results must be discarded.
    Cancelled {},
}

/// Readable job snapshot for polling, persistence and caller reconciliation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    /// Original immutable submission.
    pub request: JobRequest,
    /// Current lifecycle and optional result/application information.
    pub state: JobState,
}

/// Serializable job ledger. Mutations must be durably committed before dispatch/acknowledgment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Jobs {
    entries: BTreeMap<String, Job>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    job_version: String,
    jobs: Vec<Job>,
}
fn invalid(path: &str, message: &str) -> Error {
    Error::new("JOB_INVALID", path, message)
}
fn identity(value: &str, path: &str) -> Result<(), Error> {
    if value.is_empty() || value.len() > 100 || value.chars().any(char::is_control) {
        return Err(invalid(
            path,
            "Identity requires 1–100 UTF-8 bytes without control characters",
        ));
    }
    Ok(())
}
fn failure(error: &JobFailure) -> Result<(), Error> {
    identity(&error.code, "error.code")?;
    if error.message.trim().is_empty() || error.message.len() > 4096 || error.path.len() > 512 {
        return Err(invalid(
            "error",
            "Failure requires a bounded message and path",
        ));
    }
    Ok(())
}
impl JobRequest {
    /// Validate supported contract shapes before a job can enter the dispatch queue.
    pub fn validate(&self) -> Result<(), Error> {
        if self.job_version != JOB_VERSION {
            return Err(Error::new(
                "JOB_VERSION",
                "job_version",
                "Unsupported asset-job version",
            ));
        }
        identity(&self.job_id, "job_id")?;
        identity(&self.scene_id, "scene_id")?;
        match &self.scope {
            SceneScope::Insert { instance_id } => identity(instance_id, "scope.instance_id")?,
            SceneScope::Replace { instance_ids } => {
                let unique: HashSet<_> = instance_ids.iter().collect();
                if instance_ids.is_empty()
                    || instance_ids.len() > 128
                    || unique.len() != instance_ids.len()
                {
                    return Err(invalid(
                        "scope.instance_ids",
                        "Use 1–128 unique explicit instance IDs",
                    ));
                }
                for id in instance_ids {
                    identity(id, "scope.instance_ids")?;
                }
            }
        }
        let input = match &self.request {
            AuthoringRequest::Generate { input } => {
                if !matches!(self.scope, SceneScope::Insert { .. }) {
                    return Err(invalid("scope", "Generation requires insert scope"));
                }
                input
            }
            AuthoringRequest::Edit { base, input } => {
                identity(&base.asset_id, "request.base.asset_id")?;
                if !matches!(self.scope, SceneScope::Replace { .. }) {
                    return Err(invalid(
                        "scope",
                        "Editing requires explicit replacement scope",
                    ));
                }
                input
            }
        };
        match input {
            AuthoringInput::Prompt { text } if text.trim().is_empty() => {
                return Err(invalid("request.input.text", "Prompt cannot be empty"))
            }
            AuthoringInput::Declarative { specification }
                if specification.as_object().is_none_or(|v| v.is_empty()) =>
            {
                return Err(invalid(
                    "request.input.specification",
                    "Specification must be a non-empty JSON object",
                ))
            }
            _ => {}
        }
        if serde_json::to_vec(self)
            .map_err(|e| invalid("request", &e.to_string()))?
            .len()
            > 65536
        {
            return Err(invalid("request", "Job request exceeds 64 KiB"));
        }
        Ok(())
    }
    fn validate_result(&self, result: &AssetResult) -> Result<(), Error> {
        identity(&result.asset.asset_id, "result.asset.asset_id")?;
        if result.source_digest.trim().is_empty() || result.source_digest.len() > 256 {
            return Err(invalid(
                "result.source_digest",
                "A bounded non-empty content digest is required",
            ));
        }
        let path = &result.manifest_path;
        if path.len() > 1024
            || path.contains(['\\', ':'])
            || path.chars().any(char::is_control)
            || path
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == "..")
        {
            return Err(invalid(
                "result.manifest_path",
                "Manifest must be a workspace-relative path without traversal",
            ));
        }
        if let AuthoringRequest::Edit { base, .. } = &self.request {
            if result.asset.asset_id != base.asset_id || result.asset.version <= base.version {
                return Err(invalid(
                    "result.asset",
                    "Edit output must be a newer version of the pinned asset",
                ));
            }
        }
        Ok(())
    }
}
impl Job {
    fn validate(&self) -> Result<(), Error> {
        self.request.validate()?;
        match &self.state {
            JobState::Running { progress } if *progress > 99 => {
                return Err(invalid("progress", "Running progress must be 0–99"))
            }
            JobState::Succeeded {
                result,
                application,
            } => {
                self.request.validate_result(result)?;
                match application {
                    Application::Blocked { error } => failure(error)?,
                    Application::Applied { scene_revision }
                        if *scene_revision <= self.request.expected_scene_revision =>
                    {
                        return Err(invalid(
                            "application.scene_revision",
                            "Applied revision must advance the scene precondition",
                        ))
                    }
                    _ => {}
                }
            }
            JobState::Failed { error } => failure(error)?,
            _ => {}
        }
        Ok(())
    }
}
impl Jobs {
    /// Resolve a previously authored pin even before its first scene publication.
    pub fn authored(&self, scene: &str, pin: &AssetVersion) -> Option<&AssetResult> {
        self.entries.values().find_map(|job| match &job.state {
            JobState::Succeeded { result, .. }
                if job.request.scene_id == scene && &result.asset == pin =>
            {
                Some(result)
            }
            _ => None,
        })
    }

    /// Select queued work without changing its state; the executor must atomically claim it.
    pub fn next_queued(&self) -> Option<JobRequest> {
        self.entries
            .values()
            .find(|job| matches!(job.state, JobState::Queued {}))
            .map(|job| job.request.clone())
    }
    /// Read a job without granting mutable access to its identity or lifecycle.
    pub fn get(&self, id: &str) -> Result<&Job, Error> {
        self.entries
            .get(id)
            .ok_or_else(|| Error::new("JOB_NOT_FOUND", "job_id", "Unknown job"))
    }
    /// Accept a new job or return the exact existing job for identical retries.
    pub fn submit(&mut self, request: JobRequest) -> Result<Job, Error> {
        request.validate()?;
        if let Some(job) = self.entries.get(&request.job_id) {
            if job.request != request {
                return Err(Error::new(
                    "JOB_ID_REUSED",
                    "job_id",
                    "Job ID already belongs to a different payload",
                ));
            }
            return Ok(job.clone());
        }
        if self.entries.len() >= MAX_JOBS {
            return Err(Error::new(
                "JOB_LIMIT",
                "job_id",
                "Job ledger limit reached; IDs are not evicted automatically",
            ));
        }
        let job = Job {
            request,
            state: JobState::Queued {},
        };
        self.entries.insert(job.request.job_id.clone(), job.clone());
        Ok(job)
    }
    fn change(&mut self, id: &str, state: JobState) -> Result<Job, Error> {
        let mut candidate = self.get(id)?.clone();
        candidate.state = state;
        candidate.validate()?;
        self.entries.insert(id.into(), candidate.clone());
        Ok(candidate)
    }
    fn transition_error() -> Error {
        Error::new(
            "JOB_TRANSITION",
            "state",
            "Operation is not valid in the current job state",
        )
    }
    /// Claim a queued job exactly once. Persist this transition before executing authoring.
    pub fn start(&mut self, id: &str) -> Result<Job, Error> {
        if !matches!(self.get(id)?.state, JobState::Queued {}) {
            return Err(Self::transition_error());
        }
        self.change(id, JobState::Running { progress: 0 })
    }
    /// Update monotonic progress; backward reports and terminal jobs are rejected.
    pub fn progress(&mut self, id: &str, progress: u8) -> Result<Job, Error> {
        match self.get(id)?.state {
            JobState::Running { progress: old } if progress >= old && progress <= 99 => {
                self.change(id, JobState::Running { progress })
            }
            _ => Err(Self::transition_error()),
        }
    }
    /// Record an authored result, never a scene mutation. Identical completion retries are safe.
    pub fn succeed(&mut self, id: &str, result: AssetResult) -> Result<Job, Error> {
        let job = self.get(id)?;
        match &job.state {
            JobState::Succeeded { result: old, .. } if old == &result => Ok(job.clone()),
            JobState::Running { .. } => self.change(
                id,
                JobState::Succeeded {
                    result,
                    application: Application::Pending {},
                },
            ),
            _ => Err(Self::transition_error()),
        }
    }
    /// Record a terminal executor failure. Only an explicit new ID can initiate a new attempt.
    pub fn fail(&mut self, id: &str, error: JobFailure) -> Result<Job, Error> {
        let job = self.get(id)?;
        match &job.state {
            JobState::Failed { error: old } if old == &error => Ok(job.clone()),
            JobState::Running { .. } => self.change(id, JobState::Failed { error }),
            _ => Err(Self::transition_error()),
        }
    }
    /// Cancel queued/running work. Cancellation wins if serialized before completion.
    pub fn cancel(&mut self, id: &str) -> Result<Job, Error> {
        match self.get(id)?.state {
            JobState::Queued {} | JobState::Running { .. } | JobState::Cancelled {} => {
                self.change(id, JobState::Cancelled {})
            }
            _ => Err(Self::transition_error()),
        }
    }
    /// Record publisher evidence after checking/committing the authoritative scene elsewhere.
    /// This method does not publish geometry or verify a scene receipt itself.
    pub fn record_application(&mut self, id: &str, application: Application) -> Result<Job, Error> {
        let job = self.get(id)?;
        match &job.state {
            JobState::Succeeded {
                result,
                application: old,
            } => {
                if old == &application {
                    return Ok(job.clone());
                }
                if matches!(old, Application::Applied { .. })
                    || matches!(application, Application::Pending {})
                {
                    return Err(Self::transition_error());
                }
                self.change(
                    id,
                    JobState::Succeeded {
                        result: result.clone(),
                        application,
                    },
                )
            }
            _ => Err(Self::transition_error()),
        }
    }
    /// Serialize the full ledger, retaining original payloads and all terminal outcomes.
    pub fn to_json(&self) -> Result<String, Error> {
        serde_json::to_string(&Ledger {
            job_version: JOB_VERSION.into(),
            jobs: self.entries.values().cloned().collect(),
        })
        .map_err(|e| invalid("ledger", &e.to_string()))
    }
    /// Validate and recover a ledger. Interrupted execution fails closed, never auto-runs again.
    /// Save the recovered ledger before accepting requests or dispatching queued work.
    pub fn recover(input: &str) -> Result<Self, Error> {
        if input.len() > 20 * 1024 * 1024 {
            return Err(invalid("ledger", "Ledger exceeds 20 MiB"));
        }
        let ledger: Ledger =
            serde_json::from_str(input).map_err(|e| invalid("ledger", &e.to_string()))?;
        if ledger.job_version != JOB_VERSION || ledger.jobs.len() > MAX_JOBS {
            return Err(invalid("ledger", "Unsupported ledger version or job count"));
        }
        let mut jobs = Self::default();
        for mut job in ledger.jobs {
            job.validate()?;
            if matches!(job.state, JobState::Running { .. }) {
                job.state = JobState::Failed { error: JobFailure { details: None, code: "INTERRUPTED".into(), path: "executor".into(), message: "Service restarted during authoring; inspect workspace outputs before creating a new job. No automatic rerun.".into(), retryable: true } };
            }
            if jobs
                .entries
                .insert(job.request.job_id.clone(), job)
                .is_some()
            {
                return Err(invalid("ledger", "Duplicate job ID"));
            }
        }
        Ok(jobs)
    }
}
