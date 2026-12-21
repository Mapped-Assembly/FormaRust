//! A separate, resumable export. No model calls and no mutation of the source.
use super::{atomic_write, Result, Run};
use forma_core::guided::cad::{Checks, Component};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

pub(super) fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    sha256: String,
    checks: Checks,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Attempt {
    Started,
    Failed(String),
    Accepted(Receipt),
    Damaged(Receipt),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    file: String,
    specification: Value,
    attempts: Vec<Attempt>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    format: String,
    source_sha256: String,
    tasks: Vec<Task>,
}

impl Job {
    fn checkpoint(&self) -> Result<Value> {
        let complete = self
            .tasks
            .iter()
            .all(|task| matches!(task.attempts.last(), Some(Attempt::Accepted(_))));
        Ok(json!({"job": self, "sha256":digest(&serde_json::to_vec(self)?), "complete":complete}))
    }

    fn save(&self, path: &Path) -> Result<()> {
        atomic_write(path, &serde_json::to_vec_pretty(&self.checkpoint()?)?)
    }

    fn open(dir: &Path, path: &Path, source_sha256: String, parts: &[Component]) -> Result<Self> {
        let mut job = Self {
            format: "forma.guided-step-v1".into(),
            source_sha256,
            tasks: parts
                .iter()
                .enumerate()
                .map(|(i, part)| Task {
                    // Numeric prefix also disambiguates IDs on case-insensitive filesystems.
                    file: format!("{:03}-{}.step", i + 1, part.id),
                    specification: json!(part),
                    attempts: Vec::new(),
                })
                .collect(),
        };
        if path.try_exists()? {
            let saved: Value = serde_json::from_slice(&fs::read(path)?)?;
            let old: Self = serde_json::from_value(saved["job"].clone())?;
            if saved != old.checkpoint()?
                || old.format != job.format
                || old.source_sha256 != job.source_sha256
                || old.tasks.len() != job.tasks.len()
            {
                return Err(
                    "Damaged CAD checkpoint or different source. Use a fresh directory.".into(),
                );
            }
            for (task, previous) in job.tasks.iter_mut().zip(old.tasks) {
                if task.file != previous.file || task.specification != previous.specification {
                    return Err("CAD component does not match verified specification".into());
                }
                task.attempts = previous.attempts;
            }
        } else {
            if job
                .tasks
                .iter()
                .any(|t| dir.join(&t.file).symlink_metadata().is_ok())
            {
                return Err("Untracked STEP output exists. Use a fresh directory.".into());
            }
            job.save(path)?;
        }
        Ok(job)
    }
}

fn intact(path: &Path, receipt: &Receipt) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(digest(&fs::read(path)?) == receipt.sha256),
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn generate(part: &Component, path: &Path, repairing: bool) -> Result<Receipt> {
    let (step, checks) = part.step()?;
    let receipt = Receipt {
        sha256: digest(step.as_bytes()),
        checks,
    };
    if path.symlink_metadata().is_ok() {
        if intact(path, &receipt)? {
            // A process can exit between persisting a file and its receipt.
            return Ok(receipt);
        }
        if !repairing {
            return Err("Output blocked by an untracked entry".into());
        }
    }
    atomic_write(path, step.as_bytes())?;
    if !intact(path, &receipt)? {
        return Err("STEP read-back failed".into());
    }
    Ok(receipt)
}

pub(super) fn export(source: &Path, args: &[String]) -> Result<()> {
    let [output, options @ ..] = args else {
        return Err("Expected guided cad FILE OUTPUT_DIR [COMPONENTS]".into());
    };
    let limit = options
        .first()
        .map(|v| v.parse::<usize>())
        .transpose()?
        .unwrap_or(usize::MAX);
    if options.len() > 1 || limit == 0 {
        return Err("Expected a positive component limit".into());
    }
    let run = Run::restore(&serde_json::from_slice(&fs::read(source)?)?)?;
    let parts = run.cad_components()?;
    let dir = Path::new(output);
    fs::create_dir_all(dir)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("cad.lock"))?;
    lock.try_lock_exclusive()
        .map_err(|_| "CAD output is in use")?;
    let path = dir.join("cad.json");
    let mut job = Job::open(
        dir,
        &path,
        run.turn()["continuation"]["sha256"]
            .as_str()
            .unwrap()
            .into(),
        &parts,
    )?;
    // Audit the entire cache even when this call may only rebuild one part.
    // Preserve previous receipts and leave unaffected descendants in place.
    let mut dirty = false;
    for task in &mut job.tasks {
        if let Some(Attempt::Accepted(receipt)) = task.attempts.last() {
            if !intact(&dir.join(&task.file), receipt)? {
                let Some(Attempt::Accepted(old)) = task.attempts.pop() else {
                    unreachable!()
                };
                task.attempts.push(Attempt::Damaged(old));
                dirty = true;
            }
        }
    }
    if dirty {
        job.save(&path)?;
    }
    let mut count = 0;
    for (i, part) in parts.iter().enumerate() {
        let task = &mut job.tasks[i];
        let dest = dir.join(&task.file);
        if matches!(task.attempts.last(), Some(Attempt::Accepted(_))) {
            continue;
        }
        if count == limit {
            break;
        }
        if let Some(last @ Attempt::Started) = task.attempts.last_mut() {
            *last = Attempt::Failed("Interrupted before durable acceptance".into());
        }
        let repairing = task
            .attempts
            .iter()
            .any(|entry| matches!(entry, Attempt::Damaged(_)));
        task.attempts.push(Attempt::Started);
        let attempt = task.attempts.len();
        job.save(&path)?;
        eprintln!(
            "{}",
            json!({"dispatch":"generate_step","component":part.id,"attempt":attempt})
        );
        let outcome = generate(part, &dest, repairing);
        let last = job.tasks[i].attempts.last_mut().unwrap();
        match outcome {
            Ok(receipt) => *last = Attempt::Accepted(receipt),
            Err(e) => {
                *last = Attempt::Failed(e.to_string());
                job.save(&path)?;
                return Err(format!("CAD failed for {}. Progress saved. {e}", part.id).into());
            }
        }
        job.save(&path)?;
        count += 1;
    }
    println!("{}", serde_json::to_string_pretty(&job.checkpoint()?)?);
    Ok(())
}
