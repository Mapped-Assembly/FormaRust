//! OpenForma domain discovery and selection. The catalog describes upstream
//! capabilities. It does not claim that every provider runs inside this host.
use super::hash;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

const FLAGS: [&str; 6] = [
    "physical_structure",
    "mechanical_motion",
    "wiring",
    "electrical_control",
    "fluid_network",
    "biological_experiment",
];

#[derive(Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
struct Project {
    product_id: String,
    brief: String,
    #[serde(default)]
    contexts: BTreeMap<String, BTreeMap<String, Value>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    physical_structure: bool,
    mechanical_motion: bool,
    wiring: bool,
    electrical_control: bool,
    fluid_network: bool,
    biological_experiment: bool,
    #[serde(default)]
    domains: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    request_sha256: String,
    #[serde(default)]
    registry_sha256: Option<String>,
    scope: Scope,
    reasons: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
struct Dependency {
    domain: String,
    relationship: String,
    required: bool,
}

#[derive(Deserialize, Serialize)]
struct Requirement {
    name: String,
    description: String,
    required: bool,
}

#[derive(Deserialize, Serialize)]
struct Provider {
    domain: String,
    any_scope: Vec<String>,
    dependencies: Vec<Dependency>,
    required_context: Vec<Requirement>,
    availability: String,
    #[serde(flatten)]
    metadata: BTreeMap<String, Value>,
}

fn valid_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b))
}

fn context_errors(provider: &Provider, data: &BTreeMap<String, Value>) -> Vec<String> {
    let mut errors = vec![];
    for r in &provider.required_context {
        let Some(v) = data.get(&r.name) else {
            if r.required {
                errors.push(format!("{}: Field required", r.name));
            }
            continue;
        };
        let text = |x: &Value| x.as_str().is_some_and(|s| !s.trim().is_empty());
        let valid = match r.name.as_str() {
            "scope" | "biological_question" => text(v),
            _ => v
                .as_array()
                .is_some_and(|a| !a.is_empty() && a.iter().all(text)),
        };
        if !valid {
            errors.push(format!("{}: Invalid context value", r.name));
        }
    }
    if provider.metadata["provider_id"] == "openforma.native" {
        for key in data.keys() {
            if !provider.required_context.iter().any(|r| r.name == *key) {
                errors.push(format!("{key}: Extra inputs are not permitted"));
            }
        }
    }
    errors
}

/// Ordered provider advertisements, with identity bound to the complete metadata.
pub struct Registry {
    providers: Vec<Provider>,
    catalog: Value,
    digest: String,
}

impl Registry {
    /// Load provider metadata in registration order. No executable code is loaded.
    pub fn from_json(source: &str) -> Result<Self, String> {
        let providers: Vec<Provider> = serde_json::from_str(source).map_err(|e| e.to_string())?;
        let mut catalog = json!({});
        for p in &providers {
            if !valid_name(&p.domain) || !catalog[&p.domain].is_null() {
                return Err(format!("Invalid or duplicate domain {}", p.domain));
            }
            if !matches!(p.availability.as_str(), "available" | "unavailable")
                || p.dependencies
                    .iter()
                    .any(|d| !valid_name(&d.domain) || d.relationship.trim().is_empty())
                || p.any_scope.iter().any(|f| !FLAGS.contains(&f.as_str()))
            {
                return Err(format!("Invalid provider declaration for {}", p.domain));
            }
            for key in ["ir_type", "owner", "provider_id", "provider_version"] {
                if p.metadata
                    .get(key)
                    .and_then(Value::as_str)
                    .is_none_or(|s| s.trim().is_empty())
                {
                    return Err(format!("Missing {key}"));
                }
            }
            let mut required = BTreeSet::new();
            if p.required_context
                .iter()
                .any(|r| r.name.trim().is_empty() || !required.insert(&r.name))
            {
                return Err("Invalid or duplicate context requirement".into());
            }
            let mut names = BTreeSet::new();
            let schemas = p
                .metadata
                .get("schemas")
                .and_then(Value::as_array)
                .ok_or("Missing provider schemas")?;
            if (p.metadata.get("validation") == Some(&Value::Bool(true)) && schemas.is_empty())
                || schemas.iter().any(|s| {
                    s["schema_id"]
                        .as_str()
                        .is_none_or(|id| id.is_empty() || !names.insert(id))
                        || s["versions"].as_array().is_none_or(Vec::is_empty)
                })
            {
                return Err("Missing or duplicate provider schema".into());
            }
            catalog[&p.domain] = json!(p);
        }
        Ok(Self {
            digest: hash(&catalog),
            catalog,
            providers,
        })
    }

    /// The pinned catalog exported from OpenForma's create_registry().
    pub fn native() -> &'static Self {
        static DEFAULT: OnceLock<Registry> = OnceLock::new();
        DEFAULT.get_or_init(|| {
            Self::from_json(include_str!("domains.json")).expect("checked-in OpenForma registry")
        })
    }

    /// Complete OpenForma metadata keyed by domain.
    pub fn catalog(&self) -> &Value {
        &self.catalog
    }

    /// Canonical digest used for selection and resume.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    fn project(&self, raw: &Value) -> Result<Value, String> {
        let mut p: Project = serde_json::from_value(raw.clone()).map_err(|e| e.to_string())?;
        p.product_id = p.product_id.trim().to_owned();
        p.brief = p.brief.trim().to_owned();
        if p.product_id.is_empty() || p.brief.is_empty() || p.brief.chars().count() > 12000 {
            return Err("Expected a project ID and 1–12000 character brief".into());
        }
        if p.contexts.keys().any(|k| self.catalog[k].is_null()) {
            return Err("Unknown context domain".into());
        }
        Ok(json!(p))
    }

    /// Prepare the digest-bound project and capability handoff for an agent.
    pub fn prepare(&self, project: &Value) -> Result<Value, String> {
        let p = self.project(project)?;
        Ok(
            json!({"format":"forma.domain-selection-request","schema_version":"1.0","status":"awaiting_selection",
            "request_sha256":hash(&p),"project":p,"registry_sha256":self.digest,"domains":self.catalog,
            "instructions":INSTRUCTIONS,"decision_schema":self.schema(true),"submit_operation":"plan"}),
        )
    }

    pub(super) fn schema(&self, with_hashes: bool) -> Value {
        let mut flags = json!({});
        let mut reasons = json!({});
        for name in FLAGS {
            flags[name] = json!({"type":"boolean"});
        }
        for p in &self.providers {
            reasons[&p.domain] = json!({"type":"string","minLength":1});
        }
        flags["domains"] = json!({"type":"array","items":{"type":"string","enum":self.providers.iter().map(|p|&p.domain).collect::<Vec<_>>()}});
        let mut root = json!({"type":"object","additionalProperties":false,"required":["scope","reasons"],"properties":{
            "scope":{"type":"object","additionalProperties":false,"required":FLAGS,"properties":flags},
            "reasons":{"type":"object","additionalProperties":false,"properties":reasons}
        }});
        if with_hashes {
            root["required"] = json!(["scope", "reasons", "request_sha256"]);
            for key in ["request_sha256", "registry_sha256"] {
                root["properties"][key] = json!({"type":"string","pattern":"^[0-9a-f]{64}$"});
            }
        }
        root
    }

    /// Check a newly submitted private context without changing the project
    /// or rewriting the digest on the original selection decision.
    pub(super) fn validate_context(&self, domain: &str, context: &Value) -> Result<(), String> {
        let p = self
            .providers
            .iter()
            .find(|p| p.domain == domain)
            .ok_or("Unknown provider")?;
        let errors = context_errors(
            p,
            &serde_json::from_value(context.clone()).map_err(|e| e.to_string())?,
        );
        if !errors.is_empty() {
            return Err(errors.join(", "));
        }
        Ok(())
    }

    /// Bind an untrusted decision to the project, close required dependencies,
    /// and preserve blocked work and its reasons in registration order.
    pub fn apply(&self, project: &Value, decision: &Value) -> Result<Value, String> {
        let p = self.project(project)?;
        let d: Decision = serde_json::from_value(decision.clone()).map_err(|e| e.to_string())?;
        if d.request_sha256 != hash(&p) {
            return Err("Selection inputs changed".into());
        }
        if (d.registry_sha256.is_some() || !d.scope.domains.is_empty())
            && d.registry_sha256.as_deref() != Some(self.digest())
        {
            return Err("Domain registry changed or missing digest".into());
        }
        let scope = json!(d.scope);
        let mut selected = BTreeSet::new();
        for name in &d.scope.domains {
            if self.catalog[name].is_null() {
                return Err(format!("Unknown domain {name}"));
            }
            selected.insert(name.as_str());
        }
        for provider in &self.providers {
            if provider.any_scope.iter().any(|f| scope[f] == true) {
                selected.insert(provider.domain.as_str());
            }
        }
        loop {
            let count = selected.len();
            for provider in &self.providers {
                if selected.contains(provider.domain.as_str()) {
                    for dep in &provider.dependencies {
                        if dep.required && !self.catalog[&dep.domain].is_null() {
                            selected.insert(&dep.domain);
                        }
                    }
                }
            }
            if selected.len() == count {
                break;
            }
        }
        if !selected
            .iter()
            .copied()
            .eq(d.reasons.keys().map(String::as_str))
            || d.reasons.values().any(|r| r.trim().is_empty())
        {
            return Err(format!(
                "Supply one nonempty reason per selected domain, exactly {selected:?}"
            ));
        }
        let mut tasks = Vec::new();
        for provider in &self.providers {
            let domain = &provider.domain;
            if !selected.contains(domain.as_str()) {
                continue;
            }
            let mut unavailable = vec![];
            if provider.availability != "available" {
                unavailable.push(format!("Provider for '{domain}' is unavailable."));
            }
            for dep in &provider.dependencies {
                if dep.required && self.catalog[&dep.domain]["availability"] != "available" {
                    unavailable.push(format!(
                        "Required domain '{}' ({}) is unavailable.",
                        dep.domain, dep.relationship
                    ));
                }
            }
            let context = p["contexts"]
                .get(domain)
                .cloned()
                .unwrap_or_else(|| json!({}));
            let missing =
                context_errors(provider, &serde_json::from_value(context.clone()).unwrap());
            let status = if missing.is_empty() && unavailable.is_empty() {
                "ready"
            } else {
                "blocked"
            };
            tasks.push(json!({"domain":domain,"reason":d.reasons[domain].trim(),"context":context,"status":status,
              "missing_inputs":missing,"unresolved_dependencies":unavailable,"errors":[],"provider":provider,
              "required_context":provider.required_context,"dependencies":provider.dependencies}));
        }
        Ok(
            json!({"schema_version":"1.0","product_id":p["product_id"],"brief":p["brief"],"scope":scope,"tasks":tasks}),
        )
    }
}

pub(super) const INSTRUCTIONS:&str="Select only explicitly requested engineering work. Geometry or assembly means physical_structure. Moving parts mean mechanical_motion. Existing motors alone do not request wiring. Respect exclusions. Decide all six flags. Use domains only for additional domains, including unavailable ones. Software alone needs no domains. Missing inputs do not remove domains. Give one reason for each selected domain and no others.";
