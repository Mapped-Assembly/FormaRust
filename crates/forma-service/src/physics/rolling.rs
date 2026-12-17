//! Durable command boundaries for a deterministic single-world simulation.
use super::{engine_version, ffi::*, Engine};
use forma_core::execution::stream::{rolling::Rolling, Delivery};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufRead, Write},
    path::Path,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Supply {
        id: u64,
        slot: String,
        lot: String,
        destination: String,
    },
    Route {
        id: u64,
        slots: Vec<String>,
        lot: String,
        destination: String,
    },
    Withdraw {
        id: u64,
        delivery: u64,
    },
    Zone {
        id: u64,
        zone: String,
        closed: bool,
    },
    Advance {
        id: u64,
        steps: u32,
    },
}
impl Command {
    fn id(&self) -> u64 {
        match self {
            Self::Withdraw { id, .. }
            | Self::Route { id, .. }
            | Self::Zone { id, .. }
            | Self::Supply { id, .. }
            | Self::Advance { id, .. } => *id,
        }
    }
    fn apply(
        self,
        line: &mut Rolling<Engine>,
    ) -> std::result::Result<Vec<Value>, forma_core::Error> {
        match self {
            Self::Withdraw { delivery, .. } => {
                line.withdraw(delivery)?;
                Ok(vec![])
            }
            Self::Supply {
                id,
                slot,
                lot,
                destination,
            } => {
                line.supply(
                    &slot,
                    Delivery {
                        sequence: id,
                        lot,
                        destination,
                    },
                )?;
                Ok(vec![])
            }
            Self::Route {
                id,
                slots,
                lot,
                destination,
            } => {
                line.route(
                    slots,
                    Delivery {
                        sequence: id,
                        lot,
                        destination,
                    },
                )?;
                Ok(vec![])
            }
            Self::Zone { zone, closed, .. } => {
                line.set_zone(&zone, closed)?;
                Ok(vec![])
            }
            Self::Advance { steps, .. } => line.advance(steps),
        }
    }
}

fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn integration(engine: &Engine) -> String {
    // SAFETY: this engine owns the model and data. Allocate exactly the
    // number of doubles required by the same integration mask used to read.
    let mut digest = Sha256::new();
    unsafe {
        let mask = mjtState_mjSTATE_INTEGRATION as i32;
        let mut values = vec![0f64; mj_stateSize(engine.model, mask) as usize];
        mj_getState(engine.model, engine.data, values.as_mut_ptr(), mask);
        for v in values {
            digest.update(v.to_le_bytes());
        }
    }
    format!("{:x}", digest.finalize())
}

fn commit(dir: &Path, id: u64, data: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(dir.join(format!("{id}.json")))?;
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    watermark(dir, id, &hash(data))
}

// Detect loss of the last acknowledged entry as well as interior gaps.
// A crash can leave one durable entry ahead of this pointer.
fn watermark(dir: &Path, id: u64, digest: &str) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    write!(tmp, "{id} {digest}")?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join("head"))?;
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}

struct Session {
    line: Rolling<Engine>,
    head: String,
    last: u64,
    command: Value,
    response: Value,
}
impl Session {
    fn execute(&mut self, cmd: Command) -> Result<Value> {
        let id = cmd.id();
        if id != self.last + 1 || id == u64::MAX {
            return Err("Expected next command ID".into());
        }
        let request = serde_json::to_value(&cmd)?;
        let receipts = cmd.apply(&mut self.line)?;
        let record = json!({"command":request,"previous":self.head,"integration":integration(self.line.world()),
            "state":self.line.snapshot(),"receipts":receipts});
        self.head = hash(&serde_json::to_vec(&record)?);
        self.last = id;
        self.command = request;
        self.response = json!({"status":"committed","id":id,"digest":self.head,
            "state":record["state"],"receipts":record["receipts"]});
        Ok(record)
    }

    fn accept(&mut self, line: &str, dir: &Path) -> Result<Value> {
        let cmd: Command = match serde_json::from_str(line) {
            Ok(cmd) => cmd,
            Err(e) => return Ok(json!({"status":"rejected","error":e.to_string()})),
        };
        if cmd.id() == self.last && serde_json::to_value(&cmd)? == self.command {
            return Ok(json!({"status":"duplicate","cached":self.response}));
        }
        if self.line.blocked() {
            return Ok(json!({"status":"reconciliation_required"}));
        }
        match self.execute(cmd) {
            Ok(record) => {
                commit(dir, self.last, &serde_json::to_vec(&record)?)?;
                Ok(self.response.clone())
            }
            Err(e) if !self.line.blocked() => {
                Ok(json!({"status":"rejected","error":e.to_string()}))
            }
            Err(e) => Err(e),
        }
    }
}

/// Replay committed input without re-emitting deliveries. Never fall back to
/// an empty session if a checkpoint is missing or fails reconstruction.
pub fn rolling(args: &[String]) -> Result<()> {
    let [mode, package, tasks, dir] = args else {
        return Err("Expected rolling new|resume PACKAGE TASKS DIRECTORY".into());
    };
    let dir = Path::new(dir);
    let package = Path::new(package);
    let root = package
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let read = |p: &Path| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(p)?)?) };
    let package = read(package)?;
    let tasks = read(Path::new(tasks))?;
    let config = read(&root.join("configuration.json"))?;
    let engine = Engine::new(root, &config)?;
    let dt = unsafe { (*engine.model).opt.timestep };
    let header = serde_json::to_vec(
        &json!({"version":1,"engine":engine_version(),"initial":integration(&engine),
        "inputs":hash(&serde_json::to_vec(&(&package,&tasks,&config))?)}),
    )?;
    let line = Rolling::new(package, serde_json::from_value(tasks)?, config, dt, engine)?;
    let mut session = Session {
        line,
        head: hash(&header),
        last: 0,
        command: Value::Null,
        response: Value::Null,
    };
    match mode.as_str() {
        "new" => fs::create_dir(dir)?,
        "resume" => (),
        _ => return Err("Expected new or resume".into()),
    }
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock)?;
    if mode == "new" {
        commit(dir, 0, &header)?;
        #[cfg(unix)]
        File::open(dir.canonicalize()?.parent().ok_or("Missing parent")?)?.sync_all()?;
    } else {
        if fs::read(dir.join("0.json"))? != header {
            return Err("Checkpoint inputs changed".into());
        }
        let mut count = 0u64;
        for entry in fs::read_dir(dir)? {
            if entry?.path().extension().is_some_and(|s| s == "json") {
                count += 1
            }
        }
        let head = fs::read_to_string(dir.join("head"))?;
        let (index, digest) = head.split_once(' ').ok_or("Invalid checkpoint head")?;
        let index = index.parse::<u64>()?;
        if index >= count
            || count - index > 2
            || hash(&fs::read(dir.join(format!("{index}.json")))?) != digest
        {
            return Err("Missing or altered checkpoint".into());
        }
        for id in 1..count {
            let bytes = fs::read(dir.join(format!("{id}.json")))?;
            let saved: Value = serde_json::from_slice(&bytes)?;
            let actual = session.execute(serde_json::from_value(saved["command"].clone())?)?;
            if serde_json::to_vec(&actual)? != bytes {
                return Err(format!("Checkpoint mismatch at command {id}").into());
            }
        }
        if session.last != index {
            watermark(dir, session.last, &session.head)?;
        }
    }
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "{}",
        json!({"status":"ready","last":session.last,"digest":session.head,"state":session.line.snapshot()})
    )?;
    out.flush()?;
    for input in io::stdin().lock().lines() {
        let answer = session.accept(&input?, dir)?;
        writeln!(out, "{answer}")?;
        out.flush()?;
    }
    Ok(())
}
