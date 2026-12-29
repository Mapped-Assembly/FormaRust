//! Serialize independent CLI owners on a stable lock, never the replaced journal inode.
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

pub fn run(dir: &Path, schedule: bool) -> Result<(), Box<dyn std::error::Error>> {
    let name = if schedule { "schedule" } else { "inventory" };
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    fs::create_dir_all(dir)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .read(true)
        .open(dir.join(format!("{name}.lock")))?;
    fs2::FileExt::lock_exclusive(&lock)?;
    let path = dir.join(format!("{name}.json"));
    let saved = match fs::read_to_string(&path) {
        Ok(text) if text.is_empty() => return Err("Empty journal".into()),
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let mut reply = if schedule {
        forma_core::factory::schedule::run(&saved, &input)
    } else {
        forma_core::factory::inventory::run(&saved, &input)
    };
    if let Some(serde_json::Value::String(next)) =
        reply.as_object_mut().unwrap().remove("checkpoint")
    {
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(next.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(&path)?;
        #[cfg(unix)]
        fs::File::open(dir)?.sync_all()?;
    }
    println!("{reply}");
    Ok(())
}
