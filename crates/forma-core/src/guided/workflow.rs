//! Compile the selected scope into isolated tasks and compose their accepted answers.
use super::{
    assembly::{self, Part},
    hash,
    mechanical::{list, object},
    registry::{Registry, INSTRUCTIONS},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug)]
enum Work {
    Select,
    Context(String),
    Component(usize),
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
    plan: Value,
    blocked: Vec<String>,
}

impl Workflow {
    pub fn new(id: &str, brief: &str) -> Result<Self, String> {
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
            parts: assembly::components(brief)?,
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
            !self.done.contains_key(&t.key) && t.requires.iter().all(|k| self.done.contains_key(k))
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
                if part.sizes().is_none() {
                    self.blocked.push(format!(
                        "{}: missing width, height or thickness in mm",
                        part.name
                    ));
                    continue;
                }
                self.add(format!("component/{}",part.name),vec![format!("context/{name}")],Work::Component(i),
                    json!({"kind":"author_artifact","domain":name,
                       "instructions":"Extract this component's exact dimensions in mm and its material. Use only the material name. Follow the named axes.",
                       "inputs":{"component":part.name,"specification":part.spec,"context_sha256":hash(answer)},
                       "response_schema":Part::schema()}));
            }
        }
        Ok(())
    }

    pub fn accept(&mut self, value: &Value) -> Result<(), String> {
        let task = self.ready().ok_or("No pending task")?;
        let key = task.key.clone();
        match &task.work {
            Work::Select => self.select(value)?,
            Work::Context(domain) => self.context(&domain.clone(), value)?,
            Work::Component(i) => self.parts[*i].validate(value)?,
        }
        self.done.insert(key, value.clone());
        Ok(())
    }

    pub fn describe(&self, turn: &mut Value) {
        turn["schema_version"] = json!("rust-guided-v2");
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
            if let Some(answers) = answers {
                let artifact = assembly::compose(
                    self.project["product_id"].as_str().unwrap(),
                    &self.parts,
                    &answers,
                );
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
