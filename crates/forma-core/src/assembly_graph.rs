//! Cross-domain port binding for pinned scenes. This pass performs no time stepping.
use crate::{Error, Scene};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

type Point = [f64; 3];
type Result<T> = std::result::Result<T, Error>;
fn err(path: &str, reason: &str) -> Error {
    Error::new("ASSEMBLY_GRAPH", path, reason)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Study {
    schema_id: String,
    scene_id: String,
    revision: u64,
    length_unit: String,
    parts: Vec<Part>,
    links: Vec<Link>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    id: String,
    digest: String,
    model: String,
    ports: Vec<Port>,
    #[serde(default)]
    travel: Point,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Port {
    id: String,
    domain: Domain,
    output: bool,
    unit: String,
    offset: Point,
    #[serde(default)]
    axis: Option<String>,
    #[serde(default)]
    limits: Option<[f64; 2]>,
}
#[derive(Deserialize, Serialize, PartialEq, Eq, Copy, Clone)]
#[serde(rename_all = "snake_case")]
enum Domain {
    Positive,
    Return,
    Signal,
    Shaft,
    Linear,
    Thermal,
}
impl Domain {
    fn wired(self) -> bool {
        matches!(self, Self::Positive | Self::Return | Self::Signal)
    }
    fn unit(self) -> &'static str {
        match self {
            Self::Positive | Self::Return => "V",
            Self::Signal => "1",
            Self::Shaft => "rad/s",
            Self::Linear => "m/s",
            Self::Thermal => "K",
        }
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Link {
    id: String,
    from: String,
    to: String,
    wire: Option<Wire>,
    #[serde(default)]
    plug: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    length: f64,
    slack: f64,
    radius: f64,
    via: Vec<Point>,
    limits: [f64; 2],
}
struct Terminal<'a> {
    owner: &'a str,
    port: &'a Port,
    position: Point,
}
struct Envelope {
    lo: Point,
    hi: Point,
}

fn name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
fn metric(x: f64, k: f64, path: &str) -> Result<f64> {
    let v = x * k;
    if !v.is_finite() || v.abs() > 1e6 {
        return Err(err(path, "length outside supported range"));
    }
    Ok(v)
}
fn convert(p: &mut Point, k: f64, path: &str) -> Result<()> {
    for x in p {
        *x = metric(*x, k, path)?
    }
    Ok(())
}
fn distance(a: Point, b: Point) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

// Slab intersection against the swept box enlarged by the conductor radius.
fn intersects(a: Point, b: Point, bounds: &Envelope, r: f64) -> bool {
    let (mut start, mut end) = (0f64, 1f64);
    for i in 0..3 {
        let (lo, hi) = (bounds.lo[i] - r, bounds.hi[i] + r);
        let d = b[i] - a[i];
        if d == 0. {
            if a[i] < lo || a[i] > hi {
                return false;
            }
        } else {
            let (u, v) = ((lo - a[i]) / d, (hi - a[i]) / d);
            start = start.max(u.min(v));
            end = end.min(u.max(v));
        }
    }
    start <= end
}

fn covers(cap: [f64; 2], load: [f64; 2]) -> bool {
    cap.iter()
        .chain(load.iter())
        .all(|x| x.is_finite() && *x > 0.)
        && cap[0] >= load[0]
        && cap[1] >= load[1]
}

fn route(
    w: &mut Wire,
    a: &Terminal,
    b: &Terminal,
    boxes: &BTreeMap<&str, Envelope>,
    k: f64,
    path: &str,
) -> Result<f64> {
    w.length = metric(w.length, k, path)?;
    w.radius = metric(w.radius, k, path)?;
    w.slack = metric(w.slack, k, path)?;
    if w.radius <= 0.
        || w.slack < 0.
        || w.length <= 0.
        || w.via.len() > 64
        || !covers(w.limits, a.port.limits.unwrap())
    {
        return Err(err(path, "invalid wire dimensions, route or rating"));
    }
    let mut prev = a.position;
    let mut length = 0.;
    for v in &mut w.via {
        convert(v, k, path)?
    }
    for next in w.via.iter().copied().chain([b.position]) {
        for (&id, bounds) in boxes {
            if id != a.owner && id != b.owner && intersects(prev, next, bounds, w.radius) {
                return Err(err(
                    path,
                    &format!("route intersects swept envelope of {id}"),
                ));
            }
        }
        length += distance(prev, next);
        prev = next;
    }
    if length + w.slack > w.length + 1e-10 {
        return Err(err(
            &format!("{path}.length"),
            "insufficient reach including slack",
        ));
    }
    Ok(length)
}

/// Compile a versioned assembly declaration against the authoritative scene.
/// The returned graph, projections and BOM use SI lengths and sorted stable IDs.
pub fn compile(scene: &Scene, input: &str) -> Result<Value> {
    scene.validate()?;
    let mut s: Study = serde_json::from_str(input).map_err(|e| err("$", &e.to_string()))?;
    if s.schema_id != "forma.assembly/1" {
        return Err(err("schema_id", "unsupported assembly"));
    }
    if s.scene_id != scene.id || s.revision != scene.revision {
        return Err(err("revision", "stale scene binding"));
    }
    let k = match s.length_unit.as_str() {
        "m" => 1.,
        "mm" => 0.001,
        _ => return Err(err("length_unit", "expected m or mm")),
    };
    if s.parts.is_empty() || s.parts.len() > 256 || s.links.is_empty() || s.links.len() > 512 {
        return Err(err("$", "invalid assembly size"));
    }
    let mut boxes: BTreeMap<&str, Envelope> = BTreeMap::new();
    let mut ports = BTreeMap::new();
    let mut bom = BTreeMap::new();
    for part in &mut s.parts {
        let id = part.id.as_str();
        let path = format!("parts.{id}");
        if !name(id)
            || boxes.contains_key(id)
            || !name(&part.model)
            || part.ports.is_empty()
            || part.ports.len() > 64
        {
            return Err(err(&path, "invalid or duplicate part, model or port count"));
        }
        let inst = scene
            .instances
            .iter()
            .find(|i| i.id == id)
            .ok_or_else(|| err(&path, "missing instance"))?;
        let asset = scene
            .assets
            .iter()
            .find(|x| x.id == inst.asset_id && x.filesystem_version == inst.asset_version)
            .ok_or_else(|| err(&path, "missing asset revision"))?;
        if asset.source_digest != part.digest {
            return Err(err(&format!("{path}.digest"), "stale geometry"));
        }
        if inst.parent_id.is_some() || inst.transform.rotation_xyz_deg != [0.; 3] {
            return Err(err(&path, "requires axis-aligned root placement"));
        }
        let center = inst.transform.translation_m;
        convert(&mut part.travel, k, &path)?;
        let half = asset.dimensions_xyz_m.map(|x| x / 2.);
        if half.contains(&0.) {
            return Err(err(&path, "expected solid envelope"));
        }
        if part.travel != [0.; 3] && !part.ports.iter().any(|p| p.domain == Domain::Linear) {
            return Err(err(
                &format!("{path}.travel"),
                "travel requires a linear port",
            ));
        }
        let mut bounds = Envelope {
            lo: center,
            hi: center,
        };
        for i in 0..3 {
            metric(center[i], 1., &path)?;
            metric(half[i], 1., &path)?;
            bounds.lo[i] += part.travel[i].min(0.) - half[i];
            bounds.hi[i] += part.travel[i].max(0.) + half[i];
        }
        for (&other, x) in &boxes {
            if (0..3).all(|i| bounds.lo[i] < x.hi[i] - 1e-9 && bounds.hi[i] > x.lo[i] + 1e-9) {
                return Err(err(&path, &format!("swept overlap with {other}")));
            }
        }
        boxes.insert(id, bounds);
        bom.insert(id,json!({"asset":asset.id,"version":inst.asset_version,"cloud_version":inst.cloud_version_id,"project_revision":asset.project_revision,"digest":part.digest,"model":part.model,"center_m":center,"travel_m":part.travel}));
        for p in &mut part.ports {
            let key = format!("{id}.{}", p.id);
            if !name(&p.id) || ports.contains_key(&key) {
                return Err(err(&key, "invalid or duplicate terminal"));
            }
            if p.unit != p.domain.unit() {
                return Err(err(&format!("{key}.unit"), "incompatible domain unit"));
            }
            let oriented = matches!(p.domain, Domain::Shaft | Domain::Linear);
            if (oriented && !matches!(p.axis.as_deref(), Some("X" | "Y" | "Z")))
                || (!oriented && p.axis.is_some())
            {
                return Err(err(&format!("{key}.axis"), "invalid axis"));
            }
            if p.domain.wired() != p.limits.is_some() || p.limits.is_some_and(|v| !covers(v, v)) {
                return Err(err(&format!("{key}.limits"), "invalid V/A rating"));
            }
            if p.domain.wired() && part.travel != [0.; 3] {
                return Err(err(
                    &key,
                    "moving wire endpoints require a flexible route model",
                ));
            }
            if p.domain == Domain::Linear {
                let axis = match p.axis.as_deref() {
                    Some("X") => 0,
                    Some("Y") => 1,
                    _ => 2,
                };
                if (0..3).any(|i| i != axis && part.travel[i] != 0.) {
                    return Err(err(&format!("{path}.travel"), "off-axis travel"));
                }
            }
            convert(&mut p.offset, k, &key)?;
            if (0..3).any(|i| p.offset[i].abs() > half[i] + 1e-9) {
                return Err(err(&format!("{key}.offset"), "outside asset"));
            }
            ports.insert(
                key,
                Terminal {
                    owner: id,
                    port: p,
                    position: std::array::from_fn(|i| center[i] + p.offset[i]),
                },
            );
        }
    }
    for inst in &scene.instances {
        if !boxes.contains_key(inst.id.as_str()) {
            return Err(err(&format!("parts.{}", inst.id), "missing scene instance"));
        }
    }
    let mut used = BTreeSet::new();
    let mut schematic = BTreeMap::new();
    let mut netlist = BTreeMap::new();
    let mut mechanical = BTreeMap::new();
    let mut thermal = BTreeMap::new();
    let mut harness = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for link in &mut s.links {
        let id = link.id.as_str();
        let path = format!("links.{id}");
        if !name(id) || !ids.insert(id) || bom.contains_key(id) {
            return Err(err(&path, "invalid or duplicate link id"));
        }
        let mut resolve = |key: &str, field: &str| -> Result<&Terminal> {
            let at = format!("{path}.{field}");
            let t = ports.get(key).ok_or_else(|| err(&at, "unknown terminal"))?;
            if !used.insert(key.to_owned()) {
                return Err(err(&at, "terminal already connected"));
            }
            Ok(t)
        };
        let a = resolve(&link.from, "from")?;
        let b = resolve(&link.to, "to")?;
        let d = a.port.domain;
        if a.owner == b.owner
            || !a.port.output
            || b.port.output
            || d != b.port.domain
            || a.port.axis != b.port.axis
        {
            return Err(err(
                &format!("{path}.to"),
                "incompatible direction, domain, polarity or axis",
            ));
        }
        let edge = json!([link.from, link.to]);
        if d.wired() {
            if !covers(b.port.limits.unwrap(), a.port.limits.unwrap()) {
                return Err(err(&format!("{path}.to"), "receiver rating exceeded"));
            }
            let closed = match (&mut link.wire, link.plug) {
                (Some(w), false) => {
                    let length = route(w, a, b, &boxes, k, &format!("{path}.wire"))?;
                    harness.insert(id, json!({"wire":w,"route_m":length,"ends":edge}));
                    bom.insert(
                        id,
                        json!({"model":"wire","length_m":w.length,"limits":w.limits}),
                    );
                    true
                }
                (None, true) => distance(a.position, b.position) <= 1e-6,
                _ => return Err(err(&path, "expected one wire or plug")),
            };
            schematic.insert(id, json!({"ends":edge,"engaged":closed}));
            if closed {
                netlist.insert(id, edge);
            }
        } else {
            if link.wire.is_some() || link.plug {
                return Err(err(&path, "unexpected electrical connection"));
            }
            if d == Domain::Thermal {
                thermal.insert(id, edge);
            } else {
                if d == Domain::Shaft && distance(a.position, b.position) > 1e-6 {
                    return Err(err(&path, "shaft mounting mismatch"));
                }
                if d == Domain::Linear {
                    let axis = match a.port.axis.as_deref() {
                        Some("X") => 0,
                        Some("Y") => 1,
                        _ => 2,
                    };
                    if (0..3).any(|i| i != axis && (a.position[i] - b.position[i]).abs() > 1e-6) {
                        return Err(err(&path, "linear mounting mismatch"));
                    }
                }
                mechanical.insert(id, edge);
            }
        }
    }
    if let Some(key) = ports.keys().find(|p| !used.contains(*p)) {
        return Err(err(key, "unbound terminal"));
    }
    let pins: BTreeMap<_, _> = ports
        .iter()
        .map(|(id, t)| (id, json!({"port":t.port,"position_m":t.position})))
        .collect();
    Ok(
        json!({"schema_id":"forma.assembly.graph/1","scene_id":scene.id,"revision":scene.revision,"length_unit":"m","bom":bom,"pins":pins,"schematic":schematic,"netlist":netlist,"mechanical":mechanical,"thermal":thermal,"harness":harness}),
    )
}
