//! A mechanical authoring adapter for declared rectangular components.
//! Rust binds identities and assembles validated, component-local model outputs.
use super::mechanical::{check, dimensions, object};
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Debug)]
pub(super) struct Part {
    pub name: String,
    pub parents: Vec<String>,
    pub spec: String,
    pub(super) named: bool,
}

pub(super) fn components(brief: &str) -> Result<Vec<Part>, String> {
    let mut parts = vec![];

    for line in brief.lines().map(str::trim) {
        let Some(rest) = line.strip_prefix("Component ") else {
            continue;
        };
        let (head, spec) = rest
            .split_once(':')
            .ok_or("Expected Component ID [on PARENT]: specification")?;
        let words = head.split_whitespace().collect::<Vec<_>>();
        let (id, parent) = match words.as_slice() {
            [id] => (*id, None),
            [id, "on", target] => (*id, Some(target.to_string())),
            _ => return Err("Expected Component ID [on PARENT]: specification".into()),
        };
        parts.push(Part {
            name: id.into(),
            parents: parent.into_iter().collect(),
            spec: spec.trim().into(),
            named: true,
        });
    }
    if parts.is_empty() {
        parts.push(Part {
            name: "part".into(),
            parents: vec![],
            spec: brief.into(),
            named: false,
        });
    }
    validate_graph(&parts)?;
    Ok(parts)
}

pub(super) fn validate_graph(parts: &[Part]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for part in parts {
        let id = part.name.as_str();
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            || id.len() > 48
            || !ids.insert(id)
        {
            return Err(format!("Duplicate or invalid component {id}"));
        }
    }
    for part in parts {
        let mut unique = BTreeSet::new();
        for parent in &part.parents {
            if !unique.insert(parent) {
                return Err(format!("Duplicate support {parent} for {}", part.name));
            }

            if !ids.contains(parent.as_str()) {
                return Err(format!("Unknown support {parent}"));
            }
        }
    }
    // Validate before authoring. The order of declarations need not be topological.
    let mut ready = BTreeSet::new();
    while ready.len() < parts.len() {
        let before = ready.len();
        for part in parts {
            if part.parents.iter().all(|p| ready.contains(p)) {
                ready.insert(&part.name);
            }
        }
        if ready.len() == before {
            return Err("Cyclic component support".into());
        }
    }
    Ok(())
}

impl Part {
    pub fn sizes(&self) -> Option<[f64; 3]> {
        dimensions(&self.spec.to_lowercase())
    }

    pub fn schema() -> Value {
        let mm = json!({"type":"number","exclusiveMinimum":0});
        object(
            json!({"material":{"type":"string","minLength":1},"dimensions_mm":object(json!({
                "width":mm,"height":mm,"thickness":mm
            }))}),
        )
    }

    pub fn validate(&self, answer: &Value) -> Result<(), String> {
        check(&Self::schema(), answer, "response")?;
        let material = answer["material"].as_str().unwrap().trim().to_lowercase();
        let source = self.spec.to_lowercase();
        let declared = source
            .split_once('.')
            .map(|(first, _)| first.trim())
            .unwrap_or_default();
        if !material.chars().any(char::is_alphabetic)
            || !source.match_indices(&material).any(|(i, _)| {
                !source[..i].ends_with(char::is_alphanumeric)
                    && !source[i + material.len()..].starts_with(char::is_alphanumeric)
            })
            || (self.named && declared != material)
        {
            return Err(format!("Use the material specified for {}", self.name));
        }
        let sizes = self.sizes().ok_or("Missing component dimensions")?;
        for (key, n) in ["width", "height", "thickness"].into_iter().zip(sizes) {
            if answer["dimensions_mm"][key].as_f64() != Some(n) {
                return Err(format!("{} needs {key} of {n} mm", self.name));
            }
        }
        Ok(())
    }
}

pub(super) fn compose(id: &str, parts: &[Part], answers: &[&Value]) -> Value {
    let mut definitions = vec![];
    let mut components = vec![];
    let mut relations = vec![];
    for (part, value) in parts.iter().zip(answers) {
        let mut definition = (*value).clone();
        let key = format!("{}.part", part.name);
        definition["part_definition_id"] = json!(key);
        definitions.push(definition);
        components
            .push(json!({"object_id":part.name,"ref_des":part.name,"part_definition_id":key}));
        for parent in &part.parents {
            relations.push(
                json!({"source_ref_des":part.name,"target_ref_des":parent,"relation":"mounted-on"}),
            );
        }
    }
    json!({"domain":"mechanical","schema_version":"1.0","revision":1,"artifact_id":format!("{id}.mechanical"),
        "parts":definitions,"components":components,"mechanical":{"enclosure_type":"Unspecified",
        "mounting_guidance":"Declared mounting relationships only. Fasteners and fit unverified.",
        "manufacturability_rating":"Unverified","spatial_relationships":relations}})
}
