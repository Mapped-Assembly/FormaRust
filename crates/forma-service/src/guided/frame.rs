//! Durable local-model feature turns. Replay only validates placements;
//! accepted STEP bytes are reused unless their digest fails.
pub(super) mod physics;
use super::{atomic_write, cad::digest, infer, Result, Run};
use forma_core::guided::cad::{constraints::Assembly, frame::Frame};
use fs2::FileExt;

use serde_json::{json, Value};
use std::{fs, path::Path};

use forma_core::guided::studio::{Planner, Session};
trait Filesystem: Sized {
    fn save(&self, path: &Path) -> Result<()>;
    fn open(run: &Run, path: &Path, frame: Planner) -> Result<Self>;
    fn feature(&mut self, path: &Path, port: u16, model: &str, action: Value) -> Result<()>;
    fn materialize(&mut self, dir: &Path, path: &Path, index: usize) -> Result<String>;
}
impl Filesystem for Session {
    fn save(&self, path: &Path) -> Result<()> {
        atomic_write(path, &serde_json::to_vec_pretty(&self.snapshot()?)?)
    }

    fn open(run: &Run, path: &Path, frame: Planner) -> Result<Self> {
        let saved = if path.try_exists()? {
            Some(serde_json::from_slice(&fs::read(path)?)?)
        } else {
            None
        };
        let new = saved.is_none();
        let session = Self::restore(run, saved, frame)?;
        if new {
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
        self.reserve(task, model);
        self.save(path)?;
        let reply = infer(port, model, 90, &action)?;
        self.resolve(reply);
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
        "part" => Planner::for_motion(&run, forma_core::guided::cad::constraints::Motion::Part)?,
        "carousel" => {
            Planner::for_motion(&run, forma_core::guided::cad::constraints::Motion::Carousel)?
        }
        "constraints" => Planner::Constraints(Assembly::new(&run)?),
        _ => return Err("Expected window-stack, part, carousel or constraints".into()),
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
