//! Host-independent Studio workflow, geometry and machine compilation.
mod features;
mod package;
mod prompt;
use super::{cad::constraints::Motion, Outcome, Run};
pub use features::{Planner, Session};
pub(crate) use package::compile_bundle;
pub use package::package;
pub use prompt::{constrain, envelope, motion_task, Prompt};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
pub(crate) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

enum Pending {
    Select,
    Guided(String),
    Feature,
}

/// Local Studio state. Only inference is external. Keep checkpoint bytes opaque in JS.
pub struct StudioJob {
    run: Run,
    motion: Option<Motion>,
    choices: usize,
    cad: Option<Session>,
    solids: Vec<String>,
    pending: Option<(Pending, Prompt)>,
}

impl StudioJob {
    /// Start with a natural language brief and optional explicit test profile.
    pub fn start(id: &str, brief: &str, profile: &str) -> Result<Self> {
        if brief.len() > 4096 {
            return Err("Brief exceeds 4096 bytes".into());
        }
        let motion = if profile.is_empty() {
            None
        } else {
            Some(serde_json::from_value(json!(profile))?)
        };
        Ok(Self {
            run: Run::new(id, brief, 4)?,
            motion,
            choices: 0,
            cad: None,
            solids: vec![],
            pending: None,
        })
    }

    /// Persist after reservation and after resolution. A crash spends only that attempt.
    pub fn checkpoint(&self) -> Result<String> {
        let state = json!({"format":"forma.studio-v1","motion":self.motion,"choices":self.choices,
           "source":self.run.turn(),"cad":self.cad.as_ref().map(Session::snapshot).transpose()?,
           "solids":self.solids});
        Ok(json!({"sha256":super::hash(&state),"state":state}).to_string())
    }

    /// Replay accepted decisions, recheck stored STEP bytes and close any interrupted turn.
    pub fn restore(text: &str) -> Result<Self> {
        let saved: Value = serde_json::from_str(text)?;
        let state = &saved["state"];
        if saved["sha256"] != super::hash(state) || state["format"] != "forma.studio-v1" {
            return Err("Damaged Studio checkpoint".into());
        }
        let mut run = Run::restore(&state["source"])?;
        if run.turn() != state["source"] {
            return Err("Inconsistent guided turn".into());
        }
        if let Some(id) = run.inflight().map(str::to_owned) {
            run.finish(&id, Outcome::Interrupted)?;
        }
        let motion: Option<Motion> = serde_json::from_value(state["motion"].clone())?;
        let choices = serde_json::from_value(state["choices"].clone())?;
        let solids: Vec<String> = serde_json::from_value(state["solids"].clone())?;
        let cad = if state["cad"].is_null() {
            if !solids.is_empty() {
                return Err("Missing feature journal".into());
            }
            None
        } else {
            let session = Session::restore(
                &run,
                Some(state["cad"].clone()),
                Planner::for_motion(&run, motion.ok_or("Missing motion")?)?,
            )?;
            if session.accepted.len() != solids.len() || session.journal.files.len() != solids.len()
            {
                return Err("Incomplete STEP journal".into());
            }
            for (i, solid) in solids.iter().enumerate() {
                if session.frame.step(i)? != *solid
                    || digest(solid.as_bytes()) != session.journal.files[i]
                {
                    return Err("Component STEP mismatch".into());
                }
            }
            Some(session)
        };
        Ok(Self {
            run,
            motion,
            choices,
            cad,
            solids,
            pending: None,
        })
    }

    /// Reserve one model request or return the fully compiled in-memory machine.
    pub fn next(&mut self, model: &str) -> Result<Value> {
        if self.pending.is_some() {
            return Err("Resolve the current request first".into());
        }
        let turn = self.run.turn();
        let (stage, action) = match self.motion {
            None => {
                if self.choices >= 4 {
                    return Err("Motion selection exhausted. Revise the brief.".into());
                }
                self.choices += 1;
                (Pending::Select, motion_task(&self.run.journal.brief))
            }
            Some(motion) if !self.run.completed() => {
                if turn["status"] == "exhausted" {
                    return Err(format!(
                        "Attempt budget exhausted for {}. Revise the brief. {}",
                        turn["next_action"]["task_id"], turn["next_action"]["findings"]
                    )
                    .into());
                }
                let mut action = turn["next_action"].clone();
                envelope(motion, &mut action);
                action["findings"] = json!(self.run.model_feedback());
                (Pending::Guided(self.run.begin(model)?), action)
            }
            Some(motion) => {
                if self.cad.is_none() {
                    self.cad = Some(Session::restore(
                        &self.run,
                        None,
                        Planner::for_motion(&self.run, motion)?,
                    )?);
                }
                let session = self.cad.as_mut().unwrap();
                let Some(mut action) = session.frame.pending() else {
                    let bundle = session.frame.assemble(&self.solids)?;
                    let sha = digest(bundle.as_bytes());
                    if session
                        .journal
                        .assembly_sha256
                        .as_ref()
                        .is_some_and(|s| *s != sha)
                    {
                        return Err("Assembly digest mismatch".into());
                    }
                    session.journal.assembly_sha256 = Some(sha);
                    let (_, mut files) = package(session, bundle, motion)?;
                    files.insert("source.json".into(), serde_json::to_string_pretty(&turn)?);
                    files.insert(
                        "frame.json".into(),
                        serde_json::to_string_pretty(&session.snapshot()?)?,
                    );
                    for (i, solid) in self.solids.iter().enumerate() {
                        let id = session.accepted[i]["component"]["id"]
                            .as_str()
                            .ok_or("Missing component ID")?;
                        files.insert(format!("{:03}-{id}.step", i + 1), solid.clone());
                    }
                    return Ok(json!({"files":files}));
                };
                if session.findings.len() >= session.limit {
                    return Err(
                        format!("Feature attempts exhausted. {:?}", session.findings).into(),
                    );
                }
                constrain(motion, session.accepted.len(), &mut action);
                action["findings"] = json!(session.findings);
                session.reserve(
                    action["task_id"].as_str().ok_or("Missing task")?.into(),
                    model,
                );
                (Pending::Feature, action)
            }
        };
        let prompt = Prompt::browser(&action, model);
        let task = action["task_id"].as_str().unwrap_or("motion");
        let payload = json!({"task":task,"request":prompt.request,"findings":action["findings"]});
        self.pending = Some((stage, prompt));
        Ok(payload)
    }

    /// Validate one reply. Generate the just-accepted component immediately.
    pub fn answer(&mut self, raw: &str) -> Result<()> {
        let (which, prompt) = self.pending.take().ok_or("No pending model request")?;
        let outcome = prompt.decode(raw);
        match which {
            Pending::Select => {
                if let Outcome::Answer(value) = outcome {
                    if value["motion"] == "unsupported" {
                        return Err(
                            "Unsupported mechanism. Choose X, rotary, XY, XYC or rigid inspection."
                                .into(),
                        );
                    }
                    self.motion = serde_json::from_value(value["motion"].clone())?;
                }
            }
            Pending::Guided(id) => self.run.finish(&id, outcome)?,
            Pending::Feature => {
                let session = self.cad.as_mut().ok_or("Missing CAD session")?;
                session.resolve(outcome);
                let i = self.solids.len();
                if i < session.accepted.len() {
                    let text = session.frame.step(i)?;
                    session.journal.files.push(digest(text.as_bytes()));
                    self.solids.push(text);
                }
            }
        }
        Ok(())
    }
}

/// Build a single part without inference when the operator has supplied every
/// decision. Route the explicit inputs through normal validation and replay.
pub fn catalog_checkpoint(
    id: &str,
    name: &str,
    material: &str,
    size: [f64; 3],
    bore: f64,
) -> Result<String> {
    let recipe = super::cad::catalog::recipes()
        .into_iter()
        .find(|r| r.name == name)
        .ok_or("Unknown catalog part")?;
    let material = if material.is_empty() {
        recipe.material.as_str()
    } else {
        material
    };
    if !["steel", "aluminum", "brass", "nylon"].contains(&material) {
        return Err("Unsupported material".into());
    }
    if !bore.is_finite() || bore < 0. || (recipe.bore > 0.) != (bore > 0.) {
        return Err("Check the bore for this part".into());
    }
    let [w, h, t] = size;
    let extra = if bore > 0. {
        format!(" with a {bore} mm bore")
    } else {
        String::new()
    };
    let article = if material == "aluminum" { "an" } else { "a" };
    let brief = format!(
        "Build {article} {material} {name} {w} mm wide, {h} mm high and {t} mm thick{extra}."
    );
    let key = name.to_ascii_lowercase().replace(' ', "_");
    let mut job = StudioJob::start(id, &brief, "part")?;
    let answers = [
        json!({"requested":[{"capability":"physical_structure","reason":"Inspect one machined part"}]}),
        json!({"context":{"scope":name,"geometric_requirements":[brief],"loads":["unknown"],"manufacturing_constraints":["unknown"]}}),
        json!({"base_piece":1,"piece_1":{"id":key,"material":material}}),
        json!({"material":material,"dimensions_mm":{"width":w,"height":h,"thickness":t}}),
        json!({"name":name,"bore_mm":bore}),
    ];
    for input in answers {
        let action = job.next("catalog")?;
        if !action["findings"].as_array().is_some_and(Vec::is_empty) {
            return Err(action["findings"].to_string().into());
        }
        job.answer(&input.to_string())?;
    }
    let result = job.next("catalog")?;
    if result.get("files").is_none() {
        return Err(result["findings"].to_string().into());
    }
    job.checkpoint()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_part_dimensions_and_materials() {
        let pulley = |size, bore| catalog_checkpoint("bad_size", "V pulley", "steel", size, bore);
        assert!(pulley([120., 110., 36.], 20.).is_err());
        assert!(pulley([120., 120., 36.], 60.).is_err());
        assert!(pulley([120., 120., 36.], 0.).is_err());
        assert!(pulley([120., 120., 0.], 20.).is_err());
        assert!(
            catalog_checkpoint("bad_pattern", "slotted link", "steel", [50., 48., 12.], 0.)
                .is_err()
        );
        assert!(catalog_checkpoint(
            "bad_material",
            "V pulley",
            "unknown",
            [120., 120., 36.],
            20.
        )
        .is_err());
        assert!(catalog_checkpoint(
            "bad_recipe",
            "threaded pulley",
            "steel",
            [120., 120., 36.],
            20.
        )
        .is_err());
    }

    #[test]
    fn catalog_round_trip() {
        let recipes = super::super::cad::catalog::recipes();
        assert!(recipes.len() >= 20);
        for r in &recipes {
            for scale in [1., 1.5] {
                let checkpoint = catalog_checkpoint(
                    "catalog_test",
                    &r.name,
                    &r.material,
                    r.size.map(|v| v * scale),
                    r.bore * scale,
                )
                .unwrap_or_else(|e| panic!("{} {e}", r.name));
                let mut job = StudioJob::restore(&checkpoint).unwrap();
                let files = job.next("catalog").unwrap();
                assert_eq!(
                    files["files"]["assembly.step"]
                        .as_str()
                        .unwrap()
                        .matches("=MANIFOLD_SOLID_BREP(")
                        .count(),
                    1
                );
            }
        }
    }

    const BRIEF:&str="Design a positioning stage. Use a solid steel bed 240 mm wide, 90 mm high and 14 mm thick. Mount a solid aluminum slider 80 mm wide, 70 mm high and 20 mm thick on the top face of the bed.";

    fn answer(job: &mut StudioJob, task: &str, reply: Value) {
        let step = job.next("test-model").unwrap();
        assert_eq!(step["task"], task, "{step}");
        job.answer(&reply.to_string()).unwrap();
    }

    #[test]
    fn catalog_retries_only_the_rejected_bore_after_restore() {
        let brief =
            "Build a brass hose barb 42 mm wide, 42 mm high and 78 mm thick with a 13 mm bore.";
        let mut job = StudioJob::start("part_retry", brief, "part").unwrap();
        answer(
            &mut job,
            "select_domains",
            json!({"requested":[{"capability":"physical_structure","reason":"part"}]}),
        );
        answer(
            &mut job,
            "context/mechanical",
            json!({"context":{"scope":"hose barb","geometric_requirements":[brief],"loads":["unknown"],"manufacturing_constraints":["unknown"]}}),
        );
        answer(
            &mut job,
            "decompose/mechanical",
            json!({"base_piece":1,"piece_1":{"id":"barb","material":"brass"}}),
        );
        answer(
            &mut job,
            "component/barb",
            json!({"material":"brass","dimensions_mm":{"width":42,"height":42,"thickness":78}}),
        );
        let before = job.run.turn();
        answer(
            &mut job,
            "feature/barb",
            json!({"name":"hose barb","bore_mm":12}),
        );
        assert!(job.solids.is_empty());
        let mut resumed = StudioJob::restore(&job.checkpoint().unwrap()).unwrap();
        let retry = resumed.next("test-model").unwrap();
        assert_eq!(retry["task"], "feature/barb");
        assert_eq!(retry["findings"].as_array().unwrap().len(), 1);
        resumed
            .answer(r#"{"name":"hose barb","bore_mm":13}"#)
            .unwrap();
        let done = resumed.next("test-model").unwrap();
        assert_eq!(before, resumed.run.turn());
        assert!(done["files"]["assembly.step"].is_string());
    }

    #[test]
    fn replays_component_checkpoint_and_detects_forged_step_bytes() {
        let mut job = StudioJob::start("recovery", BRIEF, "").unwrap();
        answer(&mut job, "motion", json!({"motion":"linear"}));
        answer(
            &mut job,
            "select_domains",
            json!({"requested":[{"capability":"physical_structure","reason":"stage"}]}),
        );
        answer(
            &mut job,
            "context/mechanical",
            json!({"context":{"scope":"stage","geometric_requirements":["bed and slider"],"loads":["unknown"],"manufacturing_constraints":["unknown"]}}),
        );
        answer(
            &mut job,
            "decompose/mechanical",
            json!({"base_piece":1,"piece_1":{"id":"bed","material":"steel"},"piece_2":{"id":"slider","material":"aluminum"}}),
        );
        answer(
            &mut job,
            "component/bed",
            json!({"material":"steel","dimensions_mm":{"width":240,"height":90,"thickness":14}}),
        );
        answer(
            &mut job,
            "component/slider",
            json!({"material":"aluminum","dimensions_mm":{"width":80,"height":70,"thickness":20}}),
        );
        answer(&mut job, "feature/bed", json!({"features":[],"mates":{}}));
        let before = job.run.turn();
        assert_eq!(job.next("test-model").unwrap()["task"], "feature/slider");
        assert!(job.next("test-model").is_err());
        let checkpoint = job.checkpoint().unwrap();
        let mut broken: Value = serde_json::from_str(&checkpoint).unwrap();
        broken["state"]["solids"][0] = json!("different STEP");
        broken["sha256"] = json!(super::super::hash(&broken["state"]));
        assert!(StudioJob::restore(&broken.to_string()).is_err());

        let mut again = StudioJob::restore(&checkpoint).unwrap();
        answer(
            &mut again,
            "feature/slider",
            json!({"features":[],"mates":{"bed":{"parent_face":"top","child_face":"bottom"}}}),
        );
        assert_eq!(before, again.run.turn());
        let built = again.next("test-model").unwrap();
        let files = &built["files"];
        let frame: Value = serde_json::from_str(files["frame.json"].as_str().unwrap()).unwrap();
        assert_eq!(frame["state"]["attempts"].as_array().unwrap().len(), 3);
        assert_eq!(frame["state"]["attempts"][1]["outcome"], "interrupted");
        assert_eq!(files["001-bed.step"], job.solids[0]);
        assert!(files["model.xml"]
            .as_str()
            .unwrap()
            .contains("type=\"slide\""));
        let mut reopened = StudioJob::restore(&again.checkpoint().unwrap()).unwrap();
        assert_eq!(built, reopened.next("no model").unwrap());
    }

    #[test]
    fn interrupted_domain_request_preserves_motion_and_debits_one_attempt() {
        let mut job = StudioJob::start("recover", BRIEF, "index").unwrap();
        job.next("local").unwrap();
        let mut resumed = StudioJob::restore(&job.checkpoint().unwrap()).unwrap();
        assert_eq!(resumed.motion, Some(Motion::Index));
        assert_eq!(resumed.run.turn()["remaining_attempts"], 3);
        assert_eq!(resumed.next("local").unwrap()["task"], "select_domains");
    }
}
