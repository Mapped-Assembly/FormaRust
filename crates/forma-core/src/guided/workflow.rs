//! Compile the selected scope into isolated tasks and compose their accepted answers.
use super::{
    assembly::{self, Part},
    cad::Component,
    decomposition, hash,
    mechanical::{list, object},
    refinement,
    registry::{Registry, INSTRUCTIONS},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug)]
enum Work {
    Select,
    Context(String),
    Decompose,
    Component(usize),
    NeedsInput,
    Waiting(usize),
    Refine,
}

#[derive(Debug)]
struct Task {
    key: String,
    requires: Vec<String>,
    work: Work,
    action: Value,
}

#[derive(Debug)]
pub(super) struct Workflow {
    project: Value,
    tasks: Vec<Task>,
    done: BTreeMap<String, Value>,
    parts: Vec<Part>,
    decompose: bool,
    refine: bool,
    assumptions: BTreeMap<String, Value>,
    plan: Value,
    blocked: Vec<String>,
}

impl Workflow {
    // The same resolved values used to compose MechanicalIR, including
    // immutable dimensions that were omitted from a refinement response.
    pub(super) fn cad_inputs(&self) -> Result<Vec<Component>, String> {
        if self.parts.is_empty() {
            return Err("No mechanical components to export".into());
        }
        self.parts
            .iter()
            .map(|part| {
                let answer = self
                    .done
                    .get(&format!("component/{}", part.name))
                    .ok_or_else(|| format!("Missing specification for {}", part.name))?;
                let dimensions_mm = ["width", "height", "thickness"]
                    .map(|axis| answer["dimensions_mm"][axis].as_f64().unwrap());
                Ok(Component {
                    id: part.name.clone(),
                    supports: part.parents.clone(),
                    material: answer["material"].as_str().unwrap().to_owned(),
                    dimensions_mm,
                    assumptions: self
                        .assumptions
                        .get(&part.name)
                        .cloned()
                        .unwrap_or(Value::Null),
                })
            })
            .collect()
    }

    pub fn new(id: &str, brief: &str, decompose: bool, refine: bool) -> Result<Self, String> {
        let registry = Registry::native();
        let project = registry.prepare(&json!({"product_id":id,"brief":brief}))?["project"].clone();
        let scope_map = registry
            .catalog()
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, p)| (name, &p["any_scope"]))
            .collect::<BTreeMap<_, _>>();
        let mut flow = Self {
            project,
            tasks: vec![],
            done: BTreeMap::new(),
            decompose,
            refine,
            assumptions: BTreeMap::new(),
            parts: if decompose {
                vec![]
            } else {
                assembly::components(brief)?
            },
            plan: Value::Null,
            blocked: vec![],
        };
        let select = json!({"kind":"select_domains","instructions":INSTRUCTIONS,
            "inputs":{"brief":brief,"domains_by_scope":scope_map},
            "response_schema":registry.schema(false)});
        flow.add("select_domains".into(), vec![], Work::Select, select);
        Ok(flow)
    }

    fn add(&mut self, key: String, requires: Vec<String>, work: Work, mut action: Value) {
        action["task_id"] = json!(key);
        action["depends_on"] = json!(requires);
        action["can_defer"] = json!(false);
        action["action_id"] = json!(hash(&(&self.project, Registry::native().digest(), &action)));
        self.tasks.push(Task {
            key,
            requires,
            work,
            action,
        });
    }

    fn ready(&self) -> Option<&Task> {
        self.tasks.iter().find(|t| {
            !matches!(t.work, Work::NeedsInput | Work::Waiting(_))
                && !self.done.contains_key(&t.key)
                && t.requires.iter().all(|k| self.done.contains_key(k))
        })
    }

    pub fn pending(&self) -> Option<&Value> {
        self.ready().map(|t| &t.action)
    }

    fn select(&mut self, answer: &Value) -> Result<(), String> {
        let registry = Registry::native();
        let mut decision = answer.clone();
        let d = decision
            .as_object_mut()
            .ok_or("Expected scope and reasons")?;
        for (name, value) in [
            ("registry_sha256", registry.digest().to_string()),
            ("request_sha256", hash(&self.project)),
        ] {
            d.entry(name).or_insert(json!(value));
        }
        let plan = registry.apply(&self.project, &decision)?;
        if self.project["brief"]
            .as_str()
            .unwrap()
            .lines()
            .any(|s| s.trim().starts_with("Component "))
            && plan["scope"]["physical_structure"] != true
        {
            return Err(
                "The declared components require physical_structure and a mechanical reason."
                    .into(),
            );
        }
        for domain in plan["tasks"].as_array().unwrap() {
            let name = domain["domain"].as_str().unwrap();
            if !domain["unresolved_dependencies"]
                .as_array()
                .unwrap()
                .is_empty()
            {
                self.blocked
                    .push(format!("{name}: provider or dependency unavailable"));
                continue;
            }
            let mut fields = json!({});
            for item in domain["required_context"].as_array().unwrap() {
                let field = item["name"].as_str().unwrap();
                let text = json!({"type":"string","minLength":1});
                fields[field] = if matches!(field, "scope" | "biological_question") {
                    text
                } else {
                    list(text, 32)
                };
            }
            self.add(format!("context/{name}"),vec!["select_domains".into()],Work::Context(name.into()),
                json!({"kind":"provide_context","domain":name,"instructions":"Extract only the requested domain's context. Preserve dimensions and units. Use unknown for missing facts. Do not invent evidence.",
                  "inputs":{"domain":name,"brief":self.project["brief"]},
                  "response_schema":object(json!({"context":object(fields)}))}));
            if name != "mechanical" {
                self.blocked
                    .push(format!("{name}: no local artifact author"));
            }
        }
        self.plan = plan;
        Ok(())
    }

    fn context(&mut self, name: &str, answer: &Value) -> Result<(), String> {
        if answer
            .as_object()
            .is_none_or(|v| v.len() != 1 || !v.contains_key("context"))
        {
            return Err("Supply only context".into());
        }
        Registry::native().validate_context(name, &answer["context"])?;
        let task = self.plan["tasks"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|t| t["domain"] == name)
            .unwrap();
        task["context"] = answer["context"].clone();
        task["missing_inputs"] = json!([]);
        task["status"] = json!("ready");
        if name == "mechanical" {
            if self.decompose {
                // Retain model suggestions in the journal, but never promote
                // unquoted constraints into the mechanical plan.
                let brief = self.project["brief"].as_str().unwrap().to_lowercase();
                for field in [
                    "geometric_requirements",
                    "loads",
                    "manufacturing_constraints",
                ] {
                    let values = task["context"][field].as_array_mut().unwrap();
                    values.retain(|v| brief.contains(&v.as_str().unwrap().trim().to_lowercase()));
                    if values.is_empty() {
                        values.push(json!("unknown"));
                    }
                }
                self.add(
                    "decompose/mechanical".into(),
                    vec!["context/mechanical".into()],
                    Work::Decompose,
                    decomposition::action(self.project["brief"].as_str().unwrap(), self.refine),
                );
                return Ok(());
            }
            // The model may summarize only one part. Preserve every declared
            // specification as the authority for component geometry.
            let declared: Vec<_> = self.project["brief"]
                .as_str()
                .unwrap()
                .lines()
                .map(str::trim)
                .filter(|line| line.starts_with("Component "))
                .collect();
            if !declared.is_empty() {
                task["context"]["geometric_requirements"] = json!(declared);
            }
            for i in 0..self.parts.len() {
                let part = &self.parts[i];
                let mut requires = vec![format!("context/{name}")];
                if self.refine {
                    requires.extend(part.parents.iter().map(|id| format!("component/{id}")));
                }
                if self.refine && (part.sizes().is_none() || refinement::needs_material(&part.spec))
                {
                    self.add(
                        format!("component/{}", part.name),
                        requires,
                        Work::Waiting(i),
                        json!({"kind":"awaiting_supports"}),
                    );
                    continue;
                }
                if part.sizes().is_none() {
                    self.blocked.push(format!(
                        "{}: missing width, height or thickness in mm",
                        part.name
                    ));
                    continue;
                }
                self.add(format!("component/{}",part.name),requires,Work::Component(i),
                    json!({"kind":"author_artifact","domain":name,
                       "instructions":"Extract this component's exact dimensions in mm and its material. Use only the material name. Follow the named axes.",
                       "inputs":{"component":part.name,"specification":part.spec,"context_sha256":hash(answer)},
                       "response_schema":Part::schema()}));
            }
        }
        Ok(())
    }

    fn schedule(&mut self, value: &Value) -> Result<(), String> {
        // Commit the graph only after every node, edge and source has passed validation.
        let parts =
            decomposition::validate(self.project["brief"].as_str().unwrap(), value, self.refine)?;
        let digest = hash(value);
        // Project the accepted source sentences into the plan. A model's
        // summary of the whole project may only describe one component.
        let sources: Vec<_> = value["components"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|node| node.get("source"))
            .collect();
        if !sources.is_empty() {
            if let Some(task) = self.plan["tasks"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|t| t["domain"] == "mechanical")
            {
                task["context"]["geometric_requirements"] = json!(sources);
            }
        }
        for (i, part) in parts.iter().enumerate() {
            let mut requires = vec!["decompose/mechanical".to_string()];
            requires.extend(part.parents.iter().map(|id| format!("component/{id}")));
            if part.sizes().is_none() {
                if self.refine {
                    self.add(
                        format!("component/{}", part.name),
                        requires,
                        Work::Waiting(i),
                        json!({"kind":"awaiting_supports"}),
                    );
                    continue;
                }
                self.add(format!("component/{}",part.name),requires,Work::NeedsInput,
                    json!({"kind":"missing_inputs","component":part.name,"decomposition_sha256":digest}));
                self.blocked.push(format!(
                    "{}: need material and three explicit dimensions in mm",
                    part.name
                ));
                continue;
            }
            self.add(format!("component/{}",part.name),requires,Work::Component(i),
                json!({"kind":"author_artifact","domain":"mechanical",
                    "instructions":"Extract this component's exact dimensions in mm and its material. Use only the material name. Follow the named axes.",
                    "inputs":{"component":part.name,"specification":part.spec,"supports":part.parents,"decomposition_sha256":digest},
                    "response_schema":Part::schema()}));
        }
        self.parts = parts;
        Ok(())
    }

    // Dispatch fully constrained tasks first, preserving the v3 replay
    // order. Bind proposals to exact support values only once they exist.
    fn activate(&mut self) {
        if !self.refine || self.ready().is_some() {
            return;
        }
        for task in &mut self.tasks {
            let Work::Waiting(i) = task.work else {
                continue;
            };
            if !task.requires.iter().all(|k| self.done.contains_key(k)) {
                continue;
            }
            let part = &self.parts[i];
            let node = self
                .done
                .get("decompose/mechanical")
                .map(|g| &g["components"][i])
                .unwrap_or(&Value::Null);
            match refinement::action(
                self.project["brief"].as_str().unwrap(),
                part,
                node,
                &self.done,
            ) {
                Ok(mut action) => {
                    action["task_id"] = json!(task.key);
                    action["depends_on"] = json!(task.requires);
                    action["can_defer"] = json!(false);
                    action["action_id"] =
                        json!(hash(&(&self.project, Registry::native().digest(), &action)));
                    task.action = action;
                    task.work = Work::Refine;
                    break;
                }
                Err(e) => {
                    self.blocked.push(format!("{}: {e}", part.name));
                    task.work = Work::NeedsInput;
                }
            }
        }
    }

    pub fn accept(&mut self, value: &Value) -> Result<(), String> {
        let task = self.ready().ok_or("No pending task")?;
        let key = task.key.clone();
        let mut output = value.clone();
        match &task.work {
            Work::Select => self.select(value)?,
            Work::Context(domain) => self.context(&domain.clone(), value)?,
            Work::Decompose => self.schedule(value)?,
            Work::Refine => {
                let (resolved, record) = refinement::resolve(&task.action, value)?;
                self.assumptions.insert(
                    task.action["inputs"]["component"].as_str().unwrap().into(),
                    record,
                );
                output = resolved;
            }
            Work::Waiting(_) | Work::NeedsInput => {
                return Err("Component requires additional inputs".into())
            }
            Work::Component(i) => self.parts[*i].validate(value)?,
        }
        self.done.insert(key, output);
        self.activate();
        Ok(())
    }

    pub fn describe(&self, turn: &mut Value) {
        turn["schema_version"] = json!(if self.refine {
            "rust-guided-v4"
        } else if self.decompose {
            "rust-guided-v3"
        } else {
            "rust-guided-v2"
        });
        if self.refine {
            turn["assumptions"] = json!(self.assumptions);
        }
        if let Some(graph) = self.done.get("decompose/mechanical") {
            turn["decomposition"] = graph.clone();
        }
        turn["registry_sha256"] = json!(Registry::native().digest());
        turn["plan"] = self.plan.clone();
        turn["tasks"] = json!(self
            .tasks
            .iter()
            .map(
                |t| json!({"task_id":t.key,"action_id":t.action["action_id"],
          "depends_on":t.requires,"accepted_sha256":self.done.get(&t.key).map(hash)})
            )
            .collect::<Vec<_>>());
        turn["blocked"] = json!(self.blocked);
        if self.ready().is_none() {
            let mut unresolved = self.blocked.clone();
            let mut result = json!({"status":"partial","evaluation":"unsupported"});
            let answers: Option<Vec<_>> = self
                .parts
                .iter()
                .map(|p| self.done.get(&format!("component/{}", p.name)))
                .collect();
            for task in &self.tasks {
                if !matches!(task.work, Work::NeedsInput) && !self.done.contains_key(&task.key) {
                    unresolved.push(format!(
                        "{}: waiting for missing component inputs",
                        task.key
                    ));
                }
            }
            if let Some(answers) = answers.filter(|a| !a.is_empty()) {
                let artifact = assembly::compose(
                    self.project["product_id"].as_str().unwrap(),
                    &self.parts,
                    &answers,
                );
                if !self.assumptions.is_empty() {
                    result["assumptions"] = json!(self.assumptions);
                    result["design_status"] = json!("provisional");
                    unresolved.push("Review proposed dimensions, mounting contacts and materials before detailed CAD. Loads and stability have not been verified.".into());
                }
                result["sha256"] = json!(hash(&artifact));
                result["artifact"] = artifact;
                unresolved.push("Concept only. Physical fit and strength are unverified.".into());
            }
            if unresolved.is_empty() {
                unresolved.push("No physical domain selected.".into());
            }
            result["unresolved"] = json!(unresolved);
            turn["result"] = result;
        }
    }
}
