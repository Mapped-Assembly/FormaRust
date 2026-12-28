//! Shared feature replay and dispatch for filesystem and browser storage.
use super::{digest, Motion, Outcome, Run};
use crate::guided::cad::catalog::Part;
use crate::guided::cad::turning::Carousel;
use crate::guided::cad::{constraints::Assembly, frame::Frame};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Attempt {
    task: String,
    model: String,
    outcome: Outcome,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Resize {
    parent_frame_sha256: String,
    component: String,
    axis: String,
    mm: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
/// Canonical receipts for a sequence of feature calls.
pub struct Journal {
    /// Digest of the accepted design.
    pub source_sha256: String,
    attempts: Vec<Attempt>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    edits: Vec<Resize>,
    /// Digests in assembly order.
    pub files: Vec<String>,
    /// Digest of the final assembly, if built.
    pub assembly_sha256: Option<String>,
}

/// Supported geometric constraints.
pub enum Planner {
    /// Aligned window stack.
    Stack(Frame),
    /// General face mates.
    Constraints(Assembly),
    /// Coaxial turned blanks and patterned tools.
    Carousel(Carousel),
    /// Single catalog component.
    Part(Box<Part>),
}

impl Planner {
    /// Select the same feature solver for native generation and browser replay.
    pub fn for_motion(run: &Run, motion: Motion) -> std::result::Result<Self, String> {
        if motion == Motion::Part {
            Ok(Self::Part(Box::new(Part::new(run)?)))
        } else if motion == Motion::Carousel {
            Ok(Self::Carousel(Carousel::new(run)?))
        } else {
            Ok(Self::Constraints(Assembly::new(run)?))
        }
    }
    fn format(&self) -> &'static str {
        match self {
            Self::Stack(_) => "forma.window-stack-v1",
            Self::Constraints(_) => "forma.constraints-v1",
            Self::Carousel(_) => "forma.carousel-v1",
            Self::Part(_) => "forma.catalog-v1",
        }
    }
    /// Next feature request.
    pub fn pending(&self) -> Option<Value> {
        match self {
            Self::Stack(p) => p.pending(),
            Self::Constraints(p) => p.pending(),
            Self::Carousel(p) => p.pending(),
            Self::Part(p) => p.pending(),
        }
    }
    fn accept(&mut self, a: &Value) -> std::result::Result<Value, String> {
        match self {
            Self::Stack(p) => p.accept(a),
            Self::Constraints(p) => p.accept(a),
            Self::Carousel(p) => p.accept(a),
            Self::Part(p) => p.accept(a),
        }
    }
    /// Serialize a single accepted part.
    pub fn step(&self, i: usize) -> std::result::Result<String, String> {
        match self {
            Self::Stack(p) => p.step(i),
            Self::Constraints(p) => p.step(i),
            Self::Carousel(p) => p.step(i),
            Self::Part(p) => p.step(i),
        }
    }
    /// Combine STEP bodies after solving mates.
    pub fn assemble(&self, files: &[String]) -> std::result::Result<String, String> {
        match self {
            Self::Stack(p) => p.assemble(files),
            Self::Constraints(p) => p.assemble(files),
            Self::Carousel(p) => p.assemble(files),
            Self::Part(p) => p.assemble(files),
        }
    }
}

/// Replayable feature-solving state.
pub struct Session {
    /// Active placement solver.
    pub frame: Planner,
    /// Attempts and STEP hashes.
    pub journal: Journal,
    /// Validated placements.
    pub accepted: Vec<Value>,
    /// Current task errors.
    pub findings: Vec<String>,
    /// Maximum attempts per feature.
    pub limit: usize,
}

impl Session {
    fn record(&mut self, outcome: &Outcome) {
        match outcome {
            Outcome::Answer(a) => match self.frame.accept(a) {
                Ok(placed) => {
                    self.accepted.push(placed);
                    self.findings.clear();
                }
                Err(msg) => self.findings.push(msg),
            },
            _ => self
                .findings
                .push(format!("No valid feature answer: {outcome:?}")),
        }
    }

    /// Serialize a journal with derived results.
    pub fn snapshot(&self) -> Result<Value> {
        Ok(json!({"format":self.frame.format(),"state":self.journal,
            "sha256":digest(&serde_json::to_vec(&self.journal)?),
            "accepted":self.accepted,"findings":self.findings,
            "remaining_attempts":self.limit-self.findings.len(),
            "next":self.frame.pending(),"complete":self.journal.assembly_sha256.is_some()}))
    }

    /// Replay a saved journal or start from accepted specifications.
    pub fn restore(run: &Run, saved: Option<Value>, frame: Planner) -> Result<Self> {
        let turn = run.turn();
        let mut session = Self {
            frame,
            accepted: vec![],
            findings: vec![],
            limit: turn["continuation"]["state"]["max_attempts"]
                .as_u64()
                .unwrap() as usize,
            journal: Journal {
                source_sha256: turn["continuation"]["sha256"].as_str().unwrap().into(),
                attempts: vec![],
                edits: vec![],
                files: vec![],
                assembly_sha256: None,
            },
        };
        if let Some(saved) = saved {
            if saved["format"] != session.frame.format() {
                return Err("Different assembly profile. Use a fresh directory.".into());
            }
            let journal: Journal = serde_json::from_value(saved["state"].clone())?;
            if journal.source_sha256 != session.journal.source_sha256 {
                return Err("Different source journal".into());
            }
            session.replay(journal)?;
            if session.journal.files.len() > session.accepted.len() || session.snapshot()? != saved
            {
                return Err("Damaged frame checkpoint".into());
            }
        }
        Ok(session)
    }

    fn replay(&mut self, journal: Journal) -> Result<()> {
        for edit in &journal.edits {
            let Planner::Constraints(assembly) = &mut self.frame else {
                return Err("Stock edits require face mates".into());
            };
            assembly.resize(&edit.component, &edit.axis, edit.mm)?;
        }
        for a in &journal.attempts {
            let action = self.frame.pending().ok_or("Attempt after completion")?;
            if action["task_id"] != a.task || self.findings.len() >= self.limit {
                return Err("Invalid feature history".into());
            }
            self.record(&a.outcome);
        }
        if !journal.edits.is_empty() && self.frame.pending().is_some() {
            return Err("Edit invalidates an accepted feature or mate".into());
        }
        self.journal = journal;
        Ok(())
    }

    /// Branch a verified completed assembly without rewriting model responses.
    pub fn resize(self, run: &Run, component: &str, axis: &str, mm: f64) -> Result<Self> {
        let mut next = Self::restore(run, None, Planner::Constraints(Assembly::new(run)?))?;
        let mut journal = self.journal;
        if journal.source_sha256 != next.journal.source_sha256
            || journal.assembly_sha256.is_none()
            || self.frame.pending().is_some()
        {
            return Err("Expected a completed assembly for this source".into());
        }
        let parent_frame_sha256 = digest(&serde_json::to_vec(&journal)?);
        journal.edits.push(Resize {
            parent_frame_sha256,
            component: component.into(),
            axis: axis.into(),
            mm,
        });
        journal.files.clear();
        journal.assembly_sha256 = None;
        next.replay(journal)?;
        Ok(next)
    }

    /// Reserve the pending feature before invoking the model.
    pub fn reserve(&mut self, task: String, model: &str) {
        self.journal.attempts.push(Attempt {
            task,
            model: model.into(),
            outcome: Outcome::Interrupted,
        });
        self.record(&Outcome::Interrupted);
    }
    /// Resolve one reserved call.
    pub fn resolve(&mut self, reply: Outcome) {
        self.findings.pop();
        self.record(&reply);
        self.journal.attempts.last_mut().unwrap().outcome = reply;
    }
}
