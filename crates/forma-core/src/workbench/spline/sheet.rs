//! Open rational surfaces. Keep the authored control net and trim curves
//! independent of the display mesh and out of the solid model.
use super::*;
mod compose;
mod curve;
mod exchange;
pub(in crate::workbench) use exchange::write;
mod domain;
mod query;
mod tessellate;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::workbench) struct Axis {
    pub(in crate::workbench) degree: usize,
    pub(in crate::workbench) knots: Vec<f64>,
    #[serde(default)]
    pub(in crate::workbench) periodic: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::workbench) struct Trim {
    pub(in crate::workbench) id: Id,
    pub(in crate::workbench) points: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::workbench) handles: Vec<Option<P>>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::workbench) struct Surface {
    pub(in crate::workbench) u: Axis,
    pub(in crate::workbench) v: Axis,
    pub(in crate::workbench) net: Vec<Vec<[f64; 4]>>,
    pub(in crate::workbench) tolerance_mm: f64,
    #[serde(default)]
    pub(in crate::workbench) trims: Vec<Trim>,
}

#[derive(Serialize)]
pub(in crate::workbench) struct Display {
    pub(in crate::workbench) id: Id,
    bounds: [P; 2],
    pub(in crate::workbench) mesh: Mesh,
    #[serde(skip)]
    pub(in crate::workbench) uv: Vec<[[f64; 2]; 3]>,
    sampled_error_mm: f64,
    boundary_edges: usize,
    seam_edges: usize,
}

impl Axis {
    // Unique cyclic controls are stored once. The periodic knot vector
    // includes p exterior knots on both ends of the active interval.
    pub(in crate::workbench) fn basis(&self, n: usize) -> R<Spline> {
        let p = self.degree;
        let k = &self.knots;
        if !(1..=6).contains(&p) || n <= p || n > 32 {
            return Err("Surface direction needs degree 1–6 and degree+1 to 32 controls".into());
        }
        let count = n + if self.periodic { p } else { 0 };
        if k.len() != count + p + 1 || k.windows(2).any(|w| w[0] > w[1]) {
            return Err("Incorrect surface knot count or ordering".into());
        }
        let (a, b) = (k[p], k[count]);
        if b - a < 1e-9 {
            return Err("Collapsed surface domain".into());
        }
        let t: Vec<_> = k.iter().map(|x| (x - a) / (b - a)).collect();
        if t.windows(2).any(|w| w[0] != w[1] && w[1] - w[0] < 1e-8) {
            return Err("Surface knot spans are too close".into());
        }
        if self.periodic {
            if p < 2
                || t.windows(2).any(|w| w[0] >= w[1])
                || (0..=2 * p).any(|i| (t[i + n] - t[i] - 1.).abs() > 1e-12)
            {
                return Err("Periodic directions need degree ≥2, simple knots and a consistent cyclic extension".into());
            }
        } else if t[..=p].iter().any(|x| *x != 0.)
            || t[n..].iter().any(|x| *x != 1.)
            || (1..n).any(|i| t[i + p] == t[i])
        {
            return Err("Invalid clamped end knots or interior multiplicity".into());
        }
        Ok(Spline {
            degree: p,
            knots: t,
        })
    }
}

impl Surface {
    pub(in crate::workbench) fn trim(
        &mut self,
        id: Id,
        points: Option<Vec<[f64; 2]>>,
        handles: Vec<Option<P>>,
    ) -> R<()> {
        let slot = self.trims.iter().position(|t| t.id == id);
        match (points, slot) {
            (Some(points), Some(i)) => {
                self.trims[i] = Trim {
                    id,
                    points,
                    handles,
                }
            }
            (Some(points), None) => self.trims.push(Trim {
                id,
                points,
                handles,
            }),
            (None, Some(i)) => {
                self.trims.remove(i);
            }
            (None, None) => return Err("Unknown surface trim".into()),
        }
        Ok(())
    }

    pub(in crate::workbench) fn patch(&self) -> R<Patch> {
        let m = self.net.len();
        let n = self.net.first().map_or(0, Vec::len);
        let u = self.u.basis(m)?;
        let v = self.v.basis(n)?;
        if !(1e-5..=1000.).contains(&self.tolerance_mm)
            || self
                .net
                .iter()
                .any(|row| row.len() != n || row.iter().any(|p| !(0.001..=1000.).contains(&p[3])))
        {
            return Err("Invalid surface net, rational weight or error budget".into());
        }
        let mut net = self.net.clone();
        if self.v.periodic {
            for row in &mut net {
                row.extend_from_within(..v.degree);
            }
        }
        if self.u.periodic {
            net.extend_from_within(..u.degree);
        }
        Ok(Patch {
            u,
            v,
            net,
            steps: 4,
        })
    }

    fn world_patch(&self, pose: Pose) -> R<Patch> {
        let mut patch = self.patch()?;
        for pole in patch.net.iter_mut().flatten() {
            let [x, y, z, w] = *pole;
            let [x, y, z] = add(rotate([x, y, z], pose), [pose.x, pose.y, pose.z]);
            *pole = [x, y, z, w];
        }
        Ok(patch)
    }
    pub(in crate::workbench) fn display(&self, id: Id, pose: Pose) -> R<Display> {
        if !matches!(pose.mate, Mate::Free) || pose.parent != 0 {
            return Err("A sheet supports free placement only".into());
        }
        let patch = self.patch()?;
        let periodic = [self.u.periodic, self.v.periodic];
        let trims = self.flatten(&patch)?;
        let initial = domain::triangles(&patch, periodic, &trims)?;
        let (mut mesh, uv, sampled_error_mm, boundary_edges, seam_edges) =
            tessellate::refine(&patch, periodic, initial, self.tolerance_mm, &trims)?;
        for p in mesh.iter_mut().flatten() {
            *p = add(rotate(*p, pose), [pose.x, pose.y, pose.z]);
            if p.iter().any(|x| !x.is_finite() || x.abs() > 1e6) {
                return Err("Surface outside workbench bounds".into());
            }
        }
        Ok(Display {
            id,
            bounds: bounds(&mesh),
            mesh,
            uv,
            sampled_error_mm,
            boundary_edges,
            seam_edges,
        })
    }
}

// A fixed parameter lattice makes the two occurrences of a shared point
// identical, including intersections approached from opposite directions.
const ONE: i64 = 1_000_000_000_000;
const LIMIT: usize = 20_000;
const BUDGET: &str =
    "Surface tessellation budget exceeded. Increase the tolerance or simplify trims";
type Uv = [i64; 2];
type Triangle = [Uv; 3];
fn signed(a: Uv, b: Uv, c: Uv) -> i128 {
    i128::from(b[0] - a[0]) * i128::from(c[1] - a[1])
        - i128::from(b[1] - a[1]) * i128::from(c[0] - a[0])
}
fn key(mut point: Uv, periodic: [bool; 2]) -> Uv {
    for i in 0..2 {
        if periodic[i] && point[i] == ONE {
            point[i] = 0;
        }
    }
    point
}

#[cfg(test)]
mod tests;
