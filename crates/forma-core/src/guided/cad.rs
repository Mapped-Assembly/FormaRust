//! Deterministic solid generation from replayed mechanical specifications.
//! The host owns file I/O. An inference attempt never writes an artifact.
pub mod catalog;
pub mod constraints;
pub mod frame;
mod profile;
pub mod radial;
pub(crate) mod step;
pub mod turning;

use super::Run;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// One local-coordinate extrusion, in support-first order within a job.
#[derive(Debug, Serialize)]
pub struct Component {
    /// Product identifier from the verified graph.
    pub id: String,
    /// Direct mounting prerequisites.
    pub supports: Vec<String>,
    /// Accepted material label, without engineering certification.
    pub material: String,
    /// Width, height and extrusion thickness.
    pub dimensions_mm: [f64; 3],
    /// Provisional selections and their rationale, or null for specified parts.
    pub assumptions: Value,
}

/// Measurements computed from the oriented boundary, in millimetres.
#[derive(Debug, Serialize, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Checks {
    /// Measured X, Y and Z spans.
    pub extents_mm: [f64; 3],
    /// Positive volume of the oriented shell.
    pub volume_mm3: f64,
    /// Planar face count.
    pub faces: usize,
    /// Number of shared, oppositely oriented edges.
    pub edges: usize,
    /// Distinct corner count.
    pub vertices: usize,
}

impl Run {
    /// Use the replayed component answers only. In particular, edits to the display
    /// snapshot cannot introduce paths, change dimensions or skip a task.
    pub fn cad_components(&self) -> Result<Vec<Component>, String> {
        let workflow = self
            .workflow
            .as_ref()
            .filter(|_| self.completed())
            .ok_or("CAD requires a completed guided mechanical assembly")?;
        let mut pending = workflow.cad_inputs()?;
        let mut ordered = Vec::new();
        let mut ready = BTreeSet::new();
        while !pending.is_empty() {
            let i = pending
                .iter()
                .position(|p| p.supports.iter().all(|s| ready.contains(s)))
                .ok_or("Unresolved CAD component dependencies")?;
            let component = pending.remove(i);
            ready.insert(component.id.clone());
            ordered.push(component);
        }
        Ok(ordered)
    }
}

type Point = [f64; 3];

struct Solid {
    points: [Point; 8],
    faces: [[usize; 4]; 6],
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn cross([x, y, z]: Point, [a, b, c]: Point) -> Point {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}

fn dot(a: Point, b: Point) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}

impl Solid {
    fn extrude([w, h, t]: Point) -> Self {
        let points = [
            [0., 0., 0.],
            [w, 0., 0.],
            [w, h, 0.],
            [0., h, 0.],
            [0., 0., t],
            [w, 0., t],
            [w, h, t],
            [0., h, t],
        ];
        let faces = [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [1, 2, 6, 5],
            [2, 3, 7, 6],
            [3, 0, 4, 7],
        ];
        Self { points, faces }
    }

    fn validate(&self, expected: Point) -> Result<Checks, String> {
        // Keep every edge comfortably above the exported 1e-7 mm uncertainty.
        if expected.iter().any(|x| !x.is_finite() || *x < 1e-6) {
            return Err("Non-finite dimension or edge below CAD tolerance".into());
        }
        let mut hi = [0.0_f64; 3];
        for (i, p) in self.points.iter().enumerate() {
            if self.points[..i].contains(p) {
                return Err("Coincident vertices".into());
            }
            for axis in 0..3 {
                if p[axis] != 0.0 && p[axis] != expected[axis] {
                    return Err("Vertex outside the specified corner set".into());
                }
                hi[axis] = hi[axis].max(p[axis]);
            }
        }
        let mut edges = BTreeMap::new();
        let mut volume = 0.;
        for face in self.faces {
            let [a, b, c, d] = face.map(|i| self.points[i]);
            let normal = cross(sub(b, a), sub(d, a));
            if dot(normal, sub(a, expected.map(|v| v / 2.))) <= 0. || dot(normal, sub(c, a)) != 0. {
                return Err("Degenerate, inward or non-planar face".into());
            }
            for i in 0..4 {
                let (u, v) = (face[i], face[(i + 1) % 4]);
                if sub(self.points[u], self.points[v])
                    .iter()
                    .filter(|x| **x != 0.)
                    .count()
                    != 1
                {
                    return Err("Expected an axis-aligned edge".into());
                }
                let counts = edges.entry((u.min(v), u.max(v))).or_insert([0, 0]);
                counts[usize::from(u < v)] += 1;
            }
            // Signed tetrahedra for the two triangles in each outward face.
            volume += (dot(a, cross(b, c)) + dot(a, cross(c, d))) / 6.;
        }
        if edges.len() != 12 || edges.values().any(|c| *c != [1, 1]) {
            return Err("Shell is open or non-manifold".into());
        }
        let target: f64 = expected.iter().product();
        if hi != expected
            || !volume.is_finite()
            || volume <= 0.
            || !target.is_finite()
            || (volume - target).abs() > target * 1e-10
        {
            return Err("Solid bounds or signed volume disagree with accepted dimensions".into());
        }
        Ok(Checks {
            extents_mm: hi,
            volume_mm3: volume,
            faces: self.faces.len(),
            edges: edges.len(),
            vertices: self.points.len(),
        })
    }
}

impl Component {
    /// Build a checked planar solid and return an ISO 10303-21 exchange file.
    pub fn step(&self) -> Result<(String, Checks), String> {
        if self.id.is_empty()
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        {
            return Err("Invalid STEP product identifier".into());
        }
        let solid = Solid::extrude(self.dimensions_mm);
        let checks = solid.validate(self.dimensions_mm)?;
        Ok((step::write(&self.id, &solid), checks))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_boundary_independently_of_requested_dimensions() {
        let dims = [19.5, 43., 1.25];
        let mut part = Solid::extrude(dims);
        let checks = part.validate(dims).unwrap();
        assert_eq!(checks.volume_mm3, 1048.125);
        assert!(part.validate([19., 43., 1.25]).is_err());
        part.faces[2] = part.faces[3];
        assert!(part.validate(dims).unwrap_err().contains("non-manifold"));
        let mut part = Solid::extrude(dims);
        part.faces[0].reverse();
        assert!(part.validate(dims).unwrap_err().contains("inward"));
        for value in [0., -1., 1e-9, f64::INFINITY, f64::NAN, f64::MAX] {
            let dims = [value, 2., 3.];
            assert!(Solid::extrude(dims).validate(dims).is_err());
        }
    }
}
