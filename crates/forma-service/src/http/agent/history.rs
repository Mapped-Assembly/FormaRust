//! Only persist the public workspace projection. Archived sessions never own a process.
use super::*;
use std::io::Write;

fn root() -> Option<PathBuf> {
    std::env::var_os("FORMA_AGENT_HISTORY")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

pub(super) struct History {
    folder: PathBuf,
    created: u64,
    written: usize,
}

impl History {
    pub(super) fn create(id: &str) -> io::Result<Option<Self>> {
        let Some(root) = root() else { return Ok(None) };
        fs::create_dir_all(&root)?;
        let folder = root.join(id);
        fs::create_dir(&folder)?;
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        Ok(Some(Self {
            folder,
            created,
            written: 0,
        }))
    }
}

impl Run {
    pub(super) fn checkpoint(&mut self) -> io::Result<()> {
        let Some(history) = &self.history else {
            return Ok(());
        };
        if history.written == self.events.len() && self.active() {
            return Ok(());
        }
        // Replace atomically so a crash cannot expose a partial event or claim success.
        let mut snapshot = self.snapshot(0);
        snapshot["created"] = json!(history.created);
        snapshot["archived"] = json!(true);
        if self.active() {
            snapshot["status"] = json!("interrupted");
            snapshot["pending"] = Value::Null;
        }
        save(&history.folder, "session.json", &snapshot)?;
        if history.written == 0 || !self.active() {
            save(
                &history.folder,
                "summary.json",
                &json!({
                    "version":1,"session_id":self.id,"archived":true,"created":history.created,
                    "objective":self.events[0]["objective"],"status":snapshot["status"]
                }),
            )?;
        }
        self.history.as_mut().unwrap().written = self.events.len();
        Ok(())
    }
}

fn save(folder: &std::path::Path, name: &str, value: &Value) -> io::Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
    {
        let mut writer = io::BufWriter::new(&mut temp);
        serde_json::to_writer(&mut writer, value)?;
        writer.flush()?;
    }
    temp.persist(folder.join(name))?;
    Ok(())
}

fn read(path: &std::path::Path, summary: bool) -> Option<Value> {
    let name = path.file_name()?.to_str()?;
    if uuid::Uuid::parse_str(name).ok()?.to_string() != name || path.is_symlink() {
        return None;
    }
    let file = path.join(if summary {
        "summary.json"
    } else {
        "session.json"
    });
    if file.is_symlink() {
        return None;
    }
    let value: Value = serde_json::from_reader(BufReader::new(File::open(file).ok()?)).ok()?;
    (value["session_id"] == name
        && value["version"] == 1
        && value["archived"] == true
        && (summary || value["events"].is_array()))
    .then_some(value)
}

pub(in crate::http) async fn list(State(state): State<AppState>) -> ApiResult {
    let active = state
        .agent
        .lock()
        .map_err(|_| poisoned())?
        .as_ref()
        .filter(|r| r.active())
        .map(|r| r.id.clone());
    let mut rows = Vec::new();
    if let Some(root) = root() {
        if root.exists() {
            for entry in fs::read_dir(root)
                .map_err(|_| conflict("Workspace history unavailable"))?
                .flatten()
            {
                if let Some(item) = read(&entry.path(), true) {
                    if item["session_id"].as_str() == active.as_deref() {
                        continue;
                    }
                    rows.push(
                        json!({"session_id":item["session_id"],"created":item["created"],
                        "objective":item["objective"],"status":item["status"]}),
                    );
                }
            }
        }
    }
    rows.sort_by_key(|v| std::cmp::Reverse(v["created"].as_u64()));
    Ok(Json(json!({"enabled":root().is_some(),"sessions":rows})))
}

pub(in crate::http) async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult {
    if state
        .agent
        .lock()
        .map_err(|_| poisoned())?
        .as_ref()
        .is_some_and(|r| r.active() && r.id == id)
    {
        return Err(conflict("Use the live session for this attempt"));
    }
    let missing = || {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "ARCHIVE_NOT_FOUND",
            "id",
            "No recorded session",
        )
    };
    let uuid = uuid::Uuid::parse_str(&id).map_err(|_| missing())?;
    let folder = root().ok_or_else(missing)?.join(uuid.to_string());
    Ok(Json(read(&folder, false).ok_or_else(missing)?))
}
