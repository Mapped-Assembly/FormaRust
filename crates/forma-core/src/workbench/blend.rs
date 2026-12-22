//! Stable picks are resolved against the source solid in its local frame.
//! Numeric handles remain available for old documents and viewport picking.
use super::*;
use kernel::Solid;
use spline::{Patch, Skin};
mod corner;
mod rail;
pub(crate) mod shell;
mod turn;
use shell::*;
const RIM: usize = 100_000;
const BALL: usize = 200_000;
const RAIL: usize = 300_000;

#[derive(Default)]
pub(super) struct Picks {
    pub segments: Vec<(usize, P, P)>,
    pub keys: BTreeMap<usize, String>,
}
impl Picks {
    fn push(&mut self, id: usize, key: String, pts: &[P]) {
        self.keys.insert(id, key);
        self.segments
            .extend(pts.windows(2).map(|p| (id, p[0], p[1])))
    }
    pub fn collect(shape: Option<&Solid>, patch: Option<&(Skin, Solid)>) -> Self {
        let mut picks = Self::default();
        if let Some(s) = shape {
            let edges = s.edges();
            if !edges.is_empty() {
                let local = |p| s.axes.map(|d| dot(sub(p, s.origin), d));
                let [lo, hi] = bounds(&vec![edges
                    .iter()
                    .flat_map(|&(_, p, q)| [local(p), local(q)])
                    .collect()]);
                // Coordinates relative to the stock, independent of placement
                // and absolute dimensions. Changed topology invalidates picks.
                let key = |p| -> [i64; 3] {
                    let u = local(p);
                    std::array::from_fn(|k| {
                        ((u[k] - lo[k]) / (hi[k] - lo[k]).max(EPS) * 1e8).round() as i64
                    })
                };
                for &(id, p, q) in &edges {
                    let (a, b) = (key(p), key(q));
                    picks.push(
                        id,
                        format!("edge/{}/{:?}/{:?}", edges.len(), a.min(b), a.max(b)),
                        &[p, q],
                    )
                }
            }
            if let Some(profile) = turn::Profile::read(s) {
                profile.targets(s, &mut picks)
            }
            if let Some(limits) = corner::block(s) {
                corner::targets(s, limits, &mut picks)
            }
        }
        if let Some((Skin::Roof(p), s)) = patch {
            if let Some(profile) = rail::Profile::read(p) {
                profile.targets(p, s, &mut picks)
            }
        }
        picks
    }
}
pub(super) fn resolve(body: &Body, index: usize, saved: Option<&str>) -> R<(usize, String)> {
    let refs = &body.blend_refs;
    let key = match saved {
        Some(s) => s.to_string(),
        None => format!(
            "{}/{}",
            body.id,
            refs.get(&index).ok_or_else(|| format!(
                "Edge {index} on #{} unavailable. Reselect the edge",
                body.id
            ))?
        ),
    };
    let mut matches = refs
        .iter()
        .filter(|(_, v)| format!("{}/{}", body.id, v) == key);
    let Some((&resolved, _)) = matches.next() else {
        return Err(format!("Edge {key} changed or split. Reselect the edge"));
    };
    if matches.next().is_some() {
        return Err(format!("Ambiguous edge {key}. Reselect the edge"));
    }
    Ok((resolved, key))
}
pub(super) fn build(body: &Body, index: usize, r: f64, end: f64) -> R<(Mesh, (Skin, Solid))> {
    positive(r)?;
    positive(end)?;
    let (shell, s) = if index >= RAIL {
        let Some((Skin::Roof(p), s)) = &body.patch else {
            return Err("Expected a spline rail".into());
        };
        let profile = rail::Profile::read(p).ok_or("Unsupported rail")?;
        (profile.blend(index % 2, r, end)?, s)
    } else {
        let s = body.shape.as_ref().ok_or("Expected analytic stock")?;
        if index >= BALL && r != end {
            return Err("Use one radius for a rolling ball corner".into());
        }
        if index >= BALL {
            (
                corner::blend(
                    corner::block(s).ok_or("Expected an orthogonal box")?,
                    index - BALL,
                    r,
                )?,
                s,
            )
        } else {
            (
                turn::Profile::read(s)
                    .ok_or("Expected coaxial circular walls")?
                    .blend(index - RIM, [r, end])?,
                s,
            )
        }
    };
    Ok((shell.mesh(s)?, (Skin::Blend(shell), s.clone())))
}
pub(super) fn special(index: usize) -> bool {
    index >= RIM
}

#[cfg(test)]
mod tests;
