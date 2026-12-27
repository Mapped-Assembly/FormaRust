//! Isolated native or explicitly configured Python subprocess; Rust remains the sole job/scene authority.
use super::*;
use forma_core::jobs::{AssetResult, JobFailure, JobState};
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command as ProcessCommand, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct ExecutorConfig {
    pub python: Option<PathBuf>,
    pub workspace: PathBuf,
    pub timeout: Duration,
    pub shutdown: Arc<AtomicBool>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Output {
    Success(Success),
    Failure(Failure),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Success {
    result: AssetResult,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Failure {
    error: JobFailure,
}
fn failure(code: &str, message: &str) -> JobFailure {
    JobFailure {
        details: None,
        code: code.into(),
        path: "authoring".into(),
        message: message.chars().take(2000).collect(),
        retryable: false,
    }
}
/// Drain pipes without unbounded allocation or allowing a noisy worker to deadlock.
fn drain(mut pipe: impl Read, limit: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut buffer = [0; 4096];
    while let Ok(count) = pipe.read(&mut buffer) {
        if count == 0 {
            break;
        }
        let take = count.min(limit.saturating_sub(kept.len()));
        kept.extend_from_slice(&buffer[..take]);
    }
    kept
}
fn active(state: &AppState, id: &str) -> bool {
    state.jobs.lock().is_ok_and(|jobs| {
        !jobs.recovery_required
            && jobs
                .ledger
                .get(id)
                .is_ok_and(|job| matches!(job.state, JobState::Running { .. }))
    })
}
fn execute(
    state: &AppState,
    config: &ExecutorConfig,
    request: &JobRequest,
) -> Result<(AssetResult, Option<tempfile::TempDir>), JobFailure> {
    let io_error = |e: std::io::Error| failure("ARTIFACT_IO", &e.to_string());
    let (mut command, payload, staging) = if let Some(_python) = &config.python {
        #[cfg(not(feature = "compat-tests"))]
        return Err(failure("INPUT_INVALID", "External worker disabled"));
        #[cfg(feature = "compat-tests")]
        {
            let mut command = ProcessCommand::new(_python);
            command
                .args(["-I", "-m", "forma_client.authoring", "--workspace"])
                .arg(&config.workspace);
            (command, serde_json::to_vec(request), None)
        }
    } else {
        let base = native::base_pin(state, request)
            .map_err(|e| failure("BASE_INVALID", &e.to_string()))?;
        std::fs::create_dir_all(&config.workspace).map_err(io_error)?;
        let stage = tempfile::tempdir_in(&config.workspace).map_err(io_error)?;
        let mut command = ProcessCommand::new(std::env::current_exe().map_err(io_error)?);
        command
            .arg("stage-solid")
            .arg(&config.workspace)
            .arg(stage.path());
        (command, serde_json::to_vec(&(request, base)), Some(stage))
    };
    let payload = payload.map_err(|e| failure("INPUT_INVALID", &e.to_string()))?;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            failure(
                "DEPENDENCY_MISSING",
                &format!("Cannot start authoring worker: {e}"),
            )
        })?;
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let output_thread = thread::spawn(move || drain(stdout, 65537));
    let error_thread = thread::spawn(move || drain(stderr, 8192));

    // A pipe write may block; keep cancellation/timeout polling independent of stdin delivery.
    let mut stdin = child.stdin.take().expect("piped stdin");
    let input_thread = thread::spawn(move || stdin.write_all(&payload));
    let start = Instant::now();
    let mut interrupted = None;
    let status = loop {
        if config.shutdown.load(Ordering::Relaxed) || !active(state, &request.job_id) {
            interrupted = Some(failure("INTERRUPTED", "Authoring stopped after cancellation, shutdown or journal failure; partial artifacts remain unreferenced"));
            let _ = child.kill();
            break child.wait();
        }
        if start.elapsed() >= config.timeout {
            interrupted = Some(failure("AUTHORING_TIMEOUT", "Authoring exceeded the configured timeout; inspect any reserved version before retrying"));
            let _ = child.kill();
            break child.wait();
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(e);
            }
        }
    };
    let _ = input_thread.join();
    let output = output_thread.join().unwrap_or_default();
    let errors = error_thread.join().unwrap_or_default();
    if let Some(error) = interrupted {
        return Err(error);
    }
    let status = status.map_err(|e| failure("AUTHORING_FAILED", &e.to_string()))?;
    if !status.success() {
        return Err(failure(
            "AUTHORING_FAILED",
            &format!(
                "Authoring worker exited {status}: {}",
                String::from_utf8_lossy(&errors)
            ),
        ));
    }
    if output.len() > 65536 {
        return Err(failure("ADAPTER_PROTOCOL", "Worker output exceeded 64 KiB"));
    }
    match serde_json::from_slice::<Output>(&output)
        .map_err(|e| failure("ADAPTER_PROTOCOL", &format!("Invalid worker response: {e}")))?
    {
        Output::Success(value) => Ok((value.result, staging)),
        Output::Failure(value) => Err(value.error),
    }
}
pub(super) fn spawn(state: AppState, config: ExecutorConfig) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        while !config.shutdown.load(Ordering::Relaxed) {
            let next = state.jobs.lock().ok().and_then(|jobs| {
                if jobs.recovery_required {
                    None
                } else {
                    jobs.ledger.next_queued()
                }
            });
            let Some(request) = next else {
                thread::sleep(Duration::from_millis(25));
                continue;
            };
            if mutate_jobs(&state, |jobs| jobs.start(&request.job_id)).is_err() {
                continue;
            }
            let outcome = execute(&state, &config, &request);
            // Recheck through the same persisted transition boundary. Cancellation can win here.
            let update = match outcome {
                Ok((result, staging)) => mutate_jobs(&state, |jobs| {
                    if let Some(stage) = staging {
                        if !matches!(jobs.get(&request.job_id)?.state, JobState::Running { .. })
                            || config.shutdown.load(Ordering::Relaxed)
                        {
                            return jobs.fail(
                                &request.job_id,
                                failure("INTERRUPTED", "Stopped before installation"),
                            );
                        }
                        if let Err(e) = native::install(&config.workspace, stage.path(), &result) {
                            return jobs
                                .fail(&request.job_id, failure("ARTIFACT_IO", &e.to_string()));
                        }
                    }
                    jobs.succeed(&request.job_id, result)
                }),
                Err(error) => mutate_jobs(&state, |jobs| jobs.fail(&request.job_id, error)),
            };
            if let Err(error) = update {
                if error.error.code == "JOB_INVALID" {
                    let _ = mutate_jobs(&state, |jobs| {
                        jobs.fail(
                            &request.job_id,
                            failure("ADAPTER_PROTOCOL", &error.error.message),
                        )
                    });
                }
            }
        }
    })
}
