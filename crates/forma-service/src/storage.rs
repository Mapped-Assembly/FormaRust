//! Single-process durable snapshots; atomic rename on the supported Linux filesystem.
use forma_core::{jobs::Jobs, Scene};
use fs2::FileExt;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
};

pub struct Store {
    root: PathBuf,
    _lock: File,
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
        Ok(Self { root, _lock: lock })
    }
    fn path(&self, id: &str) -> Result<PathBuf, String> {
        if id.is_empty() || id.len() > 100 {
            return Err("Saved scene IDs must contain 1–100 UTF-8 bytes".into());
        }
        let key: String = id.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        Ok(self.root.join(format!("{key}.json")))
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
            fs::rename(&temp, &path)?;
            File::open(&self.root)?.sync_all()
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
        let mut data = String::new();
        File::open(self.path(id)?)
            .map_err(|e| e.to_string())?
            .take(8 * 1024 * 1024 + 1)
            .read_to_string(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() > 8 * 1024 * 1024 {
            return Err("Snapshot exceeds 8 MiB".into());
        }
        let scene = Scene::from_json(&data).map_err(|e| e.to_string())?;
        if scene.id != id {
            return Err("Saved scene ID does not match its filename".into());
        }
        Ok(scene)
    }
}
