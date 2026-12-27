use super::{Motion, Outcome};
use serde_json::{json, Value};
use std::collections::BTreeMap;
// Present optional domains as explicit switches. Small models otherwise tend
// to enumerate every optional key, even when explaining an exclusion.
fn local_selection(action: &mut Value) -> Vec<String> {
    let mapping = action["inputs"]["domains_by_scope"].clone();
    let prose = action["inputs"]["brief"]
        .as_str()
        .is_some_and(|brief| !brief.lines().any(|s| s.trim().starts_with("Component ")));
    let schema = &mut action["response_schema"];
    let scope = &mut schema["properties"]["scope"];
    let fields = scope["properties"].as_object_mut().unwrap();
    let advertised = fields.remove("domains").unwrap();
    // Align optional switches with the order of the advertised input map.
    // Older declared assemblies retain their original model request.
    let names = if prose {
        json!(mapping.as_object().unwrap().keys().collect::<Vec<_>>())
    } else {
        advertised["items"]["enum"].clone()
    };
    let mut required = fields.keys().cloned().collect::<Vec<_>>();
    let extras = names
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d.as_str())
        .filter(|d| mapping[*d] == json!([]))
        .map(String::from)
        .collect::<Vec<_>>();
    for name in &extras {
        fields.insert(name.clone(), json!({"type":"boolean"}));
        required.push(name.clone());
    }
    scope["required"] = json!(required);
    schema["properties"]["reasons"] = json!({"type":"array","items":{"type":"object",
        "properties":{"domain":{"type":"string","enum":names},"reason":{"type":"string"}},
        "required":["domain","reason"],"additionalProperties":false}});
    action["instructions"]=json!("Select only requested engineering work. Set each flag false unless explicitly required. Geometry and assembly use physical_structure. Negated capabilities must be false. Wiring is true only for requested electrical connections. Include only one reason per selected domain. Never list excluded domains.");
    if prose {
        action["instructions"]=json!(format!("{} Select domains once for the entire project. Do not list components. All parts of one mechanical assembly share a single mechanical reason.",action["instructions"].as_str().unwrap()));
    }
    extras
}

fn normalize_selection(mut answer: Value, extras: &[String]) -> Option<Value> {
    let scope = answer.get_mut("scope")?.as_object_mut()?;
    if scope.contains_key("domains") {
        return None;
    }
    let mut domains = Vec::new();
    for name in extras {
        if scope.remove(name)?.as_bool()? {
            domains.push(name);
        }
    }
    scope.insert("domains".into(), json!(domains));
    // A local model may give one reason per flag or part. Preserve each
    // explanation under its domain. Registry::apply still checks exact coverage.
    let mut reasons = std::collections::BTreeMap::<&str, Vec<&str>>::new();
    for item in answer["reasons"].as_array()? {
        let domain = item["domain"].as_str()?;
        let reason = item["reason"].as_str()?.trim();
        if item.as_object()?.len() != 2 || reason.is_empty() {
            return None;
        }
        reasons.entry(domain).or_default().push(reason);
    }
    let combined = reasons
        .into_iter()
        .map(|(key, lines)| (key.to_owned(), json!(lines.join(" "))))
        .collect();
    answer["reasons"] = Value::Object(combined);
    Some(answer)
}

// A retry can request capabilities and their reasons together. This prevents
// a small model from independently predicting conflicting flags and domains.
fn repair_schema(action: &mut Value) -> std::collections::BTreeMap<String, String> {
    let mut capabilities = std::collections::BTreeMap::new();
    for (domain, flags) in action["inputs"]["domains_by_scope"].as_object().unwrap() {
        if flags == &json!([]) {
            capabilities.insert(domain.clone(), domain.clone());
        }
        for flag in flags.as_array().unwrap() {
            capabilities.insert(flag.as_str().unwrap().to_string(), domain.clone());
        }
    }
    action["instructions"]=json!("List only explicitly requested capabilities. Omitted capabilities are false. A passive physical object needs only physical_structure. Include a short reason for each choice. Correct your previous scope using the brief.");
    action["response_schema"] = json!({"type":"object","required":["requested"],"additionalProperties":false,"properties":{
        "requested":{"type":"array","maxItems":capabilities.len(),"items":{"type":"object","additionalProperties":false,
            "required":["capability","reason"],"properties":{"capability":{"type":"string","enum":capabilities.keys().collect::<Vec<_>>()},"reason":{"type":"string"}}}}}});
    capabilities
}

// Compact samplers may return one reason per physical component. Collect
// all reasons for the same positive capability before validating the scope.
fn group_reasons(value: Value) -> Option<Value> {
    if value.as_object()?.len() != 1 {
        return None;
    }
    let mut groups = BTreeMap::<&str, Vec<&str>>::new();
    for item in value["requested"].as_array()? {
        let name = item["capability"].as_str()?;
        let reason = item["reason"].as_str()?.trim();
        if item.as_object()?.len() != 2 || reason.is_empty() {
            return None;
        }
        groups.entry(name).or_default().push(reason);
    }
    Some(
        json!({"requested":groups.into_iter().map(|(name,lines)|json!({"capability":name,"reason":lines.join(" ")})).collect::<Vec<_>>()}),
    )
}

fn repair_answer(
    value: Value,
    flags: &std::collections::BTreeMap<String, String>,
) -> Option<Value> {
    if value.as_object()?.len() != 1 {
        return None;
    }
    let mut scope: Value = Value::Object(
        flags
            .keys()
            .map(|key| (key.clone(), json!(false)))
            .collect(),
    );
    let mut reasons = vec![];
    for choice in value["requested"].as_array()? {
        let capability = choice["capability"].as_str()?;
        let domain = flags.get(capability)?;
        if choice.as_object()?.len() != 2 || scope[capability] == true {
            return None;
        }
        scope[capability] = json!(true);
        reasons.push(json!({"domain":domain,"reason":choice["reason"]}));
    }
    Some(json!({"scope":scope,"reasons":reasons}))
}

// Local models can emit multi-word component names. Normalize references
// identically. The core still rejects collisions and unresolved supports.
fn normalize_names(graph: &mut Value) {
    for (list, keys) in [
        ("components", &["id"][..]),
        ("mounts", &["parent_id", "supported_id"][..]),
    ] {
        if let Some(items) = graph.get_mut(list).and_then(Value::as_array_mut) {
            for item in items {
                for key in keys {
                    if let Some(id) = item[*key].as_str() {
                        item[*key] = json!(id.split_whitespace().collect::<Vec<_>>().join("_"));
                    }
                }
            }
        }
    }
}

// Scope identifiers to the current measured phrase. A model can choose a short
// or qualified label but cannot accidentally name every part after the payload.
fn piece_names(line: &str, materials: &[&str], index: usize) -> Value {
    let prefix = line
        .split(|c: char| c.is_ascii_digit())
        .next()
        .unwrap_or_default();
    let words = prefix
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>();
    let mut names = vec![];
    if let Some(pos) = words.iter().rposition(|w| materials.contains(w)) {
        let phrase = &words[pos + 1..];
        if !phrase.is_empty() && phrase.len() <= 4 {
            names.push(phrase.join("_"));
            names.push(words[pos..].join("_"));
        }
    }
    names.retain(|v| v.len() <= 40);
    if names.is_empty() {
        return json!({"type":"string","pattern":"^[a-z][a-z_]{0,31}$"});
    }
    names.push(format!("{}_{}", names[0], index + 1));
    json!({"type":"string","enum":names})
}

/// A typed local model request and its response normalization rules.
pub struct Prompt {
    /// OpenAI-compatible payload for a local sampler.
    pub request: Value,
    extra: Option<Vec<String>>,
    repair: Option<BTreeMap<String, String>>,
    graph: bool,
    serial: bool,
    compact: bool,
    sources: Vec<Value>,
}

impl Prompt {
    /// Prepare a request from a trusted pending action.
    pub fn new(action: &Value, model: &str) -> Self {
        Self::prepare(action, model, false)
    }
    pub(super) fn browser(action: &Value, model: &str) -> Self {
        Self::prepare(action, model, true)
    }
    fn prepare(action: &Value, model: &str, compact: bool) -> Self {
        let mut action = action.clone();
        if action["kind"] == "decompose"
            && action["inputs"]["brief"].as_str().is_some_and(|s| {
                let lower = s.to_lowercase();
                ["through-cut", "through window", "through-window"]
                    .iter()
                    .any(|term| lower.contains(term))
            })
        {
            let instructions = action["instructions"]
                .as_str()
                .unwrap()
                .replace(", including any necessary inferred parts", "");
            action["instructions"]=json!(format!(
            "List physical pieces only. Through-cuts and openings are features removed from those pieces. Use one part per dimensioned plate. {instructions}"
        ));
        }
        // A common small-model failure is claiming the introductory sentence
        // instead of the measured part. Restrict one repair to dimensioned lines.
        if action["kind"] == "decompose"
            && action["findings"].as_array().is_some_and(|v| v.len() == 1)
        {
            let node =
                &mut action["response_schema"]["properties"]["components"]["items"]["properties"];
            if let Some(lines) = node
                .get_mut("source")
                .and_then(|v| v["enum"].as_array_mut())
            {
                let measured: Vec<_> = lines
                    .iter()
                    .filter(|s| {
                        s.as_str()
                            .is_some_and(|s| s.to_lowercase().matches("mm").count() >= 3)
                    })
                    .cloned()
                    .collect();
                if measured.len() >= 2 && measured.len() < lines.len() {
                    *lines = measured;
                    action["instructions"]=json!("List one component per measured sentence in order. Copy that exact sentence and the material stated there. Use the mounting directions in the brief. Only list physical parts, never openings.");
                }
            }
        }
        // Decomposition binds every measured sentence to a part. Avoid asking
        // the small sampler to transcribe the entire BOM into each context field.
        if compact && action["task_id"] == "context/mechanical" {
            let fields = &mut action["response_schema"]["properties"]["context"]["properties"];
            for key in [
                "geometric_requirements",
                "manufacturing_constraints",
                "loads",
            ] {
                fields[key]["maxItems"] = json!(1);
            }
            action["instructions"]=json!("Summarize the whole machine. Use a short phrase for scope and one short quotation per field. For unspecified loads or manufacturing constraints use unknown. The next task handles the individual pieces.");
        }
        let serial = action["inputs"]["serial_stage"] == true;
        let single = action["inputs"]["single_part"] == true;
        let mut sources = vec![];
        if (compact || serial || single) && action["kind"] == "decompose" {
            // Copying a long sentence token by token is both slow and ambiguous on
            // small samplers. Have the model name the measured pieces in order.
            let options = &action["response_schema"]["properties"]["components"]["items"]
                ["properties"]["source"]["enum"];
            if let Some(lines) = options.as_array() {
                sources = lines
                    .iter()
                    .filter(|s| {
                        s.as_str()
                            .is_some_and(super::super::decomposition::measured)
                    })
                    .cloned()
                    .collect();
            }
            if (2..=16).contains(&sources.len()) || (single && sources.len() == 1) {
                let count = sources.len();
                let labels = (1..=count).collect::<Vec<_>>();
                let piece = json!({"type":"integer","enum":labels});
                let edges = if single {
                    json!({"base_piece":{"type":"integer","enum":[1]}})
                } else if serial {
                    json!({"base_piece":{"type":"integer","enum":[1,count]}})
                } else if count == 2 {
                    json!({"base_piece":piece})
                } else {
                    json!({"mounts":{"type":"array","minItems":count-1,"maxItems":32,"items":{"type":"object","properties":{"parent":piece,"child":piece},"required":["parent","child"],"additionalProperties":false}}})
                };
                let mut fields = edges.as_object().unwrap().clone();
                for (i, source) in sources.iter().enumerate() {
                    let text = source.as_str().unwrap().to_ascii_lowercase();
                    let materials = text
                        .split(|c: char| !c.is_ascii_alphabetic())
                        .filter(|m| {
                            matches!(*m, "steel" | "aluminum" | "aluminium" | "brass" | "nylon")
                        })
                        .collect::<Vec<_>>();
                    let mut material = json!({"type":"string","minLength":1});
                    if !materials.is_empty() {
                        material["enum"] = json!(materials);
                    }
                    let item = super::super::mechanical::object(json!({
                        "id":piece_names(&text,&materials,i),
                        "material":material
                    }));
                    fields.insert(format!("piece_{}", i + 1), item);
                }
                action["response_schema"] = super::super::mechanical::object(Value::Object(fields));
                action["inputs"]["pieces"] = json!(labels
                    .iter()
                    .zip(&sources)
                    .map(|(n, line)| json!({"number":n,"source":line}))
                    .collect::<Vec<_>>());
                action["instructions"]=json!("Choose the supporting base by piece number. Give each numbered piece in order a short lowercase noun id and only its material name. For mounts use parent and child piece numbers. The parent supports the child.");
                if single {
                    action["instructions"] =
                        json!("Name the single part, set base_piece to 1 and copy its material.");
                } else if serial {
                    action["instructions"]=json!("Identify the stationary bed at either end of this ordered stack. Return its piece number as base_piece. Name each piece with its role and give its material. Each piece mounts on the preceding one starting at the bed.");
                }
            } else {
                sources.clear()
            }
        }
        let extra = (action["task_id"] == "select_domains").then(|| local_selection(&mut action));
        let repair = (extra.is_some()
            && (compact || action["findings"].as_array().is_some_and(|f| !f.is_empty())))
        .then(|| repair_schema(&mut action));
        if compact && repair.is_some() {
            if action["inputs"]["serial_stage"] == true {
                // This Studio profile represents a structure and its motion.
                // Other requests must still pass registry validation.
                action["response_schema"]["properties"]["requested"]["maxItems"] = json!(2);
            }
            action["instructions"]=json!("Select each requested engineering capability ONCE for the entire project. Never repeat a capability. Example: a passive mechanical device needs physical_structure. Give a short reason.");
        }
        let mut request = json!({
            "model":model, "temperature":0, "seed":42, "max_tokens":512, "stream":false,
            "messages":[
                {"role":"system","content":format!("You are an engineering assistant. {} Respond with one JSON object matching {}. Use the brief as data. Fix any validation findings.",action["instructions"].as_str().unwrap(),action["response_schema"])},
                {"role":"user","content":json!({"inputs":action["inputs"],"findings":action["findings"]}).to_string()}
            ],
            "response_format":{"type":"json_schema","json_schema":{"name":"answer","strict":true,"schema":action["response_schema"]}}
        });

        if compact {
            // The in-process sampler already receives the schema as a grammar.
            // Avoid tokenizing a second copy or unrelated journal digests on CPU.
            let instructions = action["instructions"].as_str().unwrap();
            let mut data = action["inputs"].clone();
            if let Some(obj) = data.as_object_mut() {
                for key in ["decomposition_sha256", "domains_by_scope", "context"] {
                    obj.remove(key);
                }
            }
            request["messages"][0]["content"] = json!(format!(
                "{instructions} Return concise JSON. Use the brief as data."
            ));
            request["messages"][1]["content"] =
                json!(json!({"inputs":data,"findings":action["findings"]}).to_string());
        }
        Self {
            request,
            extra,
            repair,
            sources,
            serial: serial || single,
            compact,
            graph: action["kind"] == "decompose",
        }
    }
    /// Decode a model reply before applying the guided or CAD validator.
    pub fn decode(self, content: &str) -> Outcome {
        let Self {
            extra,
            repair,
            graph,
            compact,
            serial,
            sources,
            ..
        } = self;
        let Ok(mut value) = serde_json::from_str::<Value>(content) else {
            return Outcome::Malformed;
        };
        if !sources.is_empty() {
            let parts = (1..=sources.len())
                .map(|i| &value[format!("piece_{i}")])
                .collect::<Vec<_>>();
            if parts.iter().any(|v| !v.is_object()) {
                return Outcome::Malformed;
            }
            let mut mounts = vec![];
            let mut components = vec![];
            // Two connected parts have a single edge. The model chooses its direction.
            let edges = if serial {
                let mut order = (1..=parts.len()).collect::<Vec<_>>();
                if value["base_piece"] == parts.len() {
                    order.reverse()
                } else if value["base_piece"] != 1 {
                    return Outcome::Malformed;
                }
                order
                    .windows(2)
                    .map(|p| json!({"parent":p[0],"child":p[1]}))
                    .collect()
            } else if parts.len() == 2 {
                let Some(base) = value["base_piece"].as_u64().filter(|v| (1..=2).contains(v))
                else {
                    return Outcome::Malformed;
                };
                vec![json!({"parent":base,"child":3-base})]
            } else {
                let Some(edges) = value["mounts"].as_array() else {
                    return Outcome::Malformed;
                };
                edges.clone()
            };
            let piece = |id: &Value| {
                id.as_u64()
                    .and_then(|v| v.checked_sub(1))
                    .and_then(|i| usize::try_from(i).ok())
                    .and_then(|i| parts.get(i))
            };
            for edge in edges {
                let (Some(parent), Some(child)) = (piece(&edge["parent"]), piece(&edge["child"]))
                else {
                    return Outcome::Malformed;
                };
                mounts.push(json!({"parent_id":parent["id"],"supported_id":child["id"]}));
            }
            for (part, line) in parts.iter().zip(sources) {
                components.push(json!({"source":line,"id":part["id"],"material":part["material"]}));
            }
            value = json!({"components":components,"mounts":mounts});
        }
        if graph {
            normalize_names(&mut value);
        }
        let value = if let Some(flags) = repair {
            if compact {
                let Some(normalized) = group_reasons(value) else {
                    return Outcome::Malformed;
                };
                value = normalized;
            }
            let Some(answer) = repair_answer(value, &flags) else {
                return Outcome::Malformed;
            };
            answer
        } else {
            value
        };
        match extra {
            Some(domains) => normalize_selection(value, &domains)
                .map(Outcome::Answer)
                .unwrap_or(Outcome::Malformed),
            None => Outcome::Answer(value),
        }
    }
}
/// Ask for a supported motion profile.
pub fn motion_task(brief: &str) -> Value {
    // Preserve a named axis set when the brief explicitly asks for XYC.
    // A prefix match on "xy" can otherwise silently drop the rotary drive.
    let lower = brief.to_ascii_lowercase();
    let options = if !lower.contains("carousel")
        && !lower.contains("xyc")
        && lower.matches(" mm wide").count() == 1
        && crate::guided::cad::catalog::recipes()
            .iter()
            .any(|r| lower.contains(&format!(" {} ", r.name.to_ascii_lowercase())))
    {
        json!(["part", "unsupported"])
    } else if brief
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w.eq_ignore_ascii_case("carousel"))
    {
        json!(["carousel", "unsupported"])
    } else if brief
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("xyc"))
    {
        json!(["xyc", "unsupported"])
    } else {
        json!(["linear", "index", "inspection", "xyc", "xy", "unsupported"])
    };
    json!({"kind":"motion","inputs":{"brief":brief},"findings":[],
        "instructions":"Choose the requested machine test. part = one machined part for inspection. carousel = turned tool carousel on a stationary pedestal. linear = a translating carriage on a fixed bed. index = a rotating table on a stationary base. inspection = rotate an entire rigid product for inspection. xy = stacked X and Y slides. xyc = X and Y slides with a rotary C table. unsupported = any other mechanism. Return only the matching motion.",
        "response_schema":{"type":"object","properties":{"motion":{"type":"string","enum":options}},"required":["motion"],"additionalProperties":false}})
}
/// Narrow only missing dimensions. Fixed dimensions stay with the guided validator.
pub fn envelope(motion: Motion, action: &mut Value) {
    if matches!(
        action["kind"].as_str(),
        Some("select_domains" | "decompose")
    ) && matches!(motion, Motion::Xy | Motion::Xyc | Motion::Carousel)
    {
        action["inputs"]["serial_stage"] = json!(true);
    }
    if motion == Motion::Part && action["kind"] == "decompose" {
        action["inputs"]["single_part"] = json!(true);
    }
    if action["kind"] != "refine_specification" {
        return;
    }
    let support = action["inputs"]["supports"]
        .as_object()
        .and_then(|m| m.values().next())
        .cloned();
    let fields = &mut action["response_schema"]["properties"];
    if fields.get("material").is_some() {
        fields["material"] = json!({"type":"string","enum":["steel","aluminum","brass","nylon"]});
    }
    if matches!(motion, Motion::Inspection | Motion::Carousel) {
        return;
    }
    if let Some(parent) = support {
        if let Some(t) = parent["dimensions_mm"]["thickness"].as_f64() {
            if fields.get("thickness_mm").is_some() {
                fields["thickness_mm"] = json!({"type":"number","enum":[t*0.5,t,t*1.5,t*2.]});
            }
        }
        for axis in ["width", "height"] {
            let key = format!("{axis}_mm");
            if let Some(size) = parent["dimensions_mm"][axis].as_f64().filter(|v| *v >= 10.) {
                if fields.get(&key).is_some() {
                    fields[&key] = json!({"type":"number","enum":[(size*0.5).floor(),(size*0.65).floor(),(size*0.75).floor()]});
                    if axis == "width" {
                        fields["mount_width_mm"] = json!({"type":"number","enum":[(size*0.25).floor(),(size*0.5).floor()]});
                    }
                }
            }
        }
    }
}

/// A single centered guide replaces the first face mate at the home pose.
pub fn constrain(motion: Motion, index: usize, action: &mut Value) {
    if matches!(motion, Motion::Part | Motion::Carousel) {
        return;
    }
    let source = action["inputs"]["source"]
        .as_str()
        .unwrap_or("")
        .to_lowercase();
    let cut = ["pocket", "opening", "cut", "slot", "hole", "window"]
        .iter()
        .any(|word| source.contains(word));
    let fields = &mut action["response_schema"]["properties"];
    if (motion != Motion::Inspection && index == 1) || matches!(motion, Motion::Xy | Motion::Xyc) {
        if let Some(parents) = fields["mates"]["properties"].as_object_mut() {
            for mate in parents.values_mut() {
                *mate = json!({"type":"object","properties":{"parent_face":{"type":"string","enum":["top"]},"child_face":{"type":"string","enum":["bottom"]}},"required":["parent_face","child_face"],"additionalProperties":false});
            }
        }
    }
    if !cut {
        fields["features"] = json!({"enum":[[]]});
        action["inputs"]
            .as_object_mut()
            .unwrap()
            .remove("suggested_cut");
        action["instructions"]=json!("Use solid stock. Copy the mounting face from the source, defaulting to the parent top. Omit unrequested offsets and turns. Where allowed, use roll_deg for signed degrees about the outward parent normal. Never combine it with quarter_turns.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guided::Run;

    #[test]
    fn component_names_and_edges_share_the_same_normalization() {
        let mut graph = json!({"components":[{"id":" left  post "},{"id":"top plate"}],
            "mounts":[{"parent_id":"left post","supported_id":"top plate"}]});
        normalize_names(&mut graph);
        assert_eq!(graph["components"][0]["id"], "left_post");
        assert_eq!(graph["components"][1]["id"], "top_plate");
        assert_eq!(
            graph["mounts"][0],
            json!({"parent_id":"left_post","supported_id":"top_plate"})
        );
    }

    #[test]
    fn selection_repair_preserves_domain_coverage_and_rejects_duplicate_flags() {
        let run = Run::new("scope", "Design a passive structure", 2).unwrap();
        let mut action = run.turn()["next_action"].clone();
        let extras = local_selection(&mut action);
        let flags = repair_schema(&mut action);
        let choice = json!({"capability":"physical_structure","reason":"mount"});
        let reply = json!({"requested":[choice,{"capability":"mechanical_motion","reason":"hinge"},
            {"capability":"thermal","reason":"heat"}]});
        let decision = normalize_selection(repair_answer(reply, &flags).unwrap(), &extras).unwrap();
        assert_eq!(decision["scope"]["physical_structure"], true);
        assert_eq!(decision["scope"]["wiring"], false);
        assert_eq!(decision["scope"]["domains"], json!(["thermal"]));
        assert_eq!(
            decision["reasons"],
            json!({"mechanical":"mount hinge","thermal":"heat"})
        );
        assert!(repair_answer(json!({"requested":[choice,choice]}), &flags).is_none());
        assert!(repair_answer(
            json!({"requested":[{"capability":"fake","reason":"test"}]}),
            &flags
        )
        .is_none());
    }
}
#[cfg(test)]
mod stage_tests {
    use super::*;

    #[test]
    fn propose_only_missing_dimensions() {
        let mut action = json!({
            "kind":"refine_specification",
            "inputs":{"fixed":{"width_mm":45},"supports":{"bed":{
                "dimensions_mm":{"width":120,"height":80,"thickness":12}
            }}},
            "response_schema":{"properties":{"height_mm":{},"thickness_mm":{},"mount_width_mm":{}}}
        });
        envelope(Motion::Linear, &mut action);
        let fields = &action["response_schema"]["properties"];
        assert!(fields.get("width_mm").is_none());
        assert_eq!(fields["height_mm"]["enum"], json!([40., 52., 60.]));
        assert_eq!(action["inputs"]["fixed"]["width_mm"], 45);
    }

    #[test]
    fn only_first_moving_mate_is_constrained() {
        let original = json!({
            "inputs":{"source":"carriage","suggested_cut":{}},
            "response_schema":{"properties":{
                "features":{"maxItems":5},"mates":{"properties":{"bed":{}}}
            }}
        });
        for (motion, i, lock) in [
            (Motion::Linear, 1, true),
            (Motion::Index, 1, true),
            (Motion::Inspection, 1, false),
            (Motion::Linear, 2, false),
        ] {
            let mut action = original.clone();
            constrain(motion, i, &mut action);
            let fields = &action["response_schema"]["properties"];
            assert_eq!(
                fields["mates"]["properties"]["bed"]["properties"]["parent_face"]["enum"]
                    == json!(["top"]),
                lock
            );
            assert_eq!(fields["features"]["enum"], json!([[]]));
            assert!(action["inputs"].get("suggested_cut").is_none());
        }
        let mut pocket = original;
        pocket["inputs"]["source"] = json!("carriage with pocket");
        constrain(Motion::Linear, 1, &mut pocket);
        assert_eq!(
            pocket["response_schema"]["properties"]["features"]["maxItems"],
            5
        );
    }
}

#[cfg(test)]
mod serial_tests {
    use super::*;
    #[test]
    fn repeated_capability_reasons_are_checked_before_grouping() {
        let items = json!({"requested":[{"capability":"physical_structure","reason":"bed"},{"capability":"physical_structure","reason":"tray"}]});
        let grouped = group_reasons(items.clone()).unwrap();
        assert_eq!(grouped["requested"][0]["reason"], "bed tray");
        let mut broken = items;
        broken["requested"][0]["reason"] = json!("");
        assert!(group_reasons(broken).is_none());
    }
    #[test]
    fn explicit_rotary_axis_is_not_optional() {
        let task = motion_task("Build a precision XYC stage");
        assert_eq!(
            task["response_schema"]["properties"]["motion"]["enum"],
            json!(["xyc", "unsupported"])
        );
    }
}
