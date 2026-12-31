//! Live EcoIR projects use the same bounded archive as mechanical checkpoints.
//! Reopening rebuilds the paired inventories from pinned inputs. Saved ledgers
//! can only corroborate that calculation, never supply water or acceptance.
use crate::{
    archive,
    eco::RetentionRun,
    execution::live::{check_html_metadata, Files},
    physics::verify_asset,
    Error,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// The entire input inventory of a paired moisture project.
pub const INPUTS: [&str; 3] = ["project.json", "retention.json", "scene.json"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    schema_id: String,
    acceptance: String,
    requires: [String; 1],
    scenario: String,
    inputs_sha256: Pins,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pins {
    #[serde(rename = "retention.json")]
    retention: String,
    #[serde(rename = "scene.json")]
    scene: String,
}

fn invalid(message: &str) -> Error {
    Error::new("ECO_INVALID", "study", message)
}

/// A portable study with a single selected acceptance case and all sensitivity
/// cases advancing together on the same daily clock.
pub struct Study {
    inputs: Files,
    run: RetentionRun,
    selected: usize,
    target: Value,
}

impl Study {
    /// Bind the exact project, scene and EcoIR inputs at day zero.
    pub fn new(files: Files) -> Result<Self, Error> {
        if files.len() != INPUTS.len()
            || INPUTS.iter().any(|key| !files.contains_key(*key))
            || files.values().any(|bytes| bytes.len() > archive::MAX_FILE)
        {
            return Err(invalid("Missing, unlisted or oversized study input"));
        }
        for bytes in files.values() {
            check_html_metadata(bytes)?;
        }
        let project: Project = serde_json::from_slice(&files["project.json"])
            .map_err(|_| invalid("Invalid study project"))?;
        if project.schema_id != "forma.workcell-project/1"
            || project.acceptance != "retention_gain"
            || project.requires != ["eco.retention"]
        {
            return Err(invalid(
                "Expected an eco.retention project with retention_gain acceptance",
            ));
        }
        verify_asset(
            "retention.json",
            &files["retention.json"],
            &project.inputs_sha256.retention,
        )?;
        verify_asset(
            "scene.json",
            &files["scene.json"],
            &project.inputs_sha256.scene,
        )?;
        let text = |key: &str| {
            std::str::from_utf8(&files[key]).map_err(|_| invalid("Expected UTF-8 study input"))
        };
        let run = RetentionRun::from_json(text("retention.json")?, text("scene.json")?)?;
        let model = run.model();
        let selected = model
            .covers
            .iter()
            .position(|cover| cover.id == project.scenario)
            .ok_or_else(|| invalid("Unknown acceptance scenario"))?;
        let scene = run
            .document()
            .scene
            .as_ref()
            .expect("validated scene binding");
        let target = json!({
            "world_id":scene.id, "run_id":run.document().id,
            "scene_id":scene.id, "scene_revision":scene.revision,
            "instance_id":model.medium_instance_id, "source_digest":model.medium_source_digest,
            "configuration_sha256":format!("{:x}", Sha256::digest(&files["project.json"])),
            "scenario":project.scenario
        });
        Ok(Self {
            inputs: files,
            run,
            selected,
            target,
        })
    }

    /// Apply up to the requested number of complete physical days.
    pub fn advance(&mut self, steps: u64) -> Result<(), Error> {
        self.run.advance(steps)
    }

    /// Current runtime state. Both the decision and full EcoIR evidence remain
    /// null until the final day, including when a case crosses the target early.
    pub fn snapshot(&self) -> Value {
        let tick = self.run.tick();
        let complete = tick == self.run.days();
        let mut state = json!({
            "profile":"eco-retention/1", "engine":"EcoIR", "target":self.target,
            "tick":tick, "runtime_revision":tick,
            "status":if complete { "waiting_for_action" } else { "running" },
            "requests":[], "receipts":[], "lineage":[],
            "feedback":{"time_s":tick * 86_400,"positions":{},"observations":{}},
            "accepted":self.run.accepted(self.selected)
        });
        state["study"] = self.run.snapshot();
        state["result"] = if complete {
            self.run.result().expect("complete study")
        } else {
            Value::Null
        };
        state
    }

    fn encoded_state(&self) -> Result<Vec<u8>, Error> {
        serde_json::to_vec(&self.snapshot()).map_err(|_| invalid("Cannot encode study checkpoint"))
    }

    /// Save original inputs and current evidence with the shared ZIP manifest.
    pub fn save(&self) -> Result<Vec<u8>, Error> {
        let mut files = self.inputs.clone();
        let state = self.encoded_state()?;
        check_html_metadata(&state)?;
        archive::add(&mut files, "run.json".into(), state).map_err(|e| invalid(&e))?;
        archive::encode(files, "forma.scene-package/2").map_err(|e| invalid(&e))
    }

    /// Verify the canonical snapshot against a fresh calculation before resuming.
    /// Only the bounded day count is read from the untrusted checkpoint.
    pub fn from_files(files: &Files) -> Result<Self, Error> {
        #[derive(Deserialize)]
        struct Clock {
            tick: u64,
        }
        if files.len() != INPUTS.len() + 1
            || files.values().any(|bytes| bytes.len() > archive::MAX_FILE)
        {
            return Err(invalid("Invalid study checkpoint inventory"));
        }
        let mut inputs = files.clone();
        let state = inputs
            .remove("run.json")
            .ok_or_else(|| invalid("Missing study checkpoint"))?;
        check_html_metadata(&state)?;
        let clock: Clock =
            serde_json::from_slice(&state).map_err(|_| invalid("Invalid study clock"))?;
        let mut study = Self::new(inputs)?;
        if clock.tick > study.run.days() {
            return Err(invalid("Study clock exceeds prescribed forcing"));
        }
        study.advance(clock.tick)?;
        if state != study.encoded_state()? {
            return Err(invalid("Study checkpoint differs from recomputed evidence"));
        }
        Ok(study)
    }
}
