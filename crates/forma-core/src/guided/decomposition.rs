//! The model proposes a graph. Only source text can supply measured constraints.
use super::{
    assembly::{validate_graph, Part},
    mechanical::{check, dimensions, list, object},
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn sources(brief: &str) -> Vec<&str> {
    // Keep a legacy single-part envelope with period-separated labels intact.
    let lower = brief.to_lowercase();
    if lower.matches("width:").count() == 1 && dimensions(&lower).is_some() {
        return vec![brief];
    }
    brief
        .split(". ")
        .flat_map(|s| s.split(['\n', ';']))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

pub(super) fn measured(source: &str) -> bool {
    has_measurement(source, true)
}

fn has_measurement(source: &str, refine: bool) -> bool {
    let lower = source.to_lowercase();
    sizes(source).is_some()
        || (refine
            && lower.match_indices("mm").any(|(i, _)| {
                lower[..i]
                    .trim_end()
                    .ends_with(|c: char| c.is_ascii_digit())
            }))
}

pub(super) fn action(brief: &str, refine: bool) -> Value {
    let text = json!({"type":"string","minLength":1});
    let link = object(json!({"parent_id":text,"supported_id":text}));
    if !sources(brief).iter().any(|s| has_measurement(s, refine)) {
        let part = object(json!({"id":text,"purpose":text}));
        return json!({"kind":"decompose","domain":"mechanical",
            "instructions":"Propose the simplest manufacturable product as a small assembly of distinct parts. Only include parts the user needs to fabricate. Exclude the payload and surrounding furniture. Name each part by its function using short lowercase IDs. Every part except the base should be attached to a supporting parent. Describe each part's purpose and its direct mounts.",
            "inputs":{"brief":brief},
            "response_schema":object(json!({"components":list(part,8),"mounts":{"type":"array","maxItems":16,"items":link}}))});
    }
    let node =
        object(json!({"id":text,"material":text,"source":{"type":"string","enum":sources(brief)}}));
    json!({"kind":"decompose","domain":"mechanical",
        "instructions":"Decompose this mechanical project into physical parts in assembly order, including any necessary inferred parts. Give each a unique lowercase noun ID. Set source to the exact sentence describing this part. Use unknown for unspecified material. List direct mounting dependencies by ID. For example, a cup on a tray means parent_id tray, supported_id cup. Never reverse a mount.",
        "inputs":{"brief":brief},
        "response_schema":object(json!({"components":list(node,16),"mounts":{"type":"array","maxItems":32,"items":link}}))})
}

// Never combine dimensions from different sentences, or pick the first of
// several conflicting values. Also support the original labelled envelope.
fn sizes(source: &str) -> Option<[f64; 3]> {
    let lower = source.to_lowercase();
    if let Some(sizes) = dimensions(&lower) {
        return Some(sizes);
    }
    let mut axes = [None; 3];
    for (i, _) in lower.match_indices("mm") {
        let tail = lower[i + 2..]
            .trim_start()
            .split(|c: char| !c.is_alphabetic())
            .next()?;
        let axis = match tail {
            "wide" => 0,
            "high" | "tall" => 1,
            "thick" => 2,
            _ => continue,
        };
        let n = lower[..i]
            .split_whitespace()
            .next_back()?
            .parse::<f64>()
            .ok()?;
        if !n.is_finite() || n <= 0.0 || axes[axis].replace(n).is_some() {
            return None;
        }
    }
    Some([axes[0]?, axes[1]?, axes[2]?])
}

pub(super) fn validate(brief: &str, answer: &Value, refine: bool) -> Result<Vec<Part>, String> {
    check(&action(brief, refine)["response_schema"], answer, "graph")?;
    let mut parts = vec![];
    let mut claimed = BTreeSet::new();
    for node in answer["components"].as_array().unwrap() {
        let name = node["id"].as_str().unwrap();
        let Some(source) = node["source"].as_str() else {
            parts.push(Part {
                name: name.into(),
                parents: vec![],
                spec: String::new(),
                named: true,
            });
            continue;
        };
        let material = node["material"].as_str().unwrap().trim().to_lowercase();
        let lower = source.to_lowercase();
        if material != "unknown"
            && (!material.chars().any(char::is_alphabetic)
                || !lower.match_indices(&material).any(|(i, _)| {
                    !lower[..i].ends_with(char::is_alphanumeric)
                        && !lower[i + material.len()..].starts_with(char::is_alphanumeric)
                }))
        {
            return Err(format!(
                "Use a material quoted from the source for {name}, or unknown"
            ));
        }
        let mut spec = String::new();
        if has_measurement(source, refine) && !claimed.insert(source) {
            return Err("Each dimensioned sentence must describe a distinct component".into());
        }
        if let Some([w, h, t]) = sizes(source) {
            if material != "unknown" {
                spec = format!("{material}. Width: {w} mm. Height: {h} mm. Thickness: {t} mm.");
            }
        }
        parts.push(Part {
            name: name.into(),
            parents: vec![],
            spec,
            named: true,
        });
    }
    for source in sources(brief) {
        if has_measurement(source, refine) && !claimed.contains(source) {
            return Err(format!("Missing dimensioned component from '{source}'"));
        }
    }
    for edge in answer["mounts"].as_array().unwrap() {
        let child = edge["supported_id"].as_str().unwrap();
        let part = parts
            .iter_mut()
            .find(|p| p.name == child)
            .ok_or_else(|| format!("Unknown mounted component {child}"))?;
        part.parents
            .push(edge["parent_id"].as_str().unwrap().into());
    }
    validate_graph(&parts)?;
    Ok(parts)
}
