//! Plate stacks with a shared centered rectangular through-cut.
use super::{step, Component, Point, Run, Solid};
use crate::guided::mechanical::{check, object};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const RIM: f64 = 1.0;

#[derive(Serialize)]
struct Placement {
    origin_mm: Point,
    window_mm: [f64; 2],
    rim_mm: [f64; 2],
    contact_area_mm2: Option<f64>,
    volume_mm3: f64,
}

// Intersect the planar footprints in world coordinates, then subtract the
// common void exactly once. In a chain of positive extrusions each successive
// lower face must coincide with the highest previously occupied plane.
fn contact(
    parent: &Placement,
    dims: Point,
    origin: Point,
    part: &Component,
    window: [f64; 2],
) -> Result<f64, String> {
    if window != parent.window_mm {
        return Err(format!(
            "Interface mismatch. Copy width_mm={} and height_mm={}",
            parent.window_mm[0], parent.window_mm[1]
        ));
    }
    let gap = origin[2] - (parent.origin_mm[2] + dims[2]);
    if gap.abs() > 1e-7 {
        return Err("Mount has a gap or penetrates the support".into());
    }
    let mut overlap = [0.; 2];
    for i in 0..2 {
        let a = parent.origin_mm[i];
        let b = origin[i];
        let size = part.dimensions_mm[i];
        if ((a + dims[i] / 2.) - (b + size / 2.)).abs() > 1e-7 {
            return Err("Window axes are misaligned".into());
        }
        overlap[i] = (a + dims[i]).min(b + size) - a.max(b);
    }
    let area = overlap[0] * overlap[1] - window[0] * window[1];
    let required = part.assumptions["proposed"]["mount_width_mm"]
        .as_f64()
        .unwrap_or(0.);
    if !area.is_finite() || area <= 0. || overlap[0] + 1e-7 < required {
        return Err("Insufficient planar support for the specified mount".into());
    }
    Ok(area)
}

/// A single support chain, with each window normal to the positive Z axis.
pub struct Frame {
    parts: Vec<Component>,
    brief: String,
    maximum: [f64; 2],
    placed: Vec<Placement>,
}

impl Frame {
    /// Reject ambiguous mounts before requesting a feature from the model.
    pub fn new(run: &Run) -> Result<Self, String> {
        Self::plan(run.cad_components()?, run.journal.brief.clone())
    }

    fn plan(parts: Vec<Component>, brief: String) -> Result<Self, String> {
        if parts.len() < 2
            || parts
                .windows(2)
                .any(|p| p[1].supports.len() != 1 || p[1].supports[0] != p[0].id)
        {
            return Err("Window stack requires one chain of at least two plates".into());
        }
        let mut maximum = [f64::INFINITY; 2];
        for p in &parts {
            let dims = p.dimensions_mm;
            Solid::extrude(dims).validate(dims)?;
            for i in 0..2 {
                maximum[i] = maximum[i].min(dims[i] - 2. * RIM);
            }
        }
        if maximum.iter().any(|n| *n < 1e-6) {
            return Err("No space for a through-cut and 1 mm rim".into());
        }
        Ok(Self {
            parts,
            brief,
            maximum,
            placed: vec![],
        })
    }

    /// Return only the next component request. Model outputs never define poses.
    pub fn pending(&self) -> Option<Value> {
        let part = self.parts.get(self.placed.len())?;
        let number = json!({"type":"number","exclusiveMinimum":0});
        let instructions = if self.placed.is_empty() {
            "Size a centered rectangular through-window for a stack of plates. Choose about 75 percent of the maximum window width and height in mm. Stay within both limits."
        } else {
            "Copy the exact required_window_mm width and height from the supporting plate. The rectangular through-window must match exactly."
        };
        let mut inputs = json!({"component":part.id,"supports":part.supports});
        if let Some(p) = self.placed.last() {
            inputs["required_window_mm"] =
                json!({"width_mm":p.window_mm[0],"height_mm":p.window_mm[1]});
        } else {
            inputs["maximum_window_mm"] =
                json!({"width_mm":self.maximum[0],"height_mm":self.maximum[1]});
            inputs["brief"] = json!(self.brief);
        }
        Some(
            json!({"kind":"through_window","task_id":format!("feature/{}",part.id),
            "instructions":instructions,"inputs":inputs,
            "response_schema":object(json!({"width_mm":number,"height_mm":number}))}),
        )
    }

    /// Solve the pose from the accepted mounting face. Reject mismatches
    /// before changing the cursor so a retry sees the same interface.
    pub fn accept(&mut self, answer: &Value) -> Result<Value, String> {
        let request = self.pending().ok_or("No pending plate")?;
        check(&request["response_schema"], answer, "window")?;
        let window = ["width_mm", "height_mm"].map(|k| answer[k].as_f64().unwrap());
        let [x, y] = window;
        let i = self.placed.len();
        let p = &self.parts[i];
        let [w, h, t] = p.dimensions_mm;
        let rim = [(w - x) / 2., (h - y) / 2.];
        if x < 1e-6
            || y < 1e-6
            || x > self.maximum[0]
            || y > self.maximum[1]
            || rim.iter().any(|n| *n < RIM)
        {
            return Err(format!(
                "Window must fit all plates with a {RIM} mm rim, maximum {:?} mm",
                self.maximum
            ));
        }
        let [bw, bh, _] = self.parts[0].dimensions_mm;
        let mut origin = [(bw - w) / 2., (bh - h) / 2., 0.];
        let contact_area_mm2 = if let Some(parent) = self.placed.last() {
            let dims = self.parts[i - 1].dimensions_mm;
            origin[2] = parent.origin_mm[2] + dims[2];
            Some(contact(parent, dims, origin, p, window)?)
        } else {
            None
        };
        let volume = (w * h - x * y) * t;
        if !volume.is_finite()
            || volume <= 0.
            || !(origin[2] + t).is_finite()
            || origin[2] + t <= origin[2]
        {
            return Err("Invalid volume or unrepresentable Z placement".into());
        }
        let placement = Placement {
            origin_mm: origin,
            window_mm: window,
            rim_mm: rim,
            contact_area_mm2,
            volume_mm3: volume,
        };
        let result = json!({"component":p,"feature":"centered_rectangular_through_cut","placement":placement,"requires_review":true});
        self.placed.push(placement);
        Ok(result)
    }

    /// Emit a world-coordinate solid. Cut faces use the reverse winding of
    /// the removed prism. Its two caps become inner loops in the end faces.
    pub fn step(&self, index: usize) -> Result<String, String> {
        let pose = self.placed.get(index).ok_or("Unaccepted plate")?;
        let part = &self.parts[index];
        let [x, y] = pose.window_mm;
        let [w, h, t] = part.dimensions_mm;
        let outer = Solid::extrude([w, h, t]);
        let cut = Solid::extrude([x, y, t]);
        let [dx, dy, z] = pose.origin_mm;
        let mut points = outer
            .points
            .map(|[a, b, c]| [a + dx, b + dy, c + z])
            .to_vec();
        let [bw, bh, _] = self.parts[0].dimensions_mm;
        points.extend(
            cut.points
                .map(|[a, b, c]| [a + (bw - x) / 2., b + (bh - y) / 2., c + z]),
        );
        let inner = cut.faces.map(|[a, b, c, d]| [d + 8, c + 8, b + 8, a + 8]);
        let mut faces = outer.faces.to_vec();
        faces.extend_from_slice(&inner[2..]);
        // Check the actual cut shell, including each inner loop.
        let mut edges = BTreeMap::new();
        let mut volume = 0.;
        for ring in faces.iter().chain(&inner[..2]) {
            let [a, b, c, d] = ring.map(|i| super::sub(points[i], pose.origin_mm));
            volume += (super::dot(a, super::cross(b, c)) + super::dot(a, super::cross(c, d))) / 6.;
            for j in 0..4 {
                let (u, v) = (ring[j], ring[(j + 1) % 4]);
                if points[u] == points[v] || points[u].iter().any(|n| !n.is_finite()) {
                    return Err("Collapsed edge at world coordinates".into());
                }
                let pair = edges.entry((u.min(v), u.max(v))).or_insert([0, 0]);
                pair[usize::from(u < v)] += 1;
            }
        }
        if !volume.is_finite() || (volume - pose.volume_mm3).abs() > pose.volume_mm3 * 1e-9 {
            return Err("Cut boundary disagrees with net volume".into());
        }
        if edges.len() != 24 || edges.values().any(|pair| *pair != [1, 1]) {
            return Err("Open window boundary".into());
        }
        Ok(step::render(&part.id, index, &points, &faces, &inner[..2]))
    }

    /// Package verified component files, preserving each body's entity numbers.
    pub fn assemble(&self, files: &[String]) -> Result<String, String> {
        if self.pending().is_some() || files.len() != self.parts.len() {
            return Err("Incomplete frame".into());
        }
        step::bundle(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plates() -> Vec<Component> {
        vec![
            Component {
                id: "bottom".into(),
                supports: vec![],
                material: "steel".into(),
                dimensions_mm: [100., 50., 4.],
                assumptions: Value::Null,
            },
            Component {
                id: "top".into(),
                supports: vec!["bottom".into()],
                material: "steel".into(),
                dimensions_mm: [70., 60., 2.],
                assumptions: Value::Null,
            },
        ]
    }

    #[test]
    fn validate_contact_in_world_coordinates() {
        let parts = plates();
        let mut frame = Frame::plan(plates(), String::new()).unwrap();
        let cut = json!({"width_mm":45.5,"height_mm":23.});
        frame.accept(&cut).unwrap();
        let base = &frame.placed[0];
        for bad in [
            [15., -5., 4.1],
            [15., -5., 3.9],
            [15.1, -5., 4.],
            [15., -4., 4.],
        ] {
            assert!(contact(base, parts[0].dimensions_mm, bad, &parts[1], base.window_mm).is_err());
        }
        let before = frame.pending();
        assert!(frame
            .accept(&json!({"width_mm":45.,"height_mm":23.}))
            .is_err());
        assert_eq!(frame.pending(), before);
        let top = frame.accept(&cut).unwrap();
        assert_eq!(top["placement"]["origin_mm"], json!([15., -5., 4.]));
        assert_eq!(top["placement"]["contact_area_mm2"], 2453.5);
        assert_eq!(frame.step(1).unwrap().matches("EDGE_CURVE(").count(), 24);
    }

    #[test]
    fn reject_ambiguous_supports_and_windows_that_block_a_later_part() {
        let mut invalid = plates();
        invalid[1].supports.clear();
        assert!(Frame::plan(invalid, String::new()).is_err());
        let mut frame = Frame::plan(plates(), String::new()).unwrap();
        for cut in [
            json!({"width_mm":69,"height_mm":20}),
            json!({"width_mm":0,"height_mm":23}),
            json!({"width_mm":20,"height_mm":20,"z":50}),
        ] {
            assert!(frame.accept(&cut).is_err());
        }
        assert!(frame.assemble(&[]).is_err());
        assert!(frame.step(0).is_err());
    }
}
