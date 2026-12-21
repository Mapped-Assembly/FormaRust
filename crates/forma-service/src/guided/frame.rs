//! Durable local-model feature turns. Replay only validates placements;
//! accepted STEP bytes are reused unless their digest fails.
pub(super) mod physics;
use super::{atomic_write, cad::digest, infer, Outcome, Result, Run};
use forma_core::guided::cad::{constraints::Assembly, frame::Frame};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, path::Path};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Attempt {
    task: String,
    model: String,
    outcome: Outcome,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    source_sha256: String,
    attempts: Vec<Attempt>,
    files: Vec<String>,
    assembly_sha256: Option<String>,
}

enum Planner {
    Stack(Frame),
    Constraints(Assembly),
}

impl Planner {
    fn format(&self) -> &'static str {
        match self {
            Self::Stack(_) => "forma.window-stack-v1",
            Self::Constraints(_) => "forma.constraints-v1",
        }
    }
    fn pending(&self) -> Option<Value> {
        match self {
            Self::Stack(p) => p.pending(),
            Self::Constraints(p) => p.pending(),
        }
    }
    fn accept(&mut self, a: &Value) -> std::result::Result<Value, String> {
        match self {
            Self::Stack(p) => p.accept(a),
            Self::Constraints(p) => p.accept(a),
        }
    }
    fn step(&self, i: usize) -> std::result::Result<String, String> {
        match self {
            Self::Stack(p) => p.step(i),
            Self::Constraints(p) => p.step(i),
        }
    }
    fn assemble(&self, files: &[String]) -> std::result::Result<String, String> {
        match self {
            Self::Stack(p) => p.assemble(files),
            Self::Constraints(p) => p.assemble(files),
        }
    }
}

struct Session {
    frame: Planner,
    journal: Journal,
    accepted: Vec<Value>,
    findings: Vec<String>,
    limit: usize,
}

impl Session {
    fn record(&mut self, outcome: &Outcome) {
        match outcome {
            Outcome::Answer(a) => match self.frame.accept(a) {
                Ok(placed) => {
                    self.accepted.push(placed);
                    self.findings.clear();
                }
                Err(msg) => self.findings.push(msg),
            },
            _ => self
                .findings
                .push(format!("No valid feature answer: {outcome:?}")),
        }
    }

    fn snapshot(&self) -> Result<Value> {
        Ok(json!({"format":self.frame.format(),"state":self.journal,
            "sha256":digest(&serde_json::to_vec(&self.journal)?),
            "accepted":self.accepted,"findings":self.findings,
            "remaining_attempts":self.limit-self.findings.len(),
            "next":self.frame.pending(),"complete":self.journal.assembly_sha256.is_some()}))
    }

    fn save(&self, path: &Path) -> Result<()> {
        atomic_write(path, &serde_json::to_vec_pretty(&self.snapshot()?)?)
    }

    fn open(run: &Run, path: &Path, frame: Planner) -> Result<Self> {
        let turn = run.turn();
        let mut session = Self {
            frame,
            accepted: vec![],
            findings: vec![],
            limit: turn["continuation"]["state"]["max_attempts"]
                .as_u64()
                .unwrap() as usize,
            journal: Journal {
                source_sha256: turn["continuation"]["sha256"].as_str().unwrap().into(),
                attempts: vec![],
                files: vec![],
                assembly_sha256: None,
            },
        };
        if path.try_exists()? {
            let saved: Value = serde_json::from_slice(&fs::read(path)?)?;
            if saved["format"] != session.frame.format() {
                return Err("Different assembly profile. Use a fresh directory.".into());
            }
            let journal: Journal = serde_json::from_value(saved["state"].clone())?;
            if journal.source_sha256 != session.journal.source_sha256 {
                return Err("Different source journal".into());
            }
            for a in &journal.attempts {
                let action = session.frame.pending().ok_or("Attempt after completion")?;
                if action["task_id"] != a.task || session.findings.len() >= session.limit {
                    return Err("Invalid feature history".into());
                }
                session.record(&a.outcome);
            }
            session.journal = journal;
            if session.journal.files.len() > session.accepted.len() || session.snapshot()? != saved
            {
                return Err("Damaged frame checkpoint".into());
            }
        } else {
            session.save(path)?;
        }
        Ok(session)
    }

    fn feature(&mut self, path: &Path, port: u16, model: &str, mut action: Value) -> Result<()> {
        action["findings"] = json!(self.findings);
        let task = action["task_id"].as_str().unwrap().to_owned();
        eprintln!(
            "{}",
            json!({"dispatch":action["kind"],"task":task,"attempt":self.findings.len()+1})
        );
        // Reserve durably before I/O. An interrupted call costs only this part.
        self.journal.attempts.push(Attempt {
            task,
            model: model.into(),
            outcome: Outcome::Interrupted,
        });
        self.record(&Outcome::Interrupted);
        self.save(path)?;
        let reply = infer(port, model, 90, &action)?;
        self.findings.pop();
        self.record(&reply);
        self.journal.attempts.last_mut().unwrap().outcome = reply;
        self.save(path)
    }

    fn materialize(&mut self, dir: &Path, path: &Path, index: usize) -> Result<String> {
        let item = &self.accepted[index]["component"];
        let name = format!("{:03}-{}.step", index + 1, item["id"].as_str().unwrap());
        let dest = dir.join(&name);
        let expected = self.journal.files.get(index);
        let cached = read_file(&dest)?;
        if let Some(ref text) = cached {
            if Some(&digest(text.as_bytes())) == expected {
                return Ok(text.clone());
            }
        }
        let text = self.frame.step(index)?;
        let sha = digest(text.as_bytes());
        if expected.is_some_and(|s| s != &sha) {
            return Err("Incompatible frame geometry".into());
        }
        eprintln!(
            "{}",
            json!({"dispatch":"generate_step","component":item["id"]})
        );
        publish(&dest, &text, cached.as_deref(), expected.is_some())?;
        if expected.is_none() {
            self.journal.files.push(sha);
            self.save(path)?;
        }
        Ok(text)
    }
}

fn read_file(path: &Path) -> Result<Option<String>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    if !path.symlink_metadata()?.is_file() {
        return Err("Expected a regular STEP file".into());
    }
    Ok(Some(String::from_utf8_lossy(&fs::read(path)?).into_owned()))
}

fn publish(path: &Path, text: &str, cached: Option<&str>, tracked: bool) -> Result<()> {
    if cached == Some(text) {
        return Ok(());
    }
    if cached.is_some() && !tracked {
        return Err("Untracked output in assembly directory".into());
    }
    atomic_write(path, text.as_bytes())?;
    if fs::read(path)? != text.as_bytes() {
        return Err("STEP read-back failed".into());
    }
    Ok(())
}

pub(super) fn export(profile: &str, args: &[String]) -> Result<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(&assemble(profile, args, |_, _| {})?)?
    );
    Ok(())
}

pub(super) fn assemble(
    profile: &str,
    args: &[String],
    prepare: impl Fn(usize, &mut Value),
) -> Result<Value> {
    let [source, output, port, model, rest @ ..] = args else {
        return Err("Expected FILE OUTPUT_DIR PORT MODEL [CALLS]".into());
    };
    let port = port.parse::<u16>()?;
    let mut calls = rest
        .first()
        .map(|v| v.parse::<usize>())
        .transpose()?
        .unwrap_or(usize::MAX);
    if port == 0 || calls == 0 || rest.len() > 1 || model.is_empty() {
        return Err("Invalid local provider or call limit".into());
    }
    let run = Run::restore(&serde_json::from_slice(&fs::read(source)?)?)?;
    let frame = match profile {
        "window-stack" => Planner::Stack(Frame::new(&run)?),
        "constraints" => Planner::Constraints(Assembly::new(&run)?),
        _ => return Err("Expected window-stack or constraints".into()),
    };
    let dir = Path::new(output);
    fs::create_dir_all(dir)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("cad.lock"))?;
    lock.try_lock_exclusive()
        .map_err(|_| "Assembly already in use")?;
    if dir.join("cad.json").try_exists()? {
        return Err("Use a separate assembly output directory".into());
    }
    let path = dir.join("frame.json");
    let mut session = Session::open(&run, &path, frame)?;
    let mut files = vec![];
    loop {
        while files.len() < session.accepted.len() {
            files.push(session.materialize(dir, &path, files.len())?);
        }
        let Some(mut action) = session.frame.pending() else {
            let dest = dir.join("assembly.step");
            let cached = read_file(&dest)?;
            let expected = session.journal.assembly_sha256.as_ref();
            if cached.is_none()
                || cached.as_ref().map(|s| digest(s.as_bytes())).as_ref() != expected
            {
                let text = session.frame.assemble(&files)?;
                let sha = digest(text.as_bytes());
                if expected.is_some_and(|s| s != &sha) {
                    return Err("Incompatible assembly geometry".into());
                }
                publish(&dest, &text, cached.as_deref(), expected.is_some())?;
                session.journal.assembly_sha256 = Some(sha);
                session.save(&path)?;
            }
            break;
        };
        if session.findings.len() >= session.limit {
            return Err("Feature attempts exhausted. Progress retained.".into());
        }
        if calls == 0 {
            break;
        }
        prepare(session.accepted.len(), &mut action);
        session.feature(&path, port, model, action)?;
        calls -= 1;
    }
    session.snapshot()
}
