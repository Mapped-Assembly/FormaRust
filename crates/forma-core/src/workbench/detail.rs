//! Exact rectangular ribs and channels. Placement comes from the source extrusion.
use super::*;
use kernel::{Layer, Solid};
use std::fmt::Write;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Profile {
    Straight,
    Annular,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Cut,
    Raise,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pattern {
    profile: Profile,
    direction: Direction,
    width_mm: f64,
    depth_mm: f64,
    spacing_mm: f64,
    offset_mm: f64,
    count: u8,
}
impl Pattern {
    // Return every interval, including the untouched lands. No clipped repeats.
    fn spans(&self, length: f64) -> R<Vec<(f64, f64, bool)>> {
        positive(self.width_mm)?;
        positive(self.depth_mm)?;
        positive(self.spacing_mm)?;
        if !(1..=16).contains(&self.count) {
            return Err("Expected 1–16 detail repeats".into());
        }
        if self.count > 1 && self.spacing_mm - self.width_mm < 0.001 {
            return Err("Self-intersecting details: spacing must leave a land".into());
        }
        let mut spans = vec![];
        let first = (length - self.width_mm - f64::from(self.count - 1) * self.spacing_mm) * 0.5
            + self.offset_mm;
        let mut last = 0.;
        for i in 0..self.count {
            let a = first + f64::from(i) * self.spacing_mm;
            let b = a + self.width_mm;
            if a - last < 0.001 || length - b < 0.001 {
                return Err("Detail conflicts with trim or end rim".into());
            }
            spans.push((last, a, false));
            spans.push((a, b, true));
            last = b;
        }
        spans.push((last, length, false));
        Ok(spans)
    }
    // Follow an authored chart onto parallel floors and tread crowns.
    // Vertical risers have no unique coordinate in that chart.
    pub(super) fn displacement(&self, t: f64, length: f64) -> R<f64> {
        for (a, b, band) in self.spans(length)? {
            if band && (a..=b).contains(&t) {
                return Ok(if matches!(self.direction, Direction::Cut) {
                    -self.depth_mm
                } else {
                    self.depth_mm
                });
            }
        }
        Ok(0.)
    }
    pub(super) fn build(&self, nodes: &[Node], parent: &Body) -> R<Solid> {
        let feature = |id| nodes.iter().find(|n| n.id == id).map(|n| &n.feature);
        let Some(Kind::Extrude { profile, height }) = feature(parent.id) else {
            return Err("Unsupported curvature or trim: select an untrimmed extrusion".into());
        };
        let stock = parent.shape.as_ref().ok_or("Missing detail support")?;
        let cut = matches!(self.direction, Direction::Cut);
        let delta = if cut { -self.depth_mm } else { self.depth_mm };
        let mut layers = vec![];
        let origin = match (self.profile, feature(*profile)) {
            (
                Profile::Straight,
                Some(Kind::Rectangle {
                    x,
                    y,
                    width,
                    height: h,
                }),
            ) => {
                if height + delta < 0.001 {
                    return Err("Detail breaks through floor".into());
                }
                let lo = height.min(height + delta);
                let hi = height.max(height + delta);
                let outline = |center, span| -> R<kernel::Loop> {
                    Ok(kernel::polygon(&profiles::sketch(&Kind::Rectangle {
                        x: center,
                        y: 0.,
                        width: span,
                        height: *h,
                    })?))
                };
                let mut loops = vec![];
                for (a, b, band) in self.spans(*width)? {
                    if band != cut {
                        loops.push(outline((a + b - width) * 0.5, b - a)?);
                    }
                }
                layers.push(Layer {
                    lo: 0.,
                    hi: lo,
                    loops: vec![outline(0., *width)?],
                });
                layers.push(Layer { lo, hi, loops });
                [*x, *y, 0.]
            }
            (Profile::Annular, Some(Kind::Circle { x, y, radius })) => {
                if radius + delta < 0.001 {
                    return Err("Detail breaks through cylinder axis".into());
                }
                for (lo, hi, band) in self.spans(*height)? {
                    let r = if band { radius + delta } else { *radius };
                    layers.push(Layer {
                        lo,
                        hi,
                        loops: vec![kernel::circle(r, true)],
                    });
                }
                [*x, *y, 0.]
            }
            _ => return Err("Unsupported curvature for this detail profile".into()),
        };
        let mut solid = Solid::new(layers)?;
        solid.align(stock.axes, stock.world(origin));
        Ok(solid)
    }
}

// One convex primitive per occupied section. A single mesh hull would fill the grooves.
pub(super) fn collision(b: &Body) -> R<String> {
    let s = b.shape.as_ref().ok_or("Missing detail sections")?;
    let xyz = |p: P| format!("{} {} {}", p[0], p[1], p[2]);
    let mut xml = format!(
        r#"<mujoco model="detail_{}"><worldbody><body pos="{}" xyaxes="{} {}">"#,
        b.id,
        xyz(mul(s.origin, 0.001)),
        xyz(s.axes[0]),
        xyz(s.axes[1])
    );
    for layer in &s.layers {
        let z = (layer.lo + layer.hi) * 0.0005;
        let hz = (layer.hi - layer.lo) * 0.0005;
        for wire in &layer.loops {
            if wire[0].center.is_some() {
                let r = norm(wire[0].a) * 0.001;
                write!(
                    xml,
                    r#"<geom type="cylinder" pos="0 0 {z}" size="{r} {hz}"/>"#
                )
                .unwrap();
            } else {
                let [lo, hi] = bounds(&vec![wire.iter().map(|e| e.a).collect()]);
                let [x, y, _] = mul(add(lo, hi), 0.0005);
                let [hx, hy, _] = mul(sub(hi, lo), 0.0005);
                write!(
                    xml,
                    r#"<geom type="box" pos="{x} {y} {z}" size="{hx} {hy} {hz}"/>"#
                )
                .unwrap();
            }
        }
    }
    xml.push_str("</body></worldbody></mujoco>");
    Ok(xml)
}

#[cfg(test)]
mod tests {
    use super::*;
    const COVER: &str = include_str!("../../../../fixtures/surface-recipes/detail/cover.json");
    const RING: &str = include_str!("../../../../fixtures/surface-recipes/detail/engraving.json");
    const GRIP: &str = include_str!("../../../../fixtures/surface-recipes/detail/grip.json");
    fn read(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }
    fn volume(d: &Design) -> f64 {
        build(&d.nodes).unwrap().bodies[0].analytic_volume.unwrap()
    }
    fn roundtrip(d: &Design, expected: f64) {
        let solid = build(&d.nodes).unwrap().bodies.remove(0);
        assert!((volume(d) - expected).abs() < 1e-6);
        assert_eq!(
            crate::guided::cad::step::validate_section(solid.shape.as_ref().unwrap()).unwrap(),
            1
        );
        let step = d.step().unwrap();
        let mut other = Design::default();
        let nodes = read(&Design::import_step(&step).unwrap())["nodes"].clone();
        other
            .edit(0, &json!({"op":"load","nodes":nodes}).to_string(), false)
            .unwrap();
        assert!((volume(&other) - expected).abs() < 1e-5);
    }
    #[test]
    fn physical_cut_and_atomic_validation() {
        let mut d = Design::default();
        d.edit(0, COVER, false).unwrap();
        roundtrip(&d, 23600.);
        let before = d.step().unwrap();
        let files = read(&d.machine("inspection").unwrap());
        let kg = read(files["cad.json"].as_str().unwrap())["mass_kg"]
            .as_f64()
            .unwrap();
        assert!((kg - 0.06372).abs() < 1e-9);
        assert_eq!(
            files["collision-3.xml"]
                .as_str()
                .unwrap()
                .matches("<geom ")
                .count(),
            3
        );
        for (key, v, reason) in [
            ("depth_mm", json!(6), "floor"),
            ("count", json!(17), "repeats"),
            ("offset_mm", json!(39), "trim"),
            ("profile", json!("annular"), "curvature"),
            ("spacing_mm", json!(3), "intersect"),
        ] {
            let mut request = read(COVER);
            let p = &mut request["nodes"][2]["feature"]["pattern"];
            if key == "spacing_mm" {
                p["count"] = json!(2);
            }
            p[key] = v;
            for preview in [true, false] {
                assert!(d
                    .edit(1, &request.to_string(), preview)
                    .unwrap_err()
                    .contains(reason));
            }
            assert_eq!(d.revision, 1);
            assert_eq!(d.step().unwrap(), before);
        }
    }
    #[test]
    fn annular_edit_step_and_undo() {
        for (load, n, sign) in [(RING, 1., -1.), (GRIP, 6., 1.)] {
            let mut d = Design::default();
            d.edit(0, load, false).unwrap();
            let expected = |r: f64| {
                std::f64::consts::PI * (r * r * 60. + n * 3. * ((r + sign * 1.5).powi(2) - r * r))
            };
            roundtrip(&d, expected(12.));
            let before = d.step().unwrap();
            d.edit(
                1,
                r#"{"op":"set","id":1,"field":"/feature/radius","value":15}"#,
                false,
            )
            .unwrap();
            roundtrip(&d, expected(15.));
            d.edit(2, r#"{"op":"undo"}"#, false).unwrap();
            assert_eq!(d.step().unwrap(), before);
        }
    }
}
