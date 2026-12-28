//! Portable, self-contained glTF 2.0. One selected CAD owner, one finish chart.
use super::*;
use crate::workbench::{build, cross, dot, mul, normal, rotate, Mesh, P};
use serde_json::{json, Value};

fn chunk(dst: &mut Vec<u8>, tag: &[u8; 4], bytes: &[u8]) {
    dst.extend((bytes.len() as u32).to_be_bytes());
    dst.extend(tag);
    dst.extend(bytes);
    let mut crc = !0u32;
    for &b in tag.iter().chain(bytes) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    dst.extend((!crc).to_be_bytes());
}

// Only RGBA8, filter zero and stored DEFLATE blocks. Output size is bounded
// even on noisy data and identical on native and browser hosts.
fn png(w: u32, h: u32, pixels: &[u8]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = w.to_be_bytes().to_vec();
    header.extend(h.to_be_bytes());
    header.extend([8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    let mut raw = Vec::new();
    for row in pixels.chunks(w as usize * 4) {
        raw.push(0);
        raw.extend(row);
    }
    let mut z = vec![0x78, 1];
    let mut blocks = raw.chunks(65535).peekable();
    while let Some(block) = blocks.next() {
        z.push(u8::from(blocks.peek().is_none()));
        let n = block.len() as u16;
        z.extend(n.to_le_bytes());
        z.extend((!n).to_le_bytes());
        z.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for x in raw {
        a = (a + u32::from(x)) % 65521;
        b = (a + b) % 65521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn byte(x: f32) -> u8 {
    (x.clamp(0., 1.) * 255.).round() as u8
}
fn srgb(x: f32) -> u8 {
    byte(if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    })
}
fn maps(data: &[f32]) -> [Vec<u8>; 3] {
    let (mut base, mut mr, mut normals) = (vec![], vec![], vec![]);
    for &[r, g, b, m, rough, x, y, z, a] in data.as_chunks::<9>().0 {
        base.extend([srgb(r), srgb(g), srgb(b), byte(a)]);
        mr.extend([255, byte(rough), byte(m), 255]);
        // glTF V grows down the PNG. Its bitangent is opposite local +Y.
        normals.extend([
            byte(0.5 + 0.5 * x),
            byte(0.5 - 0.5 * y),
            byte(0.5 + 0.5 * z),
            255,
        ]);
    }
    [base, mr, normals]
}
fn y_up([x, y, z]: P) -> P {
    [x, z, -y]
}
#[derive(Default)]
struct Geometry {
    data: Vec<u8>,
    min: P,
    max: P,
}
impl Geometry {
    fn vertex(&mut self, p: P, n: P, t: P, sign: f64, uv: Pair) {
        let pos = y_up(mul(p, 0.001));
        if self.data.is_empty() {
            self.min = pos;
            self.max = pos;
        }
        for (i, x) in pos.iter().enumerate() {
            self.min[i] = self.min[i].min(*x);
            self.max[i] = self.max[i].max(*x);
        }
        for x in pos
            .into_iter()
            .chain(y_up(n))
            .chain(y_up(t))
            .chain([sign])
            .chain(uv)
        {
            self.data.extend((x as f32).to_le_bytes());
        }
    }
    fn append(
        self,
        bin: &mut Vec<u8>,
        views: &mut Vec<Value>,
        access: &mut Vec<Value>,
        material: usize,
    ) -> Value {
        let v = views.len();
        let i = access.len();
        views.push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":self.data.len(),"byteStride":48,"target":34962}));
        for (offset, kind) in [(0, "VEC3"), (12, "VEC3"), (24, "VEC4"), (40, "VEC2")] {
            let mut a = json!({"bufferView":v,"byteOffset":offset,"componentType":5126,"count":self.data.len()/48,"type":kind});
            if offset == 0 {
                a["min"] = json!(self.min.map(|x| x as f32));
                a["max"] = json!(self.max.map(|x| x as f32));
            }
            access.push(a);
        }
        bin.extend(self.data);
        json!({"attributes":{"POSITION":i,"NORMAL":i+1,"TANGENT":i+2,"TEXCOORD_0":i+3},"material":material})
    }
}

impl Face<'_> {
    fn geometry(&self, d: &Design) -> R<[Geometry; 2]> {
        let pose = self.node.pose;
        let scene = build(&d.nodes)?;
        let [w, h] = self.size;
        let (mesh, origin, u, v): (Mesh, P, P, P) = match &self.node.feature {
            Kind::Surface { surface: s } => {
                let display = scene
                    .surfaces
                    .into_iter()
                    .find(|a| a.id == self.node.id)
                    .ok_or("Missing sheet")?;
                let patch = s.patch()?;
                let mut chart = Geometry::default();
                for (tri, coords) in display.mesh.into_iter().zip(display.uv) {
                    for (point, [u, v]) in tri.into_iter().zip(coords) {
                        let [s0, t0] = s.wrap([u, v]);
                        let [_, du, dv] = patch.jet(s0, t0);
                        let n = cross(du, dv);
                        if norm(n) < 1e-12 {
                            return Err("Singular sheet tangent".into());
                        }
                        chart.vertex(
                            point,
                            rotate(unit(n), pose),
                            rotate(unit(du), pose),
                            -1.,
                            [u, 1. - v],
                        );
                    }
                }
                return Ok([chart, Geometry::default()]);
            }
            Kind::Extrude { profile, .. } => {
                let history = cut::History::new(&d.nodes, self.node)?;
                let live = history.live();
                let body = scene
                    .bodies
                    .into_iter()
                    .find(|a| a.id == live.id)
                    .ok_or("Missing body")?;
                if let Some(c) = &self.coverage {
                    (body.mesh, c.origin, c.axes[0], c.axes[1])
                } else {
                    let shape = body.shape.ok_or("Missing section")?;
                    let xy = match d
                        .nodes
                        .iter()
                        .find(|n| n.id == *profile)
                        .map(|a| &a.feature)
                    {
                        Some(Kind::Rectangle { x, y, .. } | Kind::Circle { x, y, .. }) => {
                            [*x, *y, 0.]
                        }
                        _ => return Err("Unsupported GLB profile".into()),
                    };
                    let center = if live.id == self.node.id {
                        shape.world(xy)
                    } else {
                        shape.origin
                    };
                    (body.mesh, center, shape.axes[0], shape.axes[1])
                }
            }
            _ => return Err("Unsupported GLB face".into()),
        };
        let axis = unit(cross(u, v));
        let mut groups = [Geometry::default(), Geometry::default()];
        for (index, face) in mesh.into_iter().enumerate() {
            let n = normal(&face);
            let z = dot(axis, n);
            let textured = if let Some(c) = &self.coverage {
                c.inherited[index]
            } else {
                match self.target {
                    Target::Cylinder => z.abs() < 1e-6,
                    Target::StartCap => z < -0.999999,
                    Target::EndCap => z > 0.999999,
                    _ => false,
                }
            };
            let group = &mut groups[usize::from(!textured)];
            for i in 2..face.len() {
                let tri = [face[0], face[i - 1], face[i]];
                let local = tri.map(|p| {
                    let q = sub(p, origin);
                    [dot(q, u), dot(q, v), dot(q, axis)]
                });
                let mut cyl =
                    local.map(|[x, y, z]| [(y.atan2(x) / TAU).rem_euclid(1.), 1. - z / h]);
                cut::unwrap(&mut cyl, self.target == Target::Cylinder);
                for ((point, [x, y, height]), uv) in tri.into_iter().zip(local).zip(cyl) {
                    if !textured {
                        let t = if z.abs() > 0.9 {
                            unit(sub(u, mul(n, dot(n, u))))
                        } else {
                            unit(cross(axis, n))
                        };
                        group.vertex(point, n, t, 1., [0., 0.]);
                    } else if self.target == Target::Cylinder {
                        let radial = unit(sub(sub(point, origin), mul(axis, height)));
                        group.vertex(point, radial, unit(cross(axis, radial)), -1., uv);
                    } else {
                        let a = 0.5;
                        let sign = if self.target == Target::StartCap {
                            1.
                        } else {
                            -1.
                        };
                        group.vertex(point, n, u, sign, [a + x / w, 1. - a - y / h]);
                    }
                }
            }
        }
        if groups[0].data.is_empty() {
            return Err("Empty finish chart".into());
        }
        Ok(groups)
    }
}

impl Design {
    /// Bake one finished sheet or extrusion to GLB. Budget counts three decoded RGBA8 maps.
    pub fn finish_glb(&self, owner: u32, id: &str, resolution: u32, budget: u32) -> R<Vec<u8>> {
        if !(16..=512).contains(&resolution) {
            return Err("Expected resolution 16–512".into());
        }
        let face = self.stack(owner, id)?;
        if face
            .node
            .finish
            .as_ref()
            .is_some_and(|r| r.layers.len() != face.layers.len())
        {
            return Err("GLB requires a single finish target per owner".into());
        }
        let [x, y] = face.size;
        let mut long = resolution;
        let (w, h) = loop {
            let scale = f64::from(long) / x.max(y);
            let w = ((x * scale).round() as u32).max(1);
            let h = ((y * scale).round() as u32).max(1);
            if w * h * 12 <= budget {
                break (w, h);
            }
            if long == 16 {
                return Err("Texture budget too small for minimum bake".into());
            }
            long = (long / 2).max(16);
        };
        let mut bin = vec![];
        let (mut views, mut access, mut primitives) = (vec![], vec![], vec![]);
        for (i, group) in face.geometry(self)?.into_iter().enumerate() {
            if !group.data.is_empty() {
                primitives.push(group.append(&mut bin, &mut views, &mut access, i));
            }
        }
        let mut images = vec![];
        let mut textures = vec![];
        let mut materials = vec![
            json!({"name":"Finish","doubleSided":true,"alphaMode":"BLEND",
            "pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicRoughnessTexture":{"index":1}},
            "normalTexture":{"index":2}}),
        ];
        if primitives.len() > 1 {
            materials.push(json!({"name":"Bare stock","pbrMetallicRoughness":{"metallicFactor":0.,"roughnessFactor":0.7}}));
        }
        for map in maps(&self.finish_map(owner, id, w, h)?) {
            let bytes = png(w, h, &map);
            textures.push(json!({"sampler":0,"source":images.len()}));
            images.push(json!({"mimeType":"image/png","bufferView":views.len()}));
            views.push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":bytes.len()}));
            bin.extend(bytes);
            bin.resize(bin.len().next_multiple_of(4), 0);
        }
        let periodic = face
            .metric
            .as_ref()
            .map_or([face.target == Target::Cylinder, false], |m| m.periodic);
        let [wrap_s, wrap_t] = periodic.map(|p| if p { 10497 } else { 33071 });
        let mut manifest=serde_json::to_vec(&json!({
            "asset":{"version":"2.0","generator":"FormaRust","extras":{"owner":owner,"width":w,"height":h,"textureBytes":12*w*h,"requested":resolution}},
            "scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":primitives}],
            "materials":materials,"samplers":[{"wrapS":wrap_s,"wrapT":wrap_t,"minFilter":9987,"magFilter":9729}],
            "textures":textures,"images":images,"buffers":[{"byteLength":bin.len()}],"bufferViews":views,"accessors":access
        })).map_err(|e|e.to_string())?;
        manifest.resize(manifest.len().next_multiple_of(4), b' ');
        let mut out = Vec::new();
        for x in [
            0x46546c67,
            2,
            (28 + manifest.len() + bin.len()) as u32,
            manifest.len() as u32,
            0x4e4f534a,
        ] {
            out.extend(x.to_le_bytes());
        }
        out.extend(manifest);
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(bin);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const WEAR: &str = include_str!("../../../../../../../fixtures/surface-recipes/portable.json");
    const METAL: &str = include_str!("../../../../../../../fixtures/surface-recipes/brush.json");
    fn manifest(bytes: &[u8]) -> Value {
        let word = |i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
        assert_eq!(&bytes[..4], b"glTF");
        assert_eq!(word(8), bytes.len());
        serde_json::from_slice(&bytes[20..20 + word(12)]).unwrap()
    }
    #[test]
    fn budget_edit_reopen_and_undo() {
        let mut d = Design::default();
        d.edit(0, WEAR, false).unwrap();
        let bake = |doc: &Design| doc.finish_glb(1, "steel", 256, 524288).unwrap();
        let before = bake(&d);
        let m = manifest(&d.finish_glb(1, "steel", 128, 40000).unwrap());
        assert_eq!(m["asset"]["extras"]["width"], 64);
        assert_eq!(m["asset"]["extras"]["height"], 38);
        assert_eq!(m["images"].as_array().unwrap().len(), 3);
        for (size, budget) in [(513, 40000), (128, 1)] {
            assert!(d.finish_glb(1, "steel", size, budget).is_err());
        }
        let state = d
            .edit(
                1,
                r#"{"op":"set","id":1,"field":"/finish/layers/0/angle_deg","value":13}"#,
                false,
            )
            .unwrap();
        let edited = bake(&d);
        assert!(before != edited);
        let mut copy = Design::default();
        let state: Value = serde_json::from_str(&state).unwrap();
        copy.edit(
            0,
            &json!({"op":"load","nodes":state["nodes"]}).to_string(),
            false,
        )
        .unwrap();
        assert!(edited == bake(&copy));
        d.edit(2, r#"{"op":"undo"}"#, false).unwrap();
        assert!(before == bake(&d));
    }
    #[test]
    fn solid_material_split_and_color_packing() {
        let mut d = Design::default();
        d.edit(0, METAL, false).unwrap();
        let m = manifest(&d.finish_glb(2, "grain", 32, 20000).unwrap());
        assert_eq!(m["meshes"][0]["primitives"][1]["material"], 1);
        assert_eq!(m["materials"][0]["normalTexture"]["index"], 2);
        let [base, mr, n] = maps(&[0., 0.5, 1., 1., 0.25, 0., 0.6, 0.8, 1.]);
        assert_eq!(base, [0, 188, 255, 255]);
        assert_eq!(mr, [255, 64, 255, 255]);
        assert_eq!(n, [128, 51, 230, 255]);
    }
}

#[cfg(test)]
mod continuity {
    use super::*;
    const SHOP: &str =
        include_str!("../../../../../../../fixtures/surface-recipes/detail/shop-grip.json");
    fn probe(d: &Design, v: f64) -> Value {
        serde_json::from_str(&d.finish_sample(2, "grain", 0., v).unwrap()).unwrap()
    }
    #[test]
    fn graduation_survives_recuts_and_reopen() {
        let mut doc = Design::default();
        doc.edit(0, SHOP, false).unwrap();
        let v = 13.49375 / 114.3;
        let a = probe(&doc, v);
        assert!((a["point_mm"][0].as_f64().unwrap() - 9.525).abs() < 1e-9);
        let saved = doc
            .edit(
                1,
                r#"{"op":"set","id":3,"field":"/feature/pattern/depth_mm","value":1}"#,
                false,
            )
            .unwrap();
        let b = probe(&doc, v);
        assert_eq!(a["phase"], b["phase"]);
        assert!((b["point_mm"][0].as_f64().unwrap() - 10.1125).abs() < 1e-9);
        let mut copy = Design::default();
        let state: Value = serde_json::from_str(&saved).unwrap();
        copy.edit(
            0,
            &json!({"op":"load","nodes":state["nodes"]}).to_string(),
            false,
        )
        .unwrap();
        assert_eq!(probe(&copy, v), b);
        doc.edit(2, r#"{"op":"undo"}"#, false).unwrap();
        assert_eq!(probe(&doc, v), a);
    }
    #[test]
    fn straight_channel_and_curved_sheet() {
        let mut cmd: Value = serde_json::from_str(include_str!(
            "../../../../../../../fixtures/surface-recipes/detail/cover.json"
        ))
        .unwrap();
        cmd["nodes"][1]["finish"] = json!({"version":1,"seed":42,"layers":[{"id":"grain","target":"end_cap","effect":"brush","angle_deg":0,"pitch_mm":2,"roughness":0.4}]});
        let mut d = Design::default();
        d.edit(0, &cmd.to_string(), false).unwrap();
        let sample = |x| {
            serde_json::from_str::<Value>(&d.finish_sample(2, "grain", x, 0.5).unwrap()).unwrap()
        };
        assert_eq!(sample(0.5)["point_mm"][2], 4.);
        assert_eq!(sample(0.6)["point_mm"][2], 6.);
        assert!(d.finish_glb(2, "grain", 64, 50000).is_ok());
        d.edit(
            1,
            include_str!("../../../../../../../fixtures/surface-recipes/plate.json"),
            false,
        )
        .unwrap();
        assert!(d.finish_glb(1, "grain", 64, 50000).is_ok());
        let face = d.stack(1, "grain").unwrap();
        let grid = face.metric.unwrap();
        let u = 0.5 + 0.5 * (1.0_f64 / 120.).tan() / (TAU / 24.).tan();
        assert!((grid.offset([0.5; 2], [u, 0.5])[0] - 2.).abs() < 0.001);
    }
}
