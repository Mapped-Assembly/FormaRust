//! A private directory of ordinary live archives. The highest complete generation
//! is current. A crash before publication can leave only an ignored temp file.
use super::live::read;
use forma_core::archive::MAX_PACKAGE;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MARKER: &str = ".forma-live-v1";

pub(super) struct Slot {
    root: PathBuf,
    _lock: fs::File,
    generations: Vec<u64>,
}

impl Slot {
    pub(super) fn exists(root: &Path) -> bool {
        root.join(MARKER).is_file()
    }

    pub(super) fn open(root: &Path, create: bool) -> Result<Self> {
        if create && !root.exists() {
            fs::create_dir(root)?;
            fs::File::create_new(root.join(MARKER))?;
        }
        if !fs::symlink_metadata(root)?.is_dir()
            || !fs::symlink_metadata(root.join(MARKER))?.is_file()
        {
            return Err("Expected a local live slot".into());
        }
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.join(MARKER))?;
        fs2::FileExt::try_lock_exclusive(&lock)?;
        let mut generations = Vec::new();
        for file in fs::read_dir(root)? {
            let file = file?;
            let name = file.file_name();
            let Some(number) = name.to_str().and_then(|s| s.strip_suffix(".forma.zip")) else {
                continue;
            };
            if number.len() != 20
                || !number.bytes().all(|n| n.is_ascii_digit())
                || !file.file_type()?.is_file()
            {
                return Err("Unexpected archive in live slot".into());
            }
            generations.push(number.parse()?);
        }
        generations.sort_unstable();
        Ok(Self {
            root: root.into(),
            _lock: lock,
            generations,
        })
    }

    fn path(&self, generation: u64) -> PathBuf {
        self.root.join(format!("{generation:020}.forma.zip"))
    }

    pub(super) fn load(&self, previous: bool) -> Result<Vec<u8>> {
        let generation = self
            .generations
            .iter()
            .rev()
            .nth(usize::from(previous))
            .ok_or("No such live generation")?;
        read(&self.path(*generation), MAX_PACKAGE)
    }

    pub(super) fn publish(&self, bytes: &[u8]) -> Result<()> {
        let next = self
            .generations
            .last()
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("Live slot full")?;
        let mut stage = tempfile::NamedTempFile::new_in(&self.root)?;
        stage.write_all(bytes)?;
        stage.as_file().sync_all()?;
        if read(stage.path(), MAX_PACKAGE)? != bytes {
            return Err("Live slot readback mismatch".into());
        }
        stage.persist_noclobber(self.path(next))?;
        // Publication has committed. A cleanup failure must not report a rollback.
        #[cfg(unix)]
        if fs::File::open(&self.root)
            .and_then(|d| d.sync_all())
            .is_err()
        {
            return Ok(());
        }
        for old in self.generations.iter().rev().skip(1) {
            let _ = fs::remove_file(self.path(*old));
        }
        Ok(())
    }
}
