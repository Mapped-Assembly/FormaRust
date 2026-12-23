//! Ordered appearance layers in metric face coordinates.
mod export;
use super::{Channels, Design, Layer, R};
use crate::workbench::{
    dot,
    finish::{anchor, Target},
    norm, sub, unit, Kind, Node,
};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

type Pair = [f64; 2];

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub(in crate::workbench::finish) struct Coating {
    color: Option<[f64; 3]>,
    // Left, bottom, width and height, relative to the pattern origin.
    region_mm: Option<[f64; 4]>,
    stencil: Option<Vec<String>>,
    wear_mm: f64,
    variation: f64,
    opacity: Option<f64>,
}

impl Coating {
    pub(in crate::workbench::finish) fn validate(&self) -> R<()> {
        if !(0.0..=1.).contains(&self.variation)
            || !(0.0..=1.).contains(&self.opacity.unwrap_or(1.))
            || !(0.0..=1e6).contains(&self.wear_mm)
            || self
                .color
                .is_some_and(|c| c.iter().any(|x| !(0.0..=1.).contains(x)))
            || self.region_mm.is_some_and(|[x, y, w, h]| {
                x.abs() > 1e6
                    || y.abs() > 1e6
                    || !(0.001..=1e6).contains(&w)
                    || !(0.001..=1e6).contains(&h)
            })
        {
            return Err("Invalid coating range or region".into());
        }
        if let Some(rows) = &self.stencil {
            if self.region_mm.is_none()
                || !(1..=64).contains(&rows.len())
                || !(1..=256).contains(&rows[0].len())
                || rows.iter().any(|s| {
                    s.len() != rows[0].len() || !s.bytes().all(|x| matches!(x, b'0' | b'1'))
                })
            {
                return Err("Expected a rectangular binary stencil inside a region".into());
            }
        }
        Ok(())
    }
    fn coverage(&self, [x, y]: Pair, edge: f64, phase: f64) -> f64 {
        if let Some([l, b, w, h]) = self.region_mm {
            let (u, v) = ((x - l) / w, (y - b) / h);
            if !(0.0..1.).contains(&u) || !(0.0..1.).contains(&v) {
                return 0.;
            }
            if let Some(rows) = &self.stencil {
                let row = &rows[rows.len() - 1 - (v * rows.len() as f64) as usize];
                if row.as_bytes()[(u * row.len() as f64) as usize] == b'0' {
                    return 0.;
                }
            }
        }
        let mut alpha = self.opacity.unwrap_or(1.);
        if self.wear_mm > 0. {
            let noise = 0.5
                * ((x * 1.7 + y * 2.3 + phase * TAU).sin()
                    + (x * 4.1 - y * 3.7 + phase * 17.).sin());
            let depth = self.wear_mm * (1. + self.variation * noise * 0.95);
            let t = (edge / depth).clamp(0., 1.);
            alpha *= t * t * (3. - 2. * t);
        }
        alpha
    }
}

struct Face<'a> {
    node: &'a Node,
    target: Target,
    size: Pair,
    disk: bool,
    layers: Vec<(&'a Layer, f64, Option<usize>)>,
}

impl Design {
    fn stack<'a>(&'a self, owner: u32, id: &str) -> R<Face<'a>> {
        let node = self
            .nodes
            .iter()
            .find(|n| n.id == owner)
            .ok_or("Missing finish owner")?;
        let recipe = node.finish.as_ref().ok_or("Missing finish")?;
        let selected = recipe
            .layers
            .iter()
            .find(|l| l.id == id)
            .ok_or("Missing layer")?;
        let target = selected.target;
        let mut disk = false;
        let size = match &node.feature {
            Kind::Extrude { profile, height } => {
                anchor::validate(&self.nodes, node, selected)?;
                match self
                    .nodes
                    .iter()
                    .find(|n| n.id == *profile)
                    .map(|n| &n.feature)
                {
                    Some(Kind::Rectangle { width, height, .. }) => [*width, *height],
                    Some(Kind::Circle { radius, .. }) if target == Target::Cylinder => {
                        [radius * TAU, *height]
                    }
                    Some(Kind::Circle { radius, .. }) => {
                        disk = true;
                        [2. * radius; 2]
                    }
                    _ => return Err("Unsupported stack profile".into()),
                }
            }
            Kind::Surface { surface: s } => {
                let n = &s.net;
                let p = |a: [f64; 4]| [a[0], a[1], a[2]];
                if n.len() != 2
                    || n[0].len() != 2
                    || s.trims
                        .iter()
                        .any(|t| t.handles.iter().any(Option::is_some))
                    || n.iter().flatten().any(|a| a[3] != n[0][0][3])
                {
                    return Err("Stack requires an affine sheet with straight trims".into());
                }
                let u = sub(p(n[1][0]), p(n[0][0]));
                let v = sub(p(n[0][1]), p(n[0][0]));
                if norm(u) < 1e-9
                    || norm(v) < 1e-9
                    || dot(unit(u), unit(v)).abs() > 1e-10
                    || norm(sub(sub(p(n[1][1]), p(n[0][1])), u)) > 1e-8
                {
                    return Err("Stack requires rectangular metric axes".into());
                }
                [norm(u), norm(v)]
            }
            _ => return Err("Unsupported stack target".into()),
        };
        let mut layers = Vec::new();
        for l in recipe.layers.iter().filter(|l| l.target == target) {
            let source = l
                .mask
                .as_ref()
                .map(|id| {
                    layers
                        .iter()
                        .position(|(m, _, _): &(&Layer, _, _)| m.id == *id)
                        .ok_or("Missing mask")
                })
                .transpose()?;
            layers.push((l, self.finish_phase(owner, &l.id)?, source));
        }
        Ok(Face {
            node,
            target,
            size,
            disk,
            layers,
        })
    }
    /// Composite every layer on the selected face, in recipe order.
    pub fn finish_stack(&self, owner: u32, id: &str, u: f64, v: f64) -> R<String> {
        if ![u, v].iter().all(|t| (0.0..=1.).contains(t)) {
            return Err("Expected normalized UV".into());
        }
        let face = self.stack(owner, id)?;
        let (channels, alpha, edge) = face
            .sample([u, v], 0.)
            .ok_or("Finish clipped by trim or profile")?;
        Ok(serde_json::json!({"channels":channels,"alpha":alpha,"edge_mm":edge}).to_string())
    }
    /// Row-major full face. Eight material channels then alpha. Holes are transparent.
    pub fn finish_map(&self, owner: u32, id: &str, width: u32, height: u32) -> R<Vec<f32>> {
        if !(1..=512).contains(&width) || !(1..=512).contains(&height) {
            return Err("Invalid finish map dimensions".into());
        }
        let face = self.stack(owner, id)?;
        let footprint = (face.size[0] / width as f64).max(face.size[1] / height as f64);
        let mut out = Vec::with_capacity((width * height * 9) as usize);
        for y in 0..height {
            for x in 0..width {
                let q = [
                    (x as f64 + 0.5) / width as f64,
                    1. - (y as f64 + 0.5) / height as f64,
                ];
                if let Some((c, a, _)) = face.sample(q, footprint) {
                    let [r, g, b] = c.base_color;
                    let [i, j, k] = c.normal_ts;
                    out.extend([r, g, b, c.metallic, c.roughness, i, j, k, a].map(|x| x as f32));
                } else {
                    out.extend([0.; 9]);
                }
            }
        }
        Ok(out)
    }
}
impl Face<'_> {
    fn edge(&self, [u, v]: Pair) -> Option<f64> {
        let [w, h] = self.size;
        if self.disk {
            let d = (0.5 - (u - 0.5).hypot(v - 0.5)) * w;
            return (d >= 0.).then_some(d);
        }
        let mut d = v.min(1. - v) * h;
        if self.target == Target::Cylinder {
            return Some(d);
        }
        d = d.min(u.min(1. - u) * w);
        if let Kind::Surface { surface: s } = &self.node.feature {
            if s.cut([u, v]) {
                return None;
            }
            for t in &s.trims {
                for (a, b) in t.points.iter().zip(t.points.iter().cycle().skip(1)) {
                    let (x, y) = ((u - a[0]) * w, (v - a[1]) * h);
                    let (i, j) = ((b[0] - a[0]) * w, (b[1] - a[1]) * h);
                    let k = ((x * i + y * j) / (i * i + j * j)).clamp(0., 1.);
                    d = d.min((x - k * i).hypot(y - k * j));
                }
            }
        }
        Some(d)
    }
    fn sample(&self, q: Pair, px: f64) -> Option<(Channels, f64, f64)> {
        let edge = self.edge(q)?;
        let mut coverage = [0.; 32];
        let mut alpha = 0.;
        let mut result = Channels {
            base_color: [0.; 3],
            metallic: 0.,
            roughness: 1.,
            height_mm: 0.,
            normal_ts: [0., 0., 1.],
        };
        for (index, &(l, phase, source)) in self.layers.iter().enumerate() {
            let [u, v] = l.origin_uv.unwrap_or([0.5; 2]);
            let mut x = q[0] - u;
            if self.target == Target::Cylinder {
                x = (x + 0.5).rem_euclid(1.) - 0.5;
            }
            let mm = [
                x * self.size[0],
                (q[1] - v)
                    * self.size[1]
                    * if self.target == Target::StartCap {
                        -1.
                    } else {
                        1.
                    },
            ];
            let a = l
                .coating
                .as_ref()
                .map_or(1., |c| c.coverage(mm, edge, phase))
                * source.map_or(1., |i| coverage[i]);
            coverage[index] = a;
            if a == 0. {
                continue;
            }
            let mut top = l.channels(phase, mm, px);
            if let Some(rgb) = l.coating.as_ref().and_then(|c| c.color) {
                top.base_color = rgb;
            }
            alpha = a + (1. - a) * alpha;
            let t = a / alpha;
            let mix = |x: f64, y: f64| x * (1. - t) + y * t;
            for i in 0..3 {
                result.base_color[i] = mix(result.base_color[i], top.base_color[i]);
                result.normal_ts[i] = mix(result.normal_ts[i], top.normal_ts[i]);
            }
            result.normal_ts = unit(result.normal_ts);
            result.metallic = mix(result.metallic, top.metallic);
            result.roughness = mix(result.roughness, top.roughness);
            result.height_mm = mix(result.height_mm, top.height_mm);
        }
        Some((result, alpha, edge))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    const LOAD: &str = include_str!("../../../../../../fixtures/surface-recipes/wear.json");
    fn load() -> Value {
        serde_json::from_str(LOAD).unwrap()
    }
    fn sample(d: &Design, u: f64, v: f64) -> Value {
        serde_json::from_str(&d.finish_stack(1, "paint", u, v).unwrap()).unwrap()
    }
    #[test]
    fn wear_is_metric_seeded_and_reversible() {
        let mut d = Design::default();
        let mut cmd = load();
        d.edit(0, LOAD, false).unwrap();
        let map = d.finish_map(1, "steel", 100, 60).unwrap();
        assert_eq!(map, d.finish_map(1, "paint", 100, 60).unwrap());
        let worn = sample(&d, 0., 0.5);
        assert_eq!(worn["channels"]["metallic"], 1.);
        let original = sample(&d, 0.03, 0.5);
        let recipe = &mut cmd["nodes"][0]["finish"];
        recipe["seed"] = json!(74);
        d.edit(1, &cmd.to_string(), false).unwrap();
        assert_ne!(
            sample(&d, 0.03, 0.5)["channels"]["metallic"],
            original["channels"]["metallic"]
        );
        let c = &mut cmd["nodes"][0]["finish"]["layers"][1]["coating"];
        c["variation"] = json!(0.);
        d.edit(2, &cmd.to_string(), false).unwrap();
        for (u, m) in [(0., 1.), (0.03, 0.5), (0.06, 0.)] {
            let s = sample(&d, u, 0.5);
            assert!((s["edge_mm"].as_f64().unwrap() - 100. * u).abs() < 1e-9);
            assert!((s["channels"]["metallic"].as_f64().unwrap() - m).abs() < 1e-9);
        }
        let mut clean = load();
        clean["nodes"][0]["finish"]["layers"][1]["coating"]["wear_mm"] = json!(0.);
        d.edit(3, &clean.to_string(), false).unwrap();
        let bare = sample(&d, 0., 0.5);
        for key in ["roughness", "metallic", "base_color"] {
            assert_ne!(worn["channels"][key], bare["channels"][key]);
        }
        d.edit(4, LOAD, false).unwrap();
        assert_eq!(map, d.finish_map(1, "paint", 100, 60).unwrap());
        d.edit(5, &clean.to_string(), false).unwrap();
        assert_eq!(bare, sample(&d, 0., 0.5));
    }
    #[test]
    fn stencil_order_trim_and_atomic_failure() {
        let mut d = Design::default();
        let mut cmd = load();
        d.edit(0, LOAD, false).unwrap();
        assert!(d.finish_stack(1, "paint", 0.8, 0.8).is_err());
        let ink = sample(&d, 0.25, 0.5);
        assert_eq!(ink["channels"]["base_color"], json!([0.98, 0.95, 0.81]));
        let mut invalid = load();
        invalid["nodes"][0]["finish"]["layers"][3]["coating"]["stencil"] = json!(["01", "1"]);
        assert!(d.edit(1, &invalid.to_string(), false).is_err());
        assert!(d.finish_map(1, "paint", 513, 1).is_err());
        let band = &mut cmd["nodes"][0]["finish"]["layers"][2];
        band["coating"]["region_mm"] = json!([-26, -30, 8, 60]);
        d.edit(1, &cmd.to_string(), false).unwrap();
        assert_eq!(sample(&d, 0.25, 0.5), ink);
        cmd["nodes"][0]["finish"]["layers"]
            .as_array_mut()
            .unwrap()
            .swap(2, 3);
        d.edit(2, &cmd.to_string(), false).unwrap();
        assert_ne!(sample(&d, 0.25, 0.5), ink);
        d.edit(3,r#"{"op":"trim","id":1,"loop_id":7,"points":[[0.2,0.4],[0.3,0.4],[0.3,0.6],[0.2,0.6]]}"#,false).unwrap();
        assert!(d.finish_stack(1, "paint", 0.25, 0.5).is_err());
        assert!((sample(&d, 0.31, 0.5)["edge_mm"].as_f64().unwrap() - 1.).abs() < 1e-8);
        assert_eq!(sample(&d, 0.8, 0.8)["channels"]["metallic"], 0.);
    }
}
