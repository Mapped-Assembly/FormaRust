//! First supported profile: one passive part with a rectangular envelope.
//! Only the schema keywords implemented by check() below are used here.
use serde_json::{json, Value};

pub(super) fn object(fields: Value) -> Value {
    let keys: Vec<_> = fields.as_object().unwrap().keys().collect();
    json!({"type":"object","properties":fields,"required":keys,"additionalProperties":false})
}

pub(super) fn list(item: Value, max: usize) -> Value {
    json!({"type":"array","items":item,"minItems":1,"maxItems":max})
}

pub(super) fn actions() -> [(&'static str, &'static str, Value); 3] {
    let text = json!({"type":"string","minLength":1});
    let notes = list(text.clone(), 6);
    let mm = json!({"type":"number","exclusiveMinimum":0});
    [
        ("select_domains",
         "Choose mechanical for a single passive part with a rectangular envelope. If this requires other domains or multiple parts choose unsupported. Explain the choice.",
         object(json!({"domain":{"type":"string","enum":["mechanical","unsupported"]},"reason":text}))),
        ("provide_context",
         "Extract the part name as scope, list the dimensions in mm. Use only exact phrases from the brief. Write unknown for unspecified loads or manufacturing constraints.",
         object(json!({"context":object(json!({"scope":text,"geometric_requirements":notes,"loads":notes,"manufacturing_constraints":notes}))}))),
        ("author_artifact",
         "Describe the one requested part and its component. Copy dimensions in mm and material from the brief. Use exactly the same part_definition_id in both records. Use short identifiers without spaces for IDs and ref_des. Use only the material name in material.",
         object(json!({
             "parts":list(object(json!({"part_definition_id":text,"material":text,
                 "dimensions_mm":object(json!({"width":mm,"height":mm,"thickness":mm}))})),1),
             "components":list(object(json!({"object_id":text,"ref_des":text,"part_definition_id":text})),1)
         }))),
    ]
}

// Do not depend on a particular inference server enforcing structured output.
pub(super) fn check(schema: &Value, value: &Value, path: &str) -> Result<(), String> {
    let valid = match schema["type"].as_str() {
        Some("object") => {
            let fields = schema["properties"].as_object().unwrap();
            for (key, child) in fields {
                check(child, &value[key], &format!("{path}.{key}"))?;
            }
            value.as_object().is_some_and(|v| v.len() == fields.len())
        }
        Some("array") => {
            if let Some(items) = value.as_array() {
                for (i, item) in items.iter().enumerate() {
                    check(&schema["items"], item, &format!("{path}[{i}]"))?;
                }
                items.len() >= schema["minItems"].as_u64().unwrap_or(0) as usize
                    && items.len() <= schema["maxItems"].as_u64().unwrap() as usize
            } else {
                false
            }
        }
        Some("number") => value.as_f64().is_some_and(|n| n.is_finite() && n > 0.0),
        Some("string") => {
            value.as_str().is_some_and(|s| !s.trim().is_empty())
                && schema["enum"]
                    .as_array()
                    .is_none_or(|items| items.contains(value))
        }
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(format!("{path} must satisfy {schema}"))
    }
}

pub(super) fn validate(step: usize, value: &Value, brief: &str) -> Result<(), String> {
    check(&actions()[step].2, value, "response")?;
    if step == 2
        && value["parts"][0]["part_definition_id"] != value["components"][0]["part_definition_id"]
    {
        return Err(
            "components[0].part_definition_id must match parts[0].part_definition_id".into(),
        );
    }
    let source = brief.to_lowercase();
    if step == 1 {
        let context = &value["context"];
        for field in [
            "loads",
            "manufacturing_constraints",
            "geometric_requirements",
            "scope",
        ] {
            let phrases = context[field]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_else(|| std::slice::from_ref(&context[field]));
            for phrase in phrases {
                let phrase = phrase.as_str().unwrap().trim().to_lowercase();
                if phrase != "unknown" && !source.contains(&phrase) {
                    return Err(format!(
                        "Use a direct quote from the brief for {field}, or unknown."
                    ));
                }
            }
        }
    }
    if step == 2 {
        let part = &value["parts"][0];
        let component = &value["components"][0];
        for id in [
            &part["part_definition_id"],
            &component["object_id"],
            &component["ref_des"],
        ] {
            let name = id.as_str().unwrap();
            if name.len() > 48 || name.contains(char::is_whitespace) {
                return Err("Use identifiers of at most 48 bytes without whitespace.".into());
            }
        }
        let material = part["material"].as_str().unwrap().trim().to_lowercase();
        if !material.chars().any(char::is_alphabetic)
            || !source.match_indices(&material).any(|(i, _)| {
                !source[..i].ends_with(char::is_alphanumeric)
                    && !source[i + material.len()..].starts_with(char::is_alphanumeric)
            })
        {
            return Err("Use the material name from the brief.".into());
        }
        let sizes = dimensions(&source)
            .ok_or("Need explicit width, height and thickness in mm in the brief.")?;
        for (key, number) in ["width", "height", "thickness"].into_iter().zip(sizes) {
            if part["dimensions_mm"][key].as_f64() != Some(number) {
                return Err(format!("Use the stated {key} of {number} mm."));
            }
        }
    }
    Ok(())
}

// Restrict the first profile to explicit mm labels or an ordered envelope.
// A number that appears elsewhere in the prompt is not a dimension constraint.
pub(super) fn dimensions(brief: &str) -> Option<[f64; 3]> {
    fn mm(field: &str) -> Option<f64> {
        let (value, tail) = field.split_once("mm")?;
        if tail.starts_with(char::is_alphabetic) {
            return None;
        }
        value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
    }
    if let Some((_, envelope)) = brief.split_once("(width x height x thickness):") {
        let mut axes = envelope.split(" x ");
        return Some([mm(axes.next()?)?, mm(axes.next()?)?, mm(axes.next()?)?]);
    }
    let field = |key: &str| mm(brief.split_once(key)?.1);
    Some([field("width:")?, field("height:")?, field("thickness:")?])
}
