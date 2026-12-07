//! Single-process snapshots with native atomic replacement on Linux and Windows.
use crate::http::publications::Entry;
use forma_core::{jobs::Jobs, Scene};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
};

pub struct Store {
    root: PathBuf,
    _lock: File,
    pub workspace_id: String,
}
impl Store {
    pub fn new(root: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join(".lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock_exclusive()
            .map_err(|e| format!("Data directory already in use: {e}"))?;
        let mut store = Self {
            root,
            _lock: lock,
            workspace_id: String::new(),
        };
        let identity_path = store.root.join("workspace-id");
        store.workspace_id = match fs::read_to_string(&identity_path) {
            Ok(value) => {
                uuid::Uuid::parse_str(&value)
                    .map_err(|_| "Invalid workspace identity; restore the original workspace-id")?;
                value
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let value = uuid::Uuid::new_v4().to_string();
                store.write_atomic(identity_path, value.as_bytes())?;
                value
            }
            Err(e) => return Err(e.to_string()),
        };
        store.recover_publication()?;
        Ok(store)
    }
    fn path(&self, id: &str) -> Result<PathBuf, String> {
        if id.is_empty() || id.len() > 100 {
            return Err("Saved scene IDs must contain 1–100 UTF-8 bytes".into());
        }
        let key: String = id.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        Ok(self.root.join(format!("{key}.json")))
    }
    /// Native package import only targets an unused scene store.
    pub fn has_scenes(&self) -> Result<bool, String> {
        for entry in fs::read_dir(&self.root).map_err(|e| e.to_string())? {
            let name = entry.map_err(|e| e.to_string())?.file_name();
            let name = name.to_string_lossy();
            if let Some(stem) = name.strip_suffix(".json") {
                if !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
    pub fn save(&self, scene: &Scene) -> Result<(), String> {
        let data = scene.to_json().map_err(|e| e.to_string())?;
        if data.len() > 8 * 1024 * 1024 {
            return Err("Snapshot exceeds 8 MiB".into());
        }
        let path = self.path(&scene.id)?;
        self.write_atomic(path, data.as_bytes())
    }
    fn write_atomic(&self, path: PathBuf, data: &[u8]) -> Result<(), String> {
        let temp = path.with_extension("tmp");
        let result = (|| {
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&temp)?;
            file.write_all(data)?;
            file.sync_all()?;
            drop(file);
            replace_snapshot(&temp, &path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result.map_err(|e: std::io::Error| e.to_string())
    }
    /// Persist job identity and lifecycle before acknowledging or dispatching work.
    pub fn save_jobs(&self, jobs: &Jobs) -> Result<(), String> {
        let data = jobs.to_json().map_err(|e| e.to_string())?;
        if data.len() > 20 * 1024 * 1024 {
            return Err("Job ledger exceeds 20 MiB".into());
        }
        self.write_atomic(self.root.join("jobs.json"), data.as_bytes())
    }
    /// Recover interrupted work without rerunning authoring. Corruption aborts startup.
    pub fn recover_jobs(&self) -> Result<Jobs, String> {
        let file = match File::open(self.root.join("jobs.json")) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Jobs::default()),
            Err(e) => return Err(e.to_string()),
        };
        let mut data = String::new();
        file.take(20 * 1024 * 1024 + 1)
            .read_to_string(&mut data)
            .map_err(|e| e.to_string())?;
        let jobs = Jobs::recover(&data).map_err(|e| e.to_string())?;
        self.save_jobs(&jobs)?;
        Ok(jobs)
    }
    pub fn open(&self, id: &str) -> Result<Scene, String> {
        self.open_optional(id)?
            .ok_or_else(|| "Saved scene not found".into())
    }
    /// Only an absent file means a new scene; corrupt or unreadable state fails closed.
    pub fn open_optional(&self, id: &str) -> Result<Option<Scene>, String> {
        let file = match File::open(self.path(id)?) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let mut data = String::new();
        file.take(8 * 1024 * 1024 + 1)
            .read_to_string(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() > 8 * 1024 * 1024 {
            return Err("Snapshot exceeds 8 MiB".into());
        }
        let scene = Scene::from_json(&data).map_err(|e| e.to_string())?;
        if scene.id != id {
            return Err("Saved scene ID does not match its filename".into());
        }
        Ok(Some(scene))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicationIntent {
    scene: Scene,
    jobs: String,
    entries: Vec<Entry>,
}
impl Store {
    fn read_bounded(&self, name: &str) -> Result<Option<String>, String> {
        let file = match File::open(self.root.join(name)) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let mut data = String::new();
        file.take(32 * 1024 * 1024 + 1)
            .read_to_string(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() > 32 * 1024 * 1024 {
            return Err("Publication data exceeds 32 MiB".into());
        }
        Ok(Some(data))
    }
    pub fn publications(&self) -> Result<Vec<Entry>, String> {
        match self.read_bounded("publications.json")? {
            Some(data) => serde_json::from_str(&data).map_err(|e| e.to_string()),
            None => Ok(Vec::new()),
        }
    }
    /// Persist redo intent before updating any checkpoint. An uncertain outcome requires restart.
    pub fn commit_publication(
        &self,
        scene: &Scene,
        jobs: &Jobs,
        entries: &[Entry],
    ) -> Result<(), String> {
        scene.validate().map_err(|e| e.to_string())?;
        self.path(&scene.id)?;
        if scene.to_json().map_err(|e| e.to_string())?.len() > 8 * 1024 * 1024 {
            return Err("Snapshot exceeds 8 MiB".into());
        }
        let intent = PublicationIntent {
            scene: scene.clone(),
            jobs: jobs.to_json().map_err(|e| e.to_string())?,
            entries: entries.to_vec(),
        };
        let data = serde_json::to_vec(&intent).map_err(|e| e.to_string())?;
        if data.len() > 32 * 1024 * 1024 {
            return Err("Publication exceeds 32 MiB".into());
        }
        self.write_atomic(self.root.join("publication-intent.json"), &data)?;
        self.finish_publication(&intent)
    }
    fn finish_publication(&self, intent: &PublicationIntent) -> Result<(), String> {
        // Validate the entire redo record before touching checkpoints. Recovery also marks
        // unrelated interrupted running jobs failed, never reruns their subprocesses.
        intent.scene.validate().map_err(|e| e.to_string())?;
        let jobs = Jobs::recover(&intent.jobs).map_err(|e| e.to_string())?;
        let receipt = intent.entries.last().ok_or("Missing publication receipt")?;
        if receipt.receipt.scene_id != intent.scene.id
            || receipt.receipt.scene_revision != intent.scene.revision
        {
            return Err("Publication receipt does not match scene".into());
        }
        self.save(&intent.scene)?;
        // Preserve running states during normal commits; startup recover_jobs handles interruption.
        self.write_atomic(self.root.join("jobs.json"), intent.jobs.as_bytes())?;
        let _ = jobs;
        self.write_atomic(
            self.root.join("publications.json"),
            &serde_json::to_vec(&intent.entries).map_err(|e| e.to_string())?,
        )?;
        // Clear redo intent by durable atomic replacement, including on Windows where
        // directory fsync is unavailable. A resurrected old intent cannot overwrite later work.
        self.write_atomic(self.root.join("publication-intent.json"), b"null")
    }
    fn recover_publication(&self) -> Result<(), String> {
        if let Some(data) = self.read_bounded("publication-intent.json")? {
            if data.trim() == "null" {
                self.publications()?;
                return Ok(());
            }
            let intent: PublicationIntent = serde_json::from_str(&data)
                .map_err(|e| format!("Invalid publication intent: {e}"))?;
            self.finish_publication(&intent)?;
        }
        self.publications()?;
        Ok(())
    }
}

/// Flush the replacement's directory after rename on POSIX.
#[cfg(not(windows))]
fn replace_snapshot(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    fs::rename(from, to)?;
    File::open(to.parent().unwrap())?.sync_all()
}

/// Use Windows replacement/write-through semantics; never delete the old snapshot first.
#[cfg(windows)]
fn replace_snapshot(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let source: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), 1 | 8) } == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}
