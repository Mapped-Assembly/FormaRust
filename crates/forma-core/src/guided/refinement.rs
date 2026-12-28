//! Provisional component dimensions. Inputs from the brief stay immutable and
//! model suggestions are always recorded separately from the source context.
use super::{
    assembly::Part,
    mechanical::{check, object},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const AXES: [&str; 3] = ["width", "height", "thickness"];

fn specified(fixed: &mut Value, axis: &str, raw: &str) -> Result<(), String> {
    let key = format!("{axis}_mm");
    let n = raw
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n > 0.0)
        .ok_or_else(|| format!("Invalid {axis} in brief"))?;
    if fixed[&key].as_f64().is_some_and(|v| v != n) {
        return Err(format!("Conflicting {axis} in brief"));
    }
    fixed[key] = json!(n);
    Ok(())
}

// Only bind values to the component whose source contains them. Never use
// invented context from a model summary as measurement evidence.
fn fixed_fields(part: &Part, node: &Value, brief: &str) -> Result<Value, String> {
    let mut fixed = json!({});
    let source = if node.is_null() {
        part.spec.as_str()
    } else if let Some(source) = node["source"].as_str() {
        source
    } else {
        if brief.chars().any(|c| c.is_ascii_digit()) {
            return Err("Need component-specific source text for the numeric requirements".into());
        }
        return Ok(fixed);
    };
    let material = if node.is_null() {
        source.split('.').next().filter(|x| !x.contains(':'))
    } else {
        node["material"].as_str()
    };
    if let Some(m) = material.map(str::trim).filter(|s| !placeholder(s)) {
        fixed["material"] = json!(m);
    }
    let lower = source.to_lowercase();
    if let Some(dims) = super::mechanical::dimensions(&lower) {
        for (axis, n) in AXES.into_iter().zip(dims) {
            fixed[format!("{axis}_mm")] = json!(n);
        }
        return Ok(fixed);
    }
    for (i, _) in lower.match_indices("mm") {
        let prev = lower[..i].trim_end();
        let suffix = lower[i + 2..]
            .trim_start()
            .split(|c: char| !c.is_alphabetic())
            .next()
            .unwrap_or("");
        let raw = prev.split_whitespace().next_back().unwrap_or("");
        let axis = match suffix {
            "wide" => Some("width"),
            "high" | "tall" => Some("height"),
            "thick" => Some("thickness"),
            _ => AXES.into_iter().find(|axis| {
                prev[..prev.len() - raw.len()]
                    .trim_end()
                    .ends_with(&format!("{axis}:"))
            }),
        };
        if let Some(axis) = axis {
            specified(&mut fixed, axis, raw)?;
        } else if raw.chars().any(|c| c.is_ascii_digit()) {
            return Err("Unassigned measurement in component specification".into());
        }
    }
    for axis in AXES {
        if lower.contains(&format!("{axis}:")) && fixed[format!("{axis}_mm")].is_null() {
            return Err(format!("Provide {axis} in mm or omit that label"));
        }
    }
    Ok(fixed)
}

fn placeholder(s: &str) -> bool {
    matches!(
        s.trim().to_lowercase().as_str(),
        "" | "unknown" | "tbd" | "n/a" | "none" | "unspecified" | "null" | "?"
    )
}

pub(super) fn action(
    brief: &str,
    part: &Part,
    node: &Value,
    done: &BTreeMap<String, Value>,
) -> Result<Value, String> {
    let fixed = fixed_fields(part, node, brief)?;
    let supports = Value::Object(
        part.parents
            .iter()
            .map(|id| (id.clone(), done[&format!("component/{id}")].clone()))
            .collect(),
    );
    let text = json!({"type":"string","minLength":1});
    let number = json!({"type":"number","exclusiveMinimum":0});
    let mut fields = json!({"rationale":text});
    if fixed["material"].is_null() {
        fields["material"] = text;
    }
    for axis in AXES {
        let key = format!("{axis}_mm");
        if fixed[&key].is_null() {
            fields[key] = number.clone();
        }
    }
    if !part.parents.is_empty() {
        fields["mount_width_mm"] = number;
    }
    Ok(json!({"kind":"refine_specification","domain":"mechanical",
        "instructions":"Propose a preliminary envelope to fit a real payload. Use only millimetres. For scale a 10 cm object measures 100 mm, a 15 cm object 150 mm. Width and height are in-plane. Thickness is normal to the face. Give a material and a short rationale. Fill only missing fields. Contact width must fit both the part and every support.",
        "inputs":{"brief":brief,"component":part.name,"purpose":node["purpose"],"supports":supports,"fixed":fixed},
        "response_schema":object(fields)}))
}

pub(super) fn resolve(action: &Value, answer: &Value) -> Result<(Value, Value), String> {
    let inputs = &action["inputs"];
    let fixed = &inputs["fixed"];
    check(&action["response_schema"], answer, "proposal")?;
    let get = |key: &str| fixed.get(key).unwrap_or(&answer[key]).clone();
    let material = get("material");
    let m = material.as_str().unwrap().trim();
    if m.len() > 96 || !m.chars().any(char::is_alphabetic) || placeholder(m) {
        return Err("Provide a specific candidate material".into());
    }
    let rationale = answer["rationale"].as_str().unwrap().trim();
    if placeholder(rationale)
        || rationale.len() > 2048
        || !rationale.chars().any(char::is_alphabetic)
    {
        return Err("Explain the proposed dimensions and material".into());
    }
    let mut values = json!({"material":m,"dimensions_mm":{}});
    let mut volume = 1.0;
    for axis in AXES {
        let v = get(&format!("{axis}_mm"));
        volume *= v.as_f64().unwrap();
        values["dimensions_mm"][axis] = v;
    }
    if !volume.is_finite() || volume <= 0.0 {
        return Err("Unrepresentable rectangular envelope volume".into());
    }
    let mut checks = json!({"envelope_volume_mm3":volume});
    if let Some(contact) = answer["mount_width_mm"].as_f64() {
        let mut limit = values["dimensions_mm"]["width"].as_f64().unwrap();
        for support in inputs["supports"].as_object().unwrap().values() {
            limit = limit.min(support["dimensions_mm"]["width"].as_f64().unwrap());
        }
        if contact > limit {
            return Err(format!(
                "mount_width_mm must be at most {limit} mm to fit both the part and all supports"
            ));
        }
        checks["max_mount_width_mm"] = json!(limit);
    }
    let mut proposed = answer.clone();
    proposed.as_object_mut().unwrap().remove("rationale");
    let record = json!({"fixed":fixed,"proposed":proposed,"checks":checks,"model_rationale":rationale,
        "status":"provisional","requires_review":true});
    Ok((values, record))
}

pub(super) fn needs_material(spec: &str) -> bool {
    spec.split('.')
        .next()
        .is_none_or(|s| s.contains(':') || placeholder(s))
}
