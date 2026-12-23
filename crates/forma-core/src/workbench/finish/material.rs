//! Appearance-only, band-limited surface signals. Distances and heights are in mm.
mod compose;
use super::{anchor, Effect, Layer};
use crate::workbench::{add, cross, mul, rotate, unit, Design, P, R};
pub(super) use compose::Coating;
use serde::Serialize;
use std::f64::consts::TAU;

#[derive(Serialize)]
struct Channels {
    base_color: P,
    metallic: f64,
    roughness: f64,
    height_mm: f64,
    normal_ts: P,
}

struct Signal {
    height: f64,
    slope: [f64; 2],
    variation: f64,
}

impl Signal {
    // Smoothly remove each harmonic before the projected Nyquist frequency.
    fn wave(
        &mut self,
        xy: [f64; 2],
        frequency: [f64; 2],
        phase: f64,
        amplitude: f64,
        footprint: f64,
    ) {
        let [u, v] = frequency;
        let t = ((0.5 - footprint * u.hypot(v)) * 4.).clamp(0., 1.);
        if t == 0. {
            return;
        }
        let gain = t * t * (3. - 2. * t);
        let (s, c) = (TAU * (xy[0] * u + xy[1] * v + phase)).sin_cos();
        self.height += amplitude * gain * s;
        self.slope[0] += TAU * amplitude * gain * c * u;
        self.slope[1] += TAU * amplitude * gain * c * v;
        self.variation += gain * s;
    }
}

impl Layer {
    fn channels(&self, phase: f64, mm: [f64; 2], footprint: f64) -> Channels {
        let (sn, cs) = self.angle_deg.to_radians().sin_cos();
        let xy = [cs * mm[0] + sn * mm[1], -sn * mm[0] + cs * mm[1]];
        let f = 1. / self.pitch_mm;
        let mut signal = Signal {
            height: 0.,
            slope: [0.; 2],
            variation: 0.,
        };
        let mut wave = |u: f64, v: f64, p: f64, a: f64| {
            signal.wave(
                xy,
                [u * f, v * f],
                phase * p,
                a * self.pitch_mm.min(1.),
                footprint,
            )
        };
        let (color, metallic, contrast): (P, f64, f64) = match self.effect {
            Effect::Polished => {
                wave(1., 0., 1., 0.00035);
                ([0.81, 0.84, 0.88], 1., 0.002)
            }
            Effect::Brush => {
                wave(1., 0., 1., 0.013);
                wave(3.71, 0.042, 13., 0.004);
                wave(7.37, -0.096, 37., 0.002);
                wave(13.19, 0.133, 71., 0.0008);
                ([0.56, 0.62, 0.68], 1., 0.023)
            }
            Effect::Polymer => {
                for i in 0..8 {
                    let a = i as f64;
                    let (y, x) = (2.4 * a + phase * TAU).sin_cos();
                    let k = 1. + a * 0.27;
                    wave(k * x, k * y, 1. + a * a, 0.009 / k);
                }
                ([0.035, 0.29, 0.24], 0., 0.018)
            }
            Effect::Rubber => {
                wave(1., 0., 1., 0.082);
                wave(3., 0., 3., 0.009);
                wave(5., 0., 5., 0.002);
                ([0.043, 0.051, 0.063], 0., 0.041)
            }
        };
        let [x, y] = signal.slope;
        let delta = (signal.variation * contrast).clamp(-0.16, 0.16);
        Channels {
            base_color: color.map(|v| (v * (1. + delta)).clamp(0., 1.)),
            metallic,
            roughness: (self.roughness + delta).clamp(0.04, 1.),
            height_mm: signal.height,
            normal_ts: unit([sn * y - cs * x, -sn * x - cs * y, 1.]),
        }
    }
}

impl Design {
    /// Sample a single layer on a CAD support with an isotropic pixel footprint in mm.
    pub fn finish_channels(
        &self,
        owner: u32,
        id: &str,
        u: f64,
        v: f64,
        footprint: f64,
    ) -> R<String> {
        if !(0.0..=1e6).contains(&footprint) {
            return Err("Invalid pixel footprint".into());
        }
        let phase = self.finish_phase(owner, id)?;
        let node = self
            .nodes
            .iter()
            .find(|n| n.id == owner)
            .ok_or("Missing finish owner")?;
        let layer = node
            .finish
            .as_ref()
            .and_then(|r| r.layers.iter().find(|l| l.id == id))
            .ok_or("Missing layer")?;
        let frame = anchor::frame(&self.nodes, node, layer, [u, v])?;
        let material = layer.channels(phase, frame.mm, footprint);
        let [x, y, z] = material.normal_ts;
        let normal = rotate(
            add(
                mul(frame.normal, z),
                add(mul(frame.u, x), mul(cross(frame.normal, frame.u), y)),
            ),
            node.pose,
        );
        Ok(serde_json::json!({"channels":material,"normal_world":normal,"point_mm":add(rotate(frame.point,node.pose),[node.pose.x,node.pose.y,node.pose.z])}).to_string())
    }

    /// Pixel centers on a local tangent coupon, +U right, +V up. Eight floats per pixel.
    pub fn finish_tile(&self, owner: u32, id: &str, size: u32, width_mm: f64) -> R<Vec<f32>> {
        if !(1..=256).contains(&size) || !(0.001..=1e6).contains(&width_mm) {
            return Err("Finish tile needs 1–256 pixels and a positive span in mm".into());
        }
        let phase = self.finish_phase(owner, id)?;
        let layer = self
            .nodes
            .iter()
            .find(|n| n.id == owner)
            .and_then(|n| n.finish.as_ref())
            .and_then(|r| r.layers.iter().find(|l| l.id == id))
            .ok_or("Missing layer")?;
        let mut pixels = Vec::with_capacity((size * size * 8) as usize);
        let step = width_mm / size as f64;
        let center = (size as f64 - 1.) * 0.5;
        for row in 0..size {
            for col in 0..size {
                let xy = [(col as f64 - center) * step, (center - row as f64) * step];
                let c = layer.channels(phase, xy, step);
                let [r, g, b] = c.base_color;
                let [x, y, z] = c.normal_ts;
                pixels.extend([r, g, b, c.metallic, c.roughness, x, y, z].map(|v| v as f32));
            }
        }
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    const LOAD: &str = include_str!("../../../../../fixtures/surface-recipes/materials.json");
    fn design() -> Design {
        let mut d = Design::default();
        d.edit(0, LOAD, false).unwrap();
        d
    }
    fn sample(d: &Design, id: &str, u: f64, v: f64, px: f64) -> Value {
        serde_json::from_str(&d.finish_channels(2, id, u, v, px).unwrap()).unwrap()
    }
    #[test]
    fn ranges_filtering_and_bounds() {
        let d = design();
        for id in ["mirror", "grain", "mold", "tread"] {
            let tile = d.finish_tile(2, id, 32, 3.).unwrap();
            assert_eq!(tile, d.finish_tile(2, id, 32, 3.).unwrap());
            let (pixels, remainder) = tile.as_chunks::<8>();
            assert!(remainder.is_empty());
            assert_eq!(pixels.len(), 32 * 32);
            for p in pixels {
                assert!(p[..5].iter().all(|v| (0.0..=1.).contains(v)));
                assert!((p[5..].iter().map(|x| x * x).sum::<f32>() - 1.).abs() < 1e-5);
                assert!(p[7] > 0.);
            }
            let flat = sample(&d, id, 0.51, 0.49, 4.);
            assert_eq!(flat["channels"]["normal_ts"], json!([0., 0., 1.]));
            assert_eq!(flat["channels"]["height_mm"], json!(0.));
            let c = sample(&d, id, 0.51, 0.49, 0.);
            assert!(c["channels"]["height_mm"].as_f64().unwrap().abs() <= 0.1);
        }
        assert!(d.finish_tile(2, "grain", 257, 1.).is_err());
        assert!(d.finish_tile(2, "grain", 0, 1.).is_err());
        assert!(d.finish_channels(2, "grain", 0., 0., f64::NAN).is_err());
    }

    #[test]
    fn grain_pitch_rotation_and_seed() {
        let mut d = design();
        let set = |d: &mut Design, rev, field: &str, value: f64| {
            d.edit(
                rev,
                &json!({"op":"set","id":2,"field":field,"value":value}).to_string(),
                false,
            )
            .unwrap();
        };
        set(&mut d, 1, "/finish/layers/3/angle_deg", 0.);
        set(&mut d, 2, "/finish/layers/1/angle_deg", 0.);
        let height = |id: &str, x: f64, y: f64| {
            sample(&d, id, 0.5 + x / 80., 0.5 + y / 50., 0.)["channels"]["height_mm"]
                .as_f64()
                .unwrap()
        };
        assert!((height("tread", 0., 0.) - height("tread", 2., 0.)).abs() < 1e-10);
        let delta = |x, y| {
            (0..40)
                .map(|i| {
                    let t = i as f64 * 0.027;
                    (height("grain", t, 0.) - height("grain", t + x, y)).abs()
                })
                .sum::<f64>()
        };
        assert!(delta(0.05, 0.) > 10. * delta(0., 0.05));
        let before = sample(&d, "grain", 0.51, 0.5, 0.);
        set(&mut d, 3, "/pose/yaw", 90.);
        let after = sample(&d, "grain", 0.51, 0.5, 0.);
        assert_eq!(before["channels"], after["channels"]);
        let n = |p: &Value, i: usize| p["normal_world"][i].as_f64().unwrap();
        assert!((n(&before, 0) - n(&after, 1)).abs() < 1e-10);
        assert!((n(&before, 1) + n(&after, 0)).abs() < 1e-10);
        d.edit(4, &LOAD.replace("\"seed\":73", "\"seed\":74"), false)
            .unwrap();
        assert_ne!(
            sample(&d, "mold", 0.5, 0.5, 0.),
            sample(&design(), "mold", 0.5, 0.5, 0.)
        );
    }

    #[test]
    fn appearance_preserves_machine() {
        let mut d = design();
        let machine = |d: &Design| {
            serde_json::from_str::<std::collections::BTreeMap<String, String>>(
                &d.machine("inspection").unwrap(),
            )
            .unwrap()
        };
        let before = machine(&d);
        d.edit(1, r#"{"op":"clear_finish","id":2}"#, false).unwrap();
        let bare = machine(&d);
        assert_eq!(before["model.xml"], bare["model.xml"]);
        let report = |s: &str| serde_json::from_str::<Value>(s).unwrap();
        let a = report(&before["cad.json"]);
        let b = report(&bare["cad.json"]);
        assert_eq!(a["parts"], b["parts"]);
        assert_eq!(a["parts"][0]["volume_mm3"].as_f64().unwrap(), 12000.);
        assert!(a["mass_kg"].as_f64().unwrap() > 0.);
        assert_eq!(a["mass_kg"], b["mass_kg"]);
        assert_eq!(a["contacts_enabled"], b["contacts_enabled"]);
    }
}
