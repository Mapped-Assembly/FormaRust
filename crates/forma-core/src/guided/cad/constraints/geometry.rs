//! Orthogonal material cells for exact contact and interference, plus the
//! corresponding trimmed planar boundary for STEP.
use super::super::{cross, dot, step, sub, Point, Solid};
use super::{add, Pose, EPS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Pocket,
    Through,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Feature {
    pub kind: Kind,
    width_mm: f64,
    height_mm: f64,
    #[serde(default)]
    pub offset_mm: [f64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<super::pattern::Grid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    depth_mm: Option<f64>,
}

#[derive(Clone, Copy)]
pub(super) struct Block {
    pub lo: Point,
    pub hi: Point,
}

impl Block {
    pub fn world(self, pose: Pose) -> Self {
        let a = pose.point(self.lo);
        let b = pose.point(self.hi);
        Self {
            lo: std::array::from_fn(|i| a[i].min(b[i])),
            hi: std::array::from_fn(|i| a[i].max(b[i])),
        }
    }

    pub fn overlap(self, b: Self) -> Point {
        std::array::from_fn(|i| self.hi[i].min(b.hi[i]) - self.lo[i].max(b.lo[i]))
    }

    // Peel disjoint slabs off the intersection on each axis.
    fn remove(mut self, cut: Self, out: &mut Vec<Self>) {
        if self.overlap(cut).iter().any(|v| *v <= 0.) {
            out.push(self);
            return;
        }
        for i in 0..3 {
            if self.lo[i] < cut.lo[i] {
                let mut slice = self;
                slice.hi[i] = cut.lo[i];
                self.lo[i] = cut.lo[i];
                out.push(slice);
            }
            if self.hi[i] > cut.hi[i] {
                let mut slice = self;
                slice.lo[i] = cut.hi[i];
                self.hi[i] = cut.hi[i];
                out.push(slice);
            }
        }
    }
}

pub(super) struct Shape {
    pub cells: Vec<Block>,
    pub volume: f64,
    points: Vec<Point>,
    faces: Vec<[usize; 4]>,
    holes: [Vec<[usize; 4]>; 2],
}

impl Shape {
    pub fn build(dims: Point, features: &[Feature]) -> Result<Self, String> {
        if features.len() > 16 {
            return Err("At most 16 cuts per component".into());
        }
        let stock = Solid::extrude(dims);
        let mut shape = Self {
            volume: stock.validate(dims)?.volume_mm3,
            cells: vec![Block {
                lo: [0.; 3],
                hi: dims,
            }],
            points: stock.points.to_vec(),
            faces: stock.faces.to_vec(),
            holes: Default::default(),
        };
        let mut cuts: Vec<Block> = vec![];
        let [w, h, t] = dims;
        for f in features {
            let (x, y) = (f.width_mm, f.height_mm);
            let z = match (f.kind, f.depth_mm) {
                (Kind::Through, None) => t,
                (Kind::Pocket, Some(d)) if t - d >= EPS => d,
                _ => {
                    return Err(format!(
                    "Through cuts omit depth_mm. Pocket depth_mm must be positive and less than {t}"
                ))
                }
            };
            if [x, y, z].iter().any(|v| !v.is_finite() || *v < EPS) {
                return Err("Cut dimensions must be positive".into());
            }
            let lo = [
                (w - x) / 2. + f.offset_mm[0],
                (h - y) / 2. + f.offset_mm[1],
                t - z,
            ];
            let cut = Block {
                lo,
                hi: [lo[0] + x, lo[1] + y, t],
            };
            if (0..2).any(|i| lo[i] < EPS || dims[i] - cut.hi[i] < EPS) {
                return Err(format!("Keep each cut strictly inside the {w} by {h} face"));
            }
            if cuts
                .iter()
                .any(|b| b.overlap(cut)[..2].iter().all(|v| *v > -EPS))
            {
                return Err("Separate cut footprints".into());
            }
            cuts.push(cut);
            for cell in std::mem::take(&mut shape.cells) {
                cell.remove(cut, &mut shape.cells)
            }
            shape.volume -= x * y * z;
            let tool = Solid::extrude([x, y, z]);
            let n = shape.points.len();
            shape.points.extend(tool.points.map(|p| add(p, lo)));
            let inner = tool.faces.map(|[a, b, c, d]| [d + n, c + n, b + n, a + n]);
            shape.holes[1].push(inner[1]);
            if f.kind == Kind::Through {
                shape.holes[0].push(inner[0]);
            } else {
                shape.faces.push(inner[0]);
            }
            shape.faces.extend_from_slice(&inner[2..]);
        }
        Ok(shape)
    }

    pub fn validate(&self, pose: Pose) -> Result<(), String> {
        let points: Vec<_> = self.points.iter().map(|p| pose.point(*p)).collect();
        let mut volume = 0.;
        let mut edges = BTreeMap::new();
        for ring in self.faces.iter().chain(self.holes.iter().flatten()) {
            let [a, b, c, d] = ring.map(|i| sub(points[i], pose.origin_mm));
            volume += (dot(a, cross(b, c)) + dot(a, cross(c, d))) / 6.;
            for j in 0..4 {
                let (u, v) = (ring[j], ring[(j + 1) % 4]);
                if points[u] == points[v] {
                    return Err("Collapsed world edge".into());
                }
                edges.entry((u.min(v), u.max(v))).or_insert([0, 0])[usize::from(u < v)] += 1;
            }
        }
        if edges.values().any(|counts| *counts != [1, 1])
            || !volume.is_finite()
            || volume <= 0.
            || (volume - self.volume).abs() > volume * 1e-8
        {
            return Err("Invalid shell or net volume".into());
        }
        Ok(())
    }

    pub fn render(&self, id: &str, index: usize, pose: Pose) -> String {
        let points: Vec<_> = self.points.iter().map(|p| pose.point(*p)).collect();
        step::trimmed(id, index, &points, &self.faces, &self.holes)
    }
}
