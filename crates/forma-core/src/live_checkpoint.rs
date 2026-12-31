//! Select a runtime only after validating the portable archive inventory.
//! No host can supply a profile override or fall back from a rejected study.
use crate::{
    archive,
    execution::live::{Cursor, Files},
    study::Study,
    Error,
};

/// Checked state awaiting installation in a host. Mechanical checkpoints still
/// require reconstruction and verification against the host's compiled model.
pub enum LiveCheckpoint {
    /// Interactive machine or autonomous program.
    Machine(Box<Cursor>),
    /// Paired material study reconstructed from its immutable inputs.
    Study(Box<Study>),
}

impl LiveCheckpoint {
    /// Decode once, applying the stricter metadata boundary for offline exports.
    pub fn read(bytes: &[u8], html: bool) -> Result<(Files, Self), Error> {
        let mut files = archive::decode(bytes, "forma.scene-package/2")
            .map_err(|s| Error::new("LIVE_CHECKPOINT", "archive", &s))?;
        if files.contains_key("project.json") && !files.contains_key("machine-package.json") {
            let study = Study::from_files(&files)?;
            files.remove("run.json");
            Ok((files, Self::Study(Box::new(study))))
        } else {
            let (files, cursor) = Cursor::from_files(files, html)?;
            Ok((files, Self::Machine(Box::new(cursor))))
        }
    }
}
