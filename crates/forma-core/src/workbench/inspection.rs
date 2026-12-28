//! Read-only inspection of pinned STEP solids and explicitly scaled binary STL meshes.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(tag = "format", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Step {
        sha256: String,
        bounds_mm: Option<[P; 2]>,
        bind: Option<String>,
        #[serde(default)]
        topology: bool,
        select: Option<String>,
    },
    BinaryStl {
        sha256: String,
        unit: String,
    },
}

/// Inspect an immutable byte stream. A binding always names a single occurrence.
pub fn inspect(bytes: &[u8], request: &str) -> R<Value> {
    let query: Request = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let pin = match &query {
        Request::Step { sha256, .. } | Request::BinaryStl { sha256, .. } => sha256,
    };
    if format!("{:x}", Sha256::digest(bytes)) != *pin {
        return Err("Source digest mismatch".into());
    }
    match query {
        Request::BinaryStl { sha256, unit } => mesh_import(bytes, &sha256, &unit),
        Request::Step {
            sha256,
            bounds_mm,
            bind,
            topology,
            select,
        } => {
            let text = std::str::from_utf8(bytes).map_err(|_| "Expected STEP text")?;
            let (nodes, mut report) = read(text)?;
            report["sha256"] = json!(sha256);
            if let Some(expected) = bounds_mm {
                check_bounds(&report, expected)?;
            }
            if bind.is_some() || topology || select.is_some() {
                let path = bind.as_deref().unwrap_or("single");
                let matches: Vec<_> = report["solids"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| path == "single" || s["path"] == path)
                    .collect();
                let [(index, solid)] = matches.as_slice() else {
                    return Err("Expected exactly one occurrence".into());
                };
                let index = *index;
                report["binding"] = json!({"sha256":sha256,"solid":solid});
                if topology || select.is_some() {
                    report["topology"] = graph(&nodes[index], select.as_deref())?;
                }
            }
            Ok(report)
        }
    }
}

fn check_bounds(report: &Value, expected: [P; 2]) -> R<()> {
    let actual: [P; 2] =
        serde_json::from_value(report["bounds_mm"].clone()).map_err(|e| e.to_string())?;
    if actual
        .iter()
        .flatten()
        .zip(expected.iter().flatten())
        .any(|(a, b)| (a - b).abs() > 1e-6)
    {
        return Err("Declared STEP envelope mismatch".into());
    }
    Ok(())
}

/// Reopen the exact exported bytes before making a native publication visible.
pub(super) fn verify_export(
    text: &str,
    measures: &[(f64, [P; 2])],
    volume: f64,
    envelope: [P; 2],
) -> R<()> {
    let (_, r) = read(text)?;
    if r["solids"].as_array().unwrap().len() != measures.len()
        || (r["volume_mm3"].as_f64().unwrap() - volume).abs() > 1e-6_f64.max(volume * 1e-9)
    {
        return Err("STEP reimport count or volume mismatch".into());
    }
    for (solid, (expected, limits)) in r["solids"].as_array().unwrap().iter().zip(measures) {
        check_bounds(solid, *limits)?;
        if (solid["volume_mm3"].as_f64().unwrap() - expected).abs() > 1e-6_f64.max(expected * 1e-9)
        {
            return Err("STEP component volume mismatch".into());
        }
    }
    check_bounds(&r, envelope)
}

pub(super) fn read(text: &str) -> R<(Vec<Node>, Value)> {
    let mut doc: Value =
        serde_json::from_str(&Design::import_step(text)?).map_err(|e| e.to_string())?;
    let nodes: Vec<Node> =
        serde_json::from_value(doc["nodes"].take()).map_err(|e| e.to_string())?;
    let mut report = doc["step_properties"].take();
    let solids = report["solids"]
        .as_array_mut()
        .ok_or("Expected closed STEP solids")?;
    let paths = nodes
        .first()
        .and_then(|n| n.step_assembly.as_ref())
        .map(|tree| tree.solid_paths())
        .unwrap_or_else(|| {
            (0..nodes.len())
                .map(|i| format!("root/solid/{i}"))
                .collect()
        });
    if nodes.is_empty() || nodes.len() != solids.len() || nodes.len() != paths.len() {
        return Err("Invalid STEP occurrences".into());
    }
    let mut total = 0.;
    let mut corners = vec![];
    for ((s, n), path) in solids.iter_mut().zip(&nodes).zip(paths) {
        let v = s["volume_mm3"]
            .as_f64()
            .filter(|v| *v > 0.)
            .ok_or("Invalid STEP volume")?;
        total += v;
        let envelope = extrema(n)?;
        corners.extend(envelope);
        s["bounds_mm"] = json!(envelope);
        s["path"] = json!(path);
    }
    report["bounds_mm"] = json!(bounds(&vec![corners]));
    report["volume_mm3"] = json!(total);
    report["kind"] = json!("step_solids");
    Ok((nodes, report))
}

// Project world axes into the section plane to include interior extrema of trimmed arcs.
fn extrema(node: &Node) -> R<[P; 2]> {
    let Kind::Imported { layers } = &node.feature else {
        return Err("Inspection requires sectional solids".into());
    };
    let pose = node.pose;
    let u = rotate(BASIS[0], pose);
    let v = rotate(BASIS[1], pose);
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for layer in layers {
        let mut include = |p: P| {
            for z in [layer.lo, layer.hi] {
                let q = add([pose.x, pose.y, pose.z], rotate([p[0], p[1], z], pose));
                for i in 0..3 {
                    lo[i] = lo[i].min(q[i]);
                    hi[i] = hi[i].max(q[i]);
                }
            }
        };
        for e in layer.loops.iter().flatten() {
            include(e.a);
            include(e.b);
            if let Some(c) = e.center {
                for i in 0..3 {
                    let axis = [u[i], v[i], 0.];
                    if norm(axis) > 1e-14 {
                        for r in [e.radius(), -e.radius()] {
                            let p = add(c, mul(unit(axis), r));
                            if e.param(p).is_some() {
                                include(p)
                            }
                        }
                    }
                }
            }
        }
    }
    Ok([lo, hi])
}

// For a straight prism, each edge is the intersection of exactly two oriented faces.
// Direction IDs survive resizing. Refuse repeated normals rather than guessing a split.
fn graph(node: &Node, select: Option<&str>) -> R<Value> {
    let Kind::Imported { layers } = &node.feature else {
        return Err("Expected prism".into());
    };
    let [layer] = layers.as_slice() else {
        return Err("Expected one prismatic layer".into());
    };
    let mut faces = BTreeMap::<String, Vec<String>>::new();
    let mut edges = BTreeMap::new();
    let mut face = |normal: P| -> R<String> {
        let key = rotate(normal, node.pose).map(|x| (x * 1e9).round() as i64);
        let id = format!("face/{},{},{}", key[0], key[1], key[2]);
        if faces.insert(id.clone(), vec![]).is_some() {
            return Err("Ambiguous or split face".into());
        }
        Ok(id)
    };
    let caps = [face(BASIS[2])?, face(mul(BASIS[2], -1.))?];
    let mut pairs = vec![];
    for wire in &layer.loops {
        let mut sides = vec![];
        for e in wire {
            if e.center.is_some() {
                return Err("Expected straight prism edges".into());
            }
            sides.push(face(unit(cross(sub(e.b, e.a), BASIS[2])))?);
        }
        for (i, side) in sides.iter().enumerate() {
            for other in [&caps[0], &caps[1], &sides[(i + 1) % sides.len()]] {
                let mut pair = [side.clone(), other.clone()];
                pair.sort();
                pairs.push(pair);
            }
        }
    }
    for pair in pairs {
        let key = format!("edge/{}+{}", pair[0], pair[1]);
        for id in &pair {
            faces.get_mut(id).unwrap().push(key.clone());
        }
        if edges.insert(key, pair).is_some() {
            return Err("Ambiguous edge".into());
        }
    }
    for ids in faces.values_mut() {
        ids.sort();
    }
    if let Some(id) = select {
        if !faces.contains_key(id) && !edges.contains_key(id) {
            return Err("Missing subshape".into());
        }
    }
    Ok(json!({"faces":faces,"edges":edges,"selected":select}))
}

fn mesh_import(bytes: &[u8], sha: &str, unit: &str) -> R<Value> {
    let scale = match unit {
        "mm" => 1.,
        "cm" => 10.,
        "inch" => 25.4,
        _ => return Err("Unknown STL unit".into()),
    };
    let word = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap());
    let n = word(bytes.get(80..84).ok_or("Missing STL header")?) as usize;
    if !(1..=100_000).contains(&n) || bytes.len() != 84 + 50 * n {
        return Err("Invalid binary STL length".into());
    }
    let mut triangles = Vec::with_capacity(n);
    for facet in bytes[84..].as_chunks::<50>().0 {
        let mut xyz = [[0.; 3]; 4];
        for (dst, src) in xyz.iter_mut().flatten().zip(facet.as_chunks::<4>().0) {
            *dst = f32::from_bits(word(src)) as f64;
            if !dst.is_finite() {
                return Err("Nonfinite STL facet".into());
            }
        }
        let [normal, a, b, c] = xyz;
        let area = cross(sub(b, a), sub(c, a));
        if norm(area) == 0. || (norm(normal) > 0. && dot(normal, area) <= 0.) {
            return Err("Invalid STL facet winding or area".into());
        }
        triangles.push([a, b, c].map(|p| mul(p, scale)));
    }
    Ok(
        json!({"kind":"triangle_mesh","sha256":sha,"source_unit":unit,"triangles_mm":triangles,"triangle_count":n}),
    )
}
