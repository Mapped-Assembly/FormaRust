//! Decode the AP214 spline-sheet profile from STEP entities, including
//! edge loops and rational 2D pcurves. Reject unsupported topologies.
use super::*;
use crate::workbench::spline::sheet::{self, Axis, Surface, Trim};
const BAD: &str = "Unsupported or inconsistent STEP surface model";
fn axis(degree: &str, m: &str, k: &str, flag: &str) -> R<Axis> {
    if !matches!(flag, ".T." | ".F.") {
        return Err(BAD.into());
    }
    let mult = m.split(',').collect::<Vec<_>>();
    let vals = k.split(',').collect::<Vec<_>>();
    let degree = degree.parse::<usize>().map_err(|_| BAD)?;
    if mult.len() != vals.len() || vals.len() > 45 || !(1..=6).contains(&degree) {
        return Err(BAD.into());
    }
    let mut knots = vec![];
    for (n, val) in mult.into_iter().zip(vals) {
        let n = n.parse::<usize>().map_err(|_| BAD)?;
        if n == 0 || n > degree + 1 {
            return Err(BAD.into());
        }
        knots.extend(std::iter::repeat_n(number(val)?, n));
    }
    Ok(Axis {
        degree,
        knots,
        periodic: flag == ".T.",
    })
}
impl Model<'_> {
    pub(super) fn support(&self, e: &Entity) -> R<Surface> {
        if e.refs.len() > 38 * 38 || e.raw.len() > 90000 {
            return Err(BAD.into());
        }
        let rational = e.rational();
        let s = e
            .raw
            .strip_prefix(if rational {
                "(BOUNDED_SURFACE()B_SPLINE_SURFACE("
            } else {
                "B_SPLINE_SURFACE_WITH_KNOTS('',"
            })
            .ok_or(BAD)?;
        let (du, s) = s.split_once(',').ok_or(BAD)?;
        let (dv, s) = s.split_once(",((").ok_or(BAD)?;
        let (grid, s) = s.split_once(")),.UNSPECIFIED.,").ok_or(BAD)?;
        let (fu, s) = s.split_once(',').ok_or(BAD)?;
        let (fv, s) = s.split_once(',').ok_or(BAD)?;
        let s = s
            .strip_prefix(if rational {
                ".F.)B_SPLINE_SURFACE_WITH_KNOTS(("
            } else {
                ".F.,("
            })
            .ok_or(BAD)?;
        let (k, tail) = super::curves::knots(s)?;
        let parts = k.split("),(").collect::<Vec<_>>();
        let [mu, mv, ku, kv] = parts.as_slice() else {
            return Err(BAD.into());
        };
        let u = axis(du, mu, ku, fu)?;
        let v = axis(dv, mv, kv, fv)?;
        let mut weights = vec![];
        if rational {
            let w = tail
                .strip_prefix("GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE(((")
                .and_then(|s| s.strip_suffix(")))REPRESENTATION_ITEM('')SURFACE())"))
                .ok_or(BAD)?;
            if !w
                .split("),(")
                .map(|row| row.split(',').count())
                .eq(grid.split("),(").map(|row| row.split(',').count()))
            {
                return Err(BAD.into());
            }
            weights = w
                .split("),(")
                .flat_map(|row| row.split(','))
                .map(number)
                .collect::<R<Vec<_>>>()?;
            if weights.len() != e.refs.len() {
                return Err(BAD.into());
            }
        } else if !tail.is_empty() {
            return Err(BAD.into());
        }
        let mut i = 0;
        let mut net = vec![];
        for row in grid.split("),(") {
            let mut controls = vec![];
            for token in row.split(',') {
                let id = token
                    .strip_prefix('#')
                    .and_then(|t| t.parse().ok())
                    .ok_or(BAD)?;
                let [x, y, z] = self.point(id, "CARTESIAN_POINT")?;
                controls.push([x, y, z, weights.get(i).copied().unwrap_or(1.)]);
                i += 1;
            }
            if v.periodic {
                let n = controls.len().checked_sub(v.degree).ok_or(BAD)?;
                if controls[..v.degree] != controls[n..] {
                    return Err(BAD.into());
                }
                controls.truncate(n)
            }
            net.push(controls);
        }
        if u.periodic {
            let n = net.len().checked_sub(u.degree).ok_or(BAD)?;
            if net[..u.degree] != net[n..] {
                return Err(BAD.into());
            }
            net.truncate(n)
        }
        Ok(Surface {
            u,
            v,
            net,
            trims: vec![],
            tolerance_mm: 0.35,
        })
    }
    pub(super) fn uv_point(&self, id: Index) -> R<[f64; 2]> {
        let q = self
            .get(id, "CARTESIAN_POINT")?
            .raw
            .strip_prefix("CARTESIAN_POINT('',(")
            .and_then(|s| s.strip_suffix("))"))
            .ok_or(BAD)?;
        let (x, y) = q.split_once(',').ok_or(BAD)?;
        Ok([number(x)?, number(y)?])
    }
    fn trim(&self, wire: &Entity, surface: Index, id: Id) -> R<Trim> {
        let mut points = vec![];
        let mut handles = vec![];
        if !(3..=128).contains(&wire.refs.len()) {
            return Err(BAD.into());
        }
        for &edge in &wire.refs {
            let oriented = self.get(edge, "ORIENTED_EDGE")?;
            let edge = self.get(oriented.id(0)?, "EDGE_CURVE")?;
            let curve = self.get(edge.id(2)?, "SURFACE_CURVE")?;
            let pc = self.get(curve.id(1)?, "PCURVE")?;
            if pc.id(0)? != surface {
                return Err(BAD.into());
            }
            let rep = self.get(pc.id(1)?, "DEFINITIONAL_REPRESENTATION")?;
            let arc = self.get(rep.id(0)?, "")?;
            if !(2..=3).contains(&arc.refs.len()) || arc.raw.len() > 1024 {
                return Err(BAD.into());
            }
            points.push(self.uv_point(arc.id(0)?)?);
            handles.push(if arc.refs.len() == 3 {
                let [x, y] = self.uv_point(arc.id(1)?)?;
                let w = arc
                    .raw
                    .split_once("RATIONAL_B_SPLINE_CURVE((")
                    .and_then(|(_, s)| s.split(',').nth(1))
                    .ok_or(BAD)?;
                Some([x, y, number(w)?])
            } else {
                None
            });
        }
        if handles.iter().all(Option::is_none) {
            handles.clear()
        }
        Ok(Trim {
            id,
            points,
            handles,
        })
    }
    pub(super) fn sheets(&self, model: &Entity) -> R<String> {
        let reps: Vec<_> = self
            .0
            .values()
            .filter(|e| e.kind == "MANIFOLD_SURFACE_SHAPE_REPRESENTATION")
            .collect();
        let [rep] = reps.as_slice() else {
            return Err(BAD.into());
        };
        let external = rep.refs.len() == 3 && self.get(rep.id(0)?, "AXIS2_PLACEMENT_3D").is_ok();
        if (!external && self.1 != 1.)
            || !(1..=16).contains(&model.refs.len())
            || self
                .0
                .values()
                .filter(|e| e.kind == "ADVANCED_FACE")
                .count()
                != model.refs.len()
        {
            return Err(BAD.into());
        }
        let mut nodes = vec![];
        for &id in &model.refs {
            let shell = self.get(id, "")?;
            if shell.refs.len() != 1 || !matches!(shell.kind, "OPEN_SHELL" | "CLOSED_SHELL") {
                return Err(BAD.into());
            }
            let face = self.get(shell.id(0)?, "ADVANCED_FACE")?;
            if !(2..=14).contains(&face.refs.len()) {
                return Err(BAD.into());
            }
            if external {
                let surface = self.external_face(face)?;
                let closed = surface.u.periodic && surface.v.periodic && surface.trims.is_empty();
                if closed != (shell.kind == "CLOSED_SHELL") {
                    return Err(BAD.into());
                }
                nodes.push(Node {
                    step_assembly: None,
                    finish: None,
                    id: nodes.len() as Id + 1,
                    name: String::new(),
                    material: String::new(),
                    pose: Pose::default(),
                    feature: Kind::Surface {
                        surface: Box::new(surface),
                    },
                });
                continue;
            }
            let sid = *face.refs.last().ok_or(BAD)?;
            let mut s = self.support(self.get(sid, "")?)?;
            for &b in &face.refs[1..face.refs.len() - 1] {
                let bound = self.get(b, "FACE_BOUND")?;
                let wire = self.get(bound.id(0)?, "EDGE_LOOP")?;
                s.trims.push(self.trim(wire, sid, s.trims.len() as Id + 1)?)
            }
            nodes.push(Node {
                step_assembly: None,
                finish: None,
                id: nodes.len() as Id + 1,
                name: String::new(),
                material: String::new(),
                pose: Pose::default(),
                feature: Kind::Surface {
                    surface: Box::new(s),
                },
            });
        }
        let doc = json!({"version":1,"motion":"inspection","nodes":nodes});
        limits(&doc)?;
        let text = doc.to_string();
        if text.len() > 511_900 {
            return Err(BAD.into());
        }
        build(&nodes)?;
        if external {
            return Ok(text);
        }
        // Verify the entire canonical DATA graph, including the 3D lifts,
        // orientation flags, seam duplication and repeated control rows.
        // Labels, comments and header timestamps carry no model data.
        let expected = compact(&sheet::write(&nodes)?)?;
        self.verify_sheet_graph(&Model::parse(&expected)?)?;
        Ok(text)
    }
}
// Compare numeric values independent of Part 21 exponent formatting.
// Remove reference labels only after Model::parse has checked them.
fn record(e: &Entity) -> R<String> {
    use std::fmt::Write;
    let mut out = String::new();
    let mut chars = e.raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '#' {
            out.push('#');
            while chars.peek().is_some_and(char::is_ascii_digit) {
                chars.next();
            }
        } else if c.is_ascii_digit() || matches!(c, '+' | '-') {
            let mut s = String::from(c);
            while chars
                .peek()
                .is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | 'E'))
            {
                s.push(chars.next().unwrap());
            }
            let value = s.parse::<f64>().map_err(|_| BAD)?;
            if !value.is_finite() {
                return Err(BAD.into());
            }
            write!(out, "[{:x}]", (value + 0.).to_bits()).unwrap();
        } else {
            out.push(c)
        }
    }
    Ok(out)
}
impl Model<'_> {
    fn roots(&self) -> R<Vec<Index>> {
        let mut roots = vec![];
        for kind in [
            "SHAPE_DEFINITION_REPRESENTATION",
            "PRODUCT_RELATED_PRODUCT_CATEGORY",
            "APPLICATION_PROTOCOL_DEFINITION",
        ] {
            let mut ids = self.0.iter().filter(|(_, e)| e.kind == kind);
            roots.push(*ids.next().ok_or(BAD)?.0);
            if ids.next().is_some() {
                return Err(BAD.into());
            }
        }
        Ok(roots)
    }
    fn verify_sheet_graph(&self, expected: &Model) -> R<()> {
        if self.0.len() != expected.0.len() {
            return Err(BAD.into());
        }
        let mut pending: Vec<_> = self.roots()?.into_iter().zip(expected.roots()?).collect();
        let mut seen = BTreeMap::new();
        let mut used = BTreeSet::new();
        while let Some((a, b)) = pending.pop() {
            if let Some(old) = seen.insert(a, b) {
                if old != b {
                    return Err(BAD.into());
                }
                continue;
            }
            if !used.insert(b) {
                return Err(BAD.into());
            }
            let (x, y) = (self.get(a, "")?, expected.get(b, "")?);
            if x.refs.len() != y.refs.len() || record(x)? != record(y)? {
                return Err(BAD.into());
            }
            pending.extend(x.refs.iter().copied().zip(y.refs.iter().copied()));
        }
        if seen.len() != self.0.len() {
            return Err(BAD.into());
        }
        Ok(())
    }
}
