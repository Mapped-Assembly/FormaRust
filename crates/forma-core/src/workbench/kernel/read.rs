//! Bounded STEP Part 21 reader for manifold B-reps and rigid assemblies.
//! Interpret topological references, never a product name or embedded Forma data.
use super::*;
use std::rc::Rc;
mod assembly;
pub(in crate::workbench) use assembly::Tree;
mod caps;
mod curves;
mod external;
mod heal;
use heal::{EdgeAudit, Healing};
mod moments;
mod sections;
mod sheet;
mod spline;

type Index = u32;
struct Entity<'a> {
    kind: &'a str,
    raw: &'a str,
    refs: Vec<Index>,
}
impl Entity<'_> {
    fn id(&self, i: usize) -> R<Index> {
        self.refs
            .get(i)
            .copied()
            .ok_or_else(|| format!("Missing {} reference", self.kind))
    }
    fn sense(&self) -> R<bool> {
        if self.raw.ends_with(".T.)") {
            Ok(true)
        } else if self.raw.ends_with(".F.)") {
            Ok(false)
        } else {
            Err("Expected STEP orientation".into())
        }
    }
    fn radius(&self) -> R<f64> {
        let r = number(
            self.raw
                .rsplit_once(',')
                .ok_or("Missing radius")?
                .1
                .trim_end_matches(')'),
        )?;
        positive(r)?;
        Ok(r)
    }
}
fn number(s: &str) -> R<f64> {
    s.parse::<f64>()
        .ok()
        .filter(|x| x.abs() <= 1e6)
        .ok_or_else(|| "Invalid STEP coordinate".into())
}
fn compact(text: &str) -> R<String> {
    tokenize(text, &mut BTreeMap::new())
}
type Labels = BTreeMap<Index, [String; 2]>;
// Only retain the first two strings of identity-bearing records.
// The parser still sees empty tokens, so quoted references stay inert.
fn label_id(prefix: &str) -> Option<Index> {
    let (key, entity) = prefix.split_once('=')?;
    match entity.split_once('(')?.0 {
        "PRODUCT" | "NEXT_ASSEMBLY_USAGE_OCCURRENCE" | "MAPPED_ITEM" => {
            key.strip_prefix('#')?.parse().ok()
        }
        _ => None,
    }
}
fn tokenize(text: &str, labels: &mut Labels) -> R<String> {
    let mut record = 0;
    let mut field = 0;
    if text.len() > 8_000_000 {
        return Err("STEP file exceeds 8 MB".into());
    }
    let mut out = String::new();
    let mut it = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\'' => {
                let mut label = if field < 2 {
                    label_id(&out[record..]).map(|id| &mut labels.entry(id).or_default()[field])
                } else {
                    None
                };
                loop {
                    let c = match it.next().ok_or("Unterminated STEP string")? {
                        '\'' if it.peek() == Some(&'\'') => it.next().unwrap(),
                        '\'' => break,
                        c => c,
                    };
                    if let Some(s) = label.as_mut() {
                        s.push(c)
                    }
                }
                field += 1;
                out.push_str("''");
            }
            '/' if it.peek() == Some(&'*') => {
                it.next();
                loop {
                    if it.next().ok_or("Unterminated STEP comment")? == '*'
                        && it.peek() == Some(&'/')
                    {
                        it.next();
                        break;
                    }
                }
            }
            ';' => {
                out.push(';');
                record = out.len();
                field = 0;
            }
            c if c.is_ascii_whitespace() => (),
            c => out.push(c.to_ascii_uppercase()),
        }
    }
    if !out.starts_with("ISO-10303-21;HEADER;") || !out.ends_with("ENDSEC;END-ISO-10303-21;") {
        return Err("Incomplete STEP file".into());
    }
    Ok(out)
}
// A view of one representation. Scaled views share the entity and unit tables.
struct Model<'a>(
    Rc<BTreeMap<Index, Entity<'a>>>,
    f64,
    Rc<BTreeMap<Index, f64>>,
);
impl<'a> Model<'a> {
    fn parse(text: &'a str) -> R<Self> {
        let mut table = BTreeMap::new();

        let data = text
            .split_once(";DATA;")
            .ok_or("Missing STEP data")?
            .1
            .strip_suffix("ENDSEC;END-ISO-10303-21;")
            .ok_or("Bad STEP trailer")?;
        for rec in data.split_terminator(';') {
            if table.len() >= 120_000 {
                return Err("STEP entity limit".into());
            }
            let (label, raw) = rec
                .strip_prefix('#')
                .and_then(|s| s.split_once('='))
                .ok_or("Expected STEP record")?;
            let id = label.parse::<Index>().map_err(|_| "Bad STEP label")?;
            let kind = raw.split_once('(').ok_or("Bad STEP entity")?.0;
            if raw.contains("FACETED_BREP(") {
                return Err("Unsupported faceted STEP geometry".into());
            }
            let refs = raw
                .split('#')
                .skip(1)
                .map(|s| {
                    s.split(|c: char| !c.is_ascii_digit())
                        .next()
                        .unwrap_or("")
                        .parse::<Index>()
                        .map_err(|_| "Bad reference")
                })
                .collect::<Result<Vec<_>, _>>()?;
            if !raw.ends_with(')') || table.insert(id, Entity { kind, raw, refs }).is_some() {
                return Err("Malformed or duplicate STEP entity".into());
            }
        }
        if table
            .values()
            .flat_map(|v| &v.refs)
            .any(|k| !table.contains_key(k))
        {
            return Err("Broken STEP reference".into());
        }
        let mut model = Self(Rc::new(table), 1., Rc::default());
        // Only units selected by a representation context set the scale.
        // Conversion bases and tolerance records can name other units.
        let mut scales = BTreeMap::new();
        for (&id, context) in model.0.iter() {
            if let Some((_, tail)) = context.raw.split_once("GLOBAL_UNIT_ASSIGNED_CONTEXT((") {
                let list = tail.split_once("))").ok_or("Invalid STEP unit context")?.0;
                let mut lengths = vec![];
                for label in list.split(',') {
                    let id = label
                        .strip_prefix('#')
                        .and_then(|v| v.parse().ok())
                        .ok_or("Invalid STEP unit reference")?;
                    let entry = model.get(id, "")?;
                    if entry.raw.contains("LENGTH_UNIT(") {
                        lengths.push(model.scale(entry, 0)?);
                    }
                }
                if lengths.len() != 1 {
                    return Err("Ambiguous STEP length units".into());
                }
                scales.insert(id, lengths[0]);
            }
        }
        let scale = *scales
            .values()
            .next()
            .ok_or("Missing STEP length unit context")?;
        if scales.values().any(|&s| s != scale) && !model.has_assembly() {
            return Err("Mixed STEP length contexts".into());
        }
        model.1 = scale;
        model.2 = Rc::new(scales);
        Ok(model)
    }
    // Follow the product binding. Do not promote unused entities to
    // top-level features or silently omit unsupported items in the root.
    fn spline_items(&self, kind: &str, item: &str) -> R<Vec<&Entity<'a>>> {
        const BAD: &str = "Invalid STEP spline representation";
        let mut roots = self
            .0
            .values()
            .filter(|e| e.kind == "SHAPE_DEFINITION_REPRESENTATION");
        let root = roots.next().ok_or(BAD)?;
        if roots.next().is_some() || root.refs.len() != 2 {
            return Err(BAD.into());
        }
        let rep = self.get(root.id(1)?, kind)?;
        let (&context, mut items) = rep.refs.split_last().ok_or(BAD)?;
        if !self
            .get(context, "")?
            .raw
            .contains("GLOBAL_UNIT_ASSIGNED_CONTEXT(")
        {
            return Err(BAD.into());
        }
        if let Some((&id, rest)) = items.split_first() {
            if self.get(id, "")?.kind == "AXIS2_PLACEMENT_3D" {
                items = rest;
            }
        }
        if items.is_empty()
            || items.len() > 32
            || self.0.values().filter(|e| e.kind == item).count() != items.len()
            || items
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != items.len()
        {
            return Err(BAD.into());
        }
        items.iter().map(|&id| self.get(id, item)).collect()
    }
    fn scale(&self, e: &Entity, depth: usize) -> R<f64> {
        if depth > 4 || !e.raw.contains("LENGTH_UNIT(") {
            return Err("Invalid STEP length conversion".into());
        }
        for (unit, k) in [
            (".MILLI.", 1.),
            (".CENTI.", 10.),
            ("$", 1000.),
            (".MICRO.", 0.001),
        ] {
            if e.raw.contains(&format!("SI_UNIT({unit},.METRE.)")) {
                return Ok(k);
            }
        }
        if e.raw.contains("CONVERSION_BASED_UNIT(") {
            let factor = self.get(e.id(0)?, "LENGTH_MEASURE_WITH_UNIT")?;
            let raw = factor
                .raw
                .strip_prefix("LENGTH_MEASURE_WITH_UNIT(")
                .and_then(|s| s.split_once(','))
                .ok_or("Missing STEP conversion factor")?
                .0;
            let k = number(
                raw.strip_prefix("LENGTH_MEASURE(")
                    .and_then(|v| v.strip_suffix(')'))
                    .unwrap_or(raw),
            )?;
            if k > 0. {
                return Ok(k * self.scale(self.get(factor.id(0)?, "")?, depth + 1)?);
            }
        }
        Err("Unsupported STEP length unit".into())
    }
    fn get(&self, id: Index, kind: &str) -> R<&Entity<'a>> {
        let v = self.0.get(&id).ok_or("Missing entity")?;
        if kind.is_empty() || v.kind == kind {
            Ok(v)
        } else {
            Err(format!("Expected {kind} at #{id}, got {}", v.kind))
        }
    }
    fn point(&self, id: Index, kind: &str) -> R<P> {
        let s = self
            .get(id, kind)?
            .raw
            .rsplit_once('(')
            .ok_or("Missing coordinates")?
            .1
            .trim_end_matches(')');
        let v = s.split(',').map(number).collect::<R<Vec<_>>>()?;
        let p: P = v.try_into().map_err(|_| "Expected three coordinates")?;
        Ok(if kind == "CARTESIAN_POINT" {
            mul(p, self.1)
        } else {
            p
        })
    }
    fn frame(&self, entity: &Entity) -> R<(P, P)> {
        let f = self.get(entity.id(0)?, "AXIS2_PLACEMENT_3D")?;
        let d = self.point(f.id(1)?, "DIRECTION")?;
        if norm(d) < EPS {
            return Err("Zero direction".into());
        }
        Ok((self.point(f.id(0)?, "CARTESIAN_POINT")?, unit(d)))
    }
    fn surface(&self, id: Index) -> R<(&Entity<'a>, &Entity<'a>)> {
        let face = self.get(id, "ADVANCED_FACE")?;
        let surface = self.get(*face.refs.last().ok_or("No STEP surface")?, "")?;
        if !matches!(surface.kind, "PLANE" | "CYLINDRICAL_SURFACE") && !surface.spline_surface() {
            return Err(format!("Unsupported STEP surface {}", surface.kind));
        }
        Ok((face, surface))
    }
    // Both uses of an edge are known before checking its associations.
    // Their order in the file need not match the order of the two faces.
    fn surface_bindings(&self, curve: &Entity, surfaces: [Index; 2]) -> R<()> {
        let bad = "Invalid STEP surface curve binding";
        let seam = curve.kind == "SEAM_CURVE";
        let ids = curve.refs.get(1..).ok_or(bad)?;
        let preferred = if curve.raw.ends_with(".PCURVE_S1.)") {
            Some(0)
        } else if curve.raw.ends_with(".PCURVE_S2.)") {
            Some(1)
        } else if curve.raw.ends_with(".CURVE_3D.)") {
            None
        } else {
            return Err(bad.into());
        };
        if !(1..=2).contains(&ids.len())
            || preferred.is_some_and(|i| i >= ids.len())
            || seam && (ids.len() != 2 || surfaces[0] != surfaces[1])
        {
            return Err(bad.into());
        }
        let mut first = None;
        let mut uv = None;
        for (i, &id) in ids.iter().enumerate() {
            let item = self.get(id, "")?;
            // An ordinary surface_curve may name the support directly.
            let support = if item.kind == "PCURVE" {
                let &[base, rep] = item.refs.as_slice() else {
                    return Err(bad.into());
                };
                let repr = self.get(rep, "DEFINITIONAL_REPRESENTATION")?;
                let &[geometry, context] = repr.refs.as_slice() else {
                    return Err(bad.into());
                };
                self.get(geometry, "")?;
                if !self
                    .get(context, "")?
                    .raw
                    .contains("GEOMETRIC_REPRESENTATION_CONTEXT(2)")
                    || seam && uv == Some(geometry)
                {
                    return Err(bad.into());
                }
                uv = Some(geometry);
                base
            } else if !seam && preferred != Some(i) {
                id
            } else {
                return Err(bad.into());
            };
            if !surfaces.contains(&support) || surfaces[0] != surfaces[1] && first == Some(support)
            {
                return Err(bad.into());
            }
            first = Some(support);
        }
        Ok(())
    }

    // An explicit trim is additional evidence for the two topological
    // vertices. Never discard it and simply trust the underlying curve.
    fn cartesian_trim(
        &self,
        trim: &Entity,
        start: P,
        end: P,
        audit: &mut EdgeAudit,
    ) -> R<&Entity<'a>> {
        let &[basis, first, last] = trim.refs.as_slice() else {
            return Err("Unsupported STEP trim selectors".into());
        };
        let curve = self.get(basis, "")?;
        if trim.raw != format!("TRIMMED_CURVE('',#{basis},(#{first}),(#{last}),.T.,.CARTESIAN.)")
            || !matches!(curve.kind, "LINE" | "CIRCLE")
            || near(start, end)
        {
            return Err("Invalid Cartesian STEP trim".into());
        }
        audit.selector(first, self.point(first, "CARTESIAN_POINT")?, start, end)?;
        audit.selector(last, self.point(last, "CARTESIAN_POINT")?, end, start)?;
        Ok(curve)
    }
    fn solid(&self, s: &Entity, id: Id, healing: &mut Healing) -> R<Node> {
        let shell = self.get(s.id(0)?, "CLOSED_SHELL")?;
        if shell.refs.is_empty() || shell.refs.len() > 5000 {
            return Err("Invalid outer shell size".into());
        }
        let mut faces: Vec<_> = shell.refs.iter().map(|&i| (i, 0usize)).collect();
        if (s.kind == "BREP_WITH_VOIDS") != (s.refs.len() > 1) {
            return Err("Invalid STEP solid shell count".into());
        }
        for (owner, &id) in s.refs.iter().enumerate().skip(1) {
            let inner = self.get(id, "ORIENTED_CLOSED_SHELL")?;
            if inner.refs.len() != 1 || inner.sense()? {
                return Err("Void shell must be reversed".into());
            }
            let cavity = self.get(inner.id(0)?, "CLOSED_SHELL")?;
            if cavity.refs.is_empty() || faces.len() + cavity.refs.len() > 5000 {
                return Err("Invalid void shell size".into());
            }
            faces.extend(cavity.refs.iter().map(|&i| (i, owner)));
        }
        // Choose the extrusion frame from the cylinder axis, or the cap normals.
        let mut roof = None;
        let mut normals = vec![];
        let mut axis = None;
        for &(i, _) in &faces {
            let (_, surf) = self.surface(i)?;
            if surf.spline_surface() {
                if roof.is_some() || faces.len() != 6 {
                    return Err("Only one rectangular NURBS roof is supported".into());
                }
                roof = Some(self.patch(surf)?);
                continue;
            }
            let (_, d) = self.frame(surf)?;
            if surf.kind == "CYLINDRICAL_SURFACE" {
                axis = Some(d);
            }
            normals.push(d)
        }
        let z = axis
            .or_else(|| {
                std::iter::once(BASIS[2])
                    .chain(normals.iter().copied())
                    .find(|&v| {
                        normals.iter().any(|&n| norm(cross(n, v)) < EPS)
                            && normals
                                .iter()
                                .all(|&n| dot(n, v).abs() < EPS || norm(cross(n, v)) < EPS)
                    })
            })
            .ok_or("No common prism axis")?;
        let z = if z[2] < 0. { mul(z, -1.) } else { z };
        let pose = Pose {
            pitch: z[0].hypot(z[1]).atan2(z[2]).to_degrees(),
            yaw: if z[0].hypot(z[1]) < 1e-12 {
                0.
            } else {
                z[1].atan2(z[0]).to_degrees()
            },
            ..Pose::default()
        };
        let mut pose = roof.as_ref().map_or(pose, |(_, frame)| *frame);
        let axes = BASIS.map(|p| rotate(p, pose));
        let local = |p| axes.map(|u| dot(p, u));
        let vertex = |i| -> R<P> {
            Ok(local(self.point(
                self.get(i, "VERTEX_POINT")?.id(0)?,
                "CARTESIAN_POINT",
            )?))
        };
        let flat = |p: P| xy(p[0], p[1]);
        let mut uses = BTreeMap::<Index, (bool, usize, Index)>::new();
        let mut neighbors = vec![Vec::new(); faces.len()];
        let mut extents = vec![(f64::INFINITY, f64::NEG_INFINITY); s.refs.len()];
        let mut paired = BTreeSet::new();
        let mut caps = vec![];
        let mut walls = vec![];
        let mut heights = vec![];
        let mut flux = 0.;
        let mut budget = 25_000usize;
        for (index, &(i, owner)) in faces.iter().enumerate() {
            let inner = owner != 0;
            let (face, surf) = self.surface(i)?;
            let sid = *face.refs.last().ok_or("No STEP surface")?;
            let (origin, n) = if surf.spline_surface() {
                let (patch, _) = roof.as_ref().ok_or("Missing patch")?;
                let [x, y, z, _] = patch.net[0][0];
                if !face.sense()? || inner {
                    return Err("Unsupported orientation for spline roof".into());
                }
                ([x, y, z], axes[2])
            } else {
                self.frame(surf)?
            };
            let (origin, n) = (local(origin), local(n));
            let cyl = surf.kind == "CYLINDRICAL_SURFACE";
            let cap = !cyl && norm(flat(n)) < EPS;
            if (cyl && norm(flat(n)) > EPS) || (!cap && !cyl && n[2].abs() > EPS) {
                return Err("Sloped or cross-axis STEP surface".into());
            }
            let mut rims = vec![];
            let mut trims = vec![];
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for &b in &face.refs[..face.refs.len() - 1] {
                let bound = self.get(b, "")?;
                if !matches!(bound.kind, "FACE_BOUND" | "FACE_OUTER_BOUND") {
                    return Err("Invalid face bound".into());
                }
                let wire = self.get(bound.id(0)?, "EDGE_LOOP")?;
                let mut first = None;
                let mut last = None;
                for &o in &wire.refs {
                    budget = budget.checked_sub(1).ok_or("STEP edge limit")?;
                    let oe = self.get(o, "ORIENTED_EDGE")?;
                    let eid = oe.id(0)?;
                    let edge = self.get(eid, "EDGE_CURVE")?;
                    let forward = (oe.sense()? == bound.sense()?) != inner;
                    let previous = uses.insert(eid, (forward, index, sid));
                    if let Some((prev, other, _)) = previous {
                        if faces[other].1 != owner {
                            return Err("STEP edge shared between shells".into());
                        }
                        if prev == forward || !paired.insert(eid) {
                            return Err("Non-manifold STEP edge".into());
                        }
                        neighbors[index].push(other);
                        neighbors[other].push(index);
                    }
                    let (a, b) = (edge.id(0)?, edge.id(1)?);
                    let (u, v) = if oe.sense()? { (a, b) } else { (b, a) };
                    first.get_or_insert(u);
                    if last.is_some_and(|x| x != u) {
                        return Err("Broken STEP edge loop".into());
                    }
                    last = Some(v);
                    let (a, b) = if forward {
                        (vertex(a)?, vertex(b)?)
                    } else {
                        (vertex(b)?, vertex(a)?)
                    };
                    let mut curve = self.get(edge.id(2)?, "")?;
                    if matches!(curve.kind, "SURFACE_CURVE" | "SEAM_CURVE") {
                        if let Some((_, _, other)) = previous {
                            self.surface_bindings(curve, [other, sid])?;
                        }
                        curve = self.get(curve.id(0)?, "")?
                    }
                    let mut audit = EdgeAudit {
                        healing,
                        node: id,
                        edge: eid,
                        first_use: previous.is_none(),
                    };
                    if curve.kind == "TRIMMED_CURVE" {
                        let (start, end) = if edge.sense()? == forward {
                            (a, b)
                        } else {
                            (b, a)
                        };
                        curve = self.cartesian_trim(
                            curve,
                            map(axes, start),
                            map(axes, end),
                            &mut audit,
                        )?;
                    }
                    if curve.kind == "LINE" {
                        let p = local(self.point(curve.id(0)?, "CARTESIAN_POINT")?);
                        let vector = self.get(curve.id(1)?, "VECTOR")?;
                        let d = local(self.point(vector.id(0)?, "DIRECTION")?);
                        if norm(d) < EPS
                            || near(a, b)
                            || (dot(d, sub(b, a)) > 0.) != (edge.sense()? == forward)
                        {
                            return Err("Invalid STEP line trim".into());
                        }
                        audit.line(curve.id(0)?, p, unit(d), a, b, axes)?;
                    }
                    for p in [a, b] {
                        lo = lo.min(p[2]);
                        hi = hi.max(p[2]);
                        let v = sub(p, origin);
                        let error = if cyl {
                            norm(flat(v)) - surf.radius()? * self.1
                        } else {
                            dot(n, v)
                        };
                        if error.abs() > EPS {
                            return Err("STEP vertex off surface".into());
                        }
                    }
                    let h = a[2];
                    if (h - b[2]).abs() > EPS {
                        if cap || curve.kind != "LINE" || !near(flat(a), flat(b)) {
                            return Err("Expected straight axial edge".into());
                        }
                        continue;
                    }
                    let start = rims.len();
                    let (a, b) = (flat(a), flat(b));
                    match curve.kind {
                        "LINE" if !cyl => rims.push((h, Edge::line(a, b))),
                        "CIRCLE" if cyl || cap => {
                            let (c, d) = self.frame(curve)?;
                            let (c, d) = (local(c), local(d));
                            let r = curve.radius()? * self.1;
                            if norm(flat(d)) > EPS
                                || (c[2] - h).abs() > EPS
                                || (cyl && !near(flat(c), flat(origin)))
                                || [a, b]
                                    .iter()
                                    .any(|&p| (norm(sub(p, flat(c))) - r).abs() > EPS)
                            {
                                return Err("Invalid STEP circular trim".into());
                            }
                            let c = flat(c);
                            let ccw = (d[2] > 0.) == (edge.sense()? == forward);
                            let mut arc = Edge::arc(a, b, c, ccw);
                            let full = near(a, b);
                            if full {
                                arc.b = sub(mul(c, 2.), a)
                            }
                            for _ in 0..if full { 2 } else { 1 } {
                                if arc.sweep().abs() > PI * 0.99 {
                                    let m = arc.at(0.5);
                                    rims.push((h, Edge { b: m, ..arc }));
                                    rims.push((h, Edge { a: m, ..arc }));
                                } else {
                                    rims.push((h, arc))
                                }
                                std::mem::swap(&mut arc.a, &mut arc.b);
                            }
                        }
                        _ => return Err(format!("Unsupported STEP trim {}", curve.kind)),
                    }
                    if cap {
                        let (from, to) = if forward {
                            (edge.id(0)?, edge.id(1)?)
                        } else {
                            (edge.id(1)?, edge.id(0)?)
                        };
                        caps::record(&mut trims, &rims[start..], eid, from, to);
                    }
                }
                if first.is_none() || first != last {
                    return Err("Unclosed STEP loop".into());
                }
            }
            if rims.is_empty() {
                return Err("Missing STEP rim".into());
            }
            let span = &mut extents[owner];
            span.0 = span.0.min(lo);
            span.1 = span.1.max(hi);
            if cap {
                let signed = area(&rims.into_iter().map(|(_, e)| e).collect());
                if (signed * n[2] > 0.) != (face.sense()? != inner) {
                    return Err("Inverted STEP cap".into());
                }
                caps.push(caps::Face::new(owner, lo, signed, trims)?);
                flux += lo * signed;
            } else {
                if hi - lo < EPS
                    || rims
                        .iter()
                        .any(|(h, _)| (h - lo).abs() > EPS && (h - hi).abs() > EPS)
                {
                    return Err("Expected two level wall trims".into());
                }
                heights.extend([lo, hi]);
                for (h, e) in rims {
                    if (h - lo).abs() < EPS {
                        // A cylinder's positive normal is radial for either axis sign.
                        if cyl && e.ccw != (face.sense()? != inner) {
                            return Err("Inverted cylindrical wall".into());
                        }
                        if !cyl
                            && (dot(cross(sub(e.b, e.a), BASIS[2]), n) > 0.)
                                != (face.sense()? != inner)
                        {
                            return Err("Inverted planar STEP wall".into());
                        }
                        walls.push(sections::Wall {
                            lo,
                            hi,
                            owner,
                            edge: e,
                        })
                    }
                }
            }
        }
        if paired.len() != uses.len() {
            return Err("Open STEP shell".into());
        }
        // Each declared shell must form one edge-connected component.
        // A seam can legitimately occur twice on the same cylindrical face.
        let mut seen = vec![false; faces.len()];
        for start in 0..faces.len() {
            if seen[start] {
                continue;
            }
            if start > 0 && faces[start - 1].1 == faces[start].1 {
                return Err("Disconnected STEP shell".into());
            }
            let mut stack = vec![start];
            while let Some(i) = stack.pop() {
                if !seen[i] {
                    seen[i] = true;
                    stack.extend(neighbors[i].iter().copied());
                }
            }
        }
        let (bottom, top) = extents[0];
        if extents[1..]
            .iter()
            .any(|&(lo, hi)| lo <= bottom + EPS || hi >= top - EPS)
        {
            return Err("STEP cavity reaches exterior cap".into());
        }
        heights.sort_by(f64::total_cmp);
        heights.dedup_by(|a, b| (*a - *b).abs() < EPS);
        if heights.len() > 41 || walls.len() > 5000 {
            return Err("STEP section limit".into());
        }
        caps::check(&mut caps)?;
        let shape = sections::solid(&heights, &walls)?;
        if (shape.volume() - flux).abs() > 1e-7 * shape.volume().max(1.) {
            return Err("STEP cap and side volumes disagree".into());
        }
        let feature = if let Some((patch, _)) = roof {
            spline::restore(patch, &mut pose, &shape)?
        } else {
            Kind::Imported {
                layers: shape.layers,
            }
        };
        Ok(Node {
            step_assembly: None,
            finish: None,
            id,
            pose,
            name: format!("Imported {id}"),
            material: String::new(),
            feature,
        })
    }
}
impl Design {
    /// Decode STEP as stock features. The caller applies a normal revision-checked load.
    pub fn import_step(text: &str) -> R<String> {
        Self::read_stock(text, Healing::default())
    }

    /// Opt into bounded solid edge repairs. The tolerance is in millimetres
    /// and may not exceed 0.001. See step_properties.healing for the audit.
    pub fn import_step_with_healing(text: &str, tolerance_mm: f64) -> R<String> {
        Self::read_stock(text, Healing::new(tolerance_mm)?)
    }

    fn read_stock(text: &str, mut healing: Healing) -> R<String> {
        let mut labels = Labels::new();
        let compact = tokenize(text, &mut labels)?;
        let model = Model::parse(&compact)?;
        let assembly = model.has_assembly();
        if healing.tolerance_mm > 0.
            && model
                .0
                .values()
                .any(|e| matches!(e.kind, "GEOMETRIC_CURVE_SET" | "SHELL_BASED_SURFACE_MODEL"))
        {
            return Err("STEP healing supports solid imports only".into());
        }
        if assembly
            && model
                .0
                .values()
                .any(|e| matches!(e.kind, "GEOMETRIC_CURVE_SET" | "SHELL_BASED_SURFACE_MODEL"))
        {
            return Err("Only solid STEP assemblies are supported".into());
        }
        if model.0.values().any(|e| e.kind == "GEOMETRIC_CURVE_SET") {
            let sets = model.spline_items(
                "GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION",
                "GEOMETRIC_CURVE_SET",
            )?;
            if model.0.values().any(|e| {
                matches!(
                    e.kind,
                    "ADVANCED_FACE"
                        | "OPEN_SHELL"
                        | "CLOSED_SHELL"
                        | "MANIFOLD_SOLID_BREP"
                        | "SHELL_BASED_SURFACE_MODEL"
                )
            }) {
                return Err("Mixed wireframe and face models are unsupported".into());
            }
            return model.wireframe(&sets);
        }
        if let Some(shell) = model
            .0
            .values()
            .find(|e| e.kind == "SHELL_BASED_SURFACE_MODEL")
        {
            if model
                .0
                .values()
                .filter(|e| e.kind == "SHELL_BASED_SURFACE_MODEL")
                .count()
                != 1
                || model
                    .0
                    .values()
                    .any(|e| matches!(e.kind, "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS"))
            {
                return Err("Unsupported mixed STEP model".into());
            }
            model.spline_items(
                "MANIFOLD_SURFACE_SHAPE_REPRESENTATION",
                "SHELL_BASED_SURFACE_MODEL",
            )?;
            return model.sheets(shell);
        }
        if model
            .0
            .values()
            .any(|e| e.raw.contains("SHELL_BASED_SURFACE_MODEL(") || e.kind == "OPEN_SHELL")
        {
            return Err("Unsupported STEP sheet topology".into());
        }
        let nodes = if assembly {
            model.assembly(&labels, &mut healing)?
        } else {
            let mut nodes = vec![];
            for s in model
                .0
                .values()
                .filter(|v| matches!(v.kind, "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS"))
            {
                if nodes.len() >= 32 {
                    return Err("Too many STEP solids".into());
                }
                nodes.push(model.solid(s, nodes.len() as Id + 1, &mut healing)?);
            }
            nodes
        };
        if nodes.is_empty() {
            return Err("No manifold STEP solids".into());
        }
        let mut doc = json!({"version":1,"motion":"inspection","nodes":nodes});
        if doc.to_string().len() > 512_000 {
            return Err("Imported design too large".into());
        }
        // Verification is transient. Only nodes enter the editable document.
        doc["step_properties"] = moments::report(&nodes)?;
        if healing.tolerance_mm > 0. {
            doc["step_properties"]["healing"] = json!(healing);
        }
        Ok(doc.to_string())
    }
}

#[cfg(test)]
mod foreign;

// The engraving has no common prism axis. Reintegrate its exported planar
// shell directly, following the STEP product binding and oriented edge uses.
pub(in crate::workbench) fn verify_planar_export(
    text: &str,
    expected: f64,
    limits: [P; 2],
) -> R<()> {
    let compact = compact(text)?;
    let m = Model::parse(&compact)?;
    let solids = m.spline_items("ADVANCED_BREP_SHAPE_REPRESENTATION", "MANIFOLD_SOLID_BREP")?;
    let [solid] = solids.as_slice() else {
        return Err("Expected one engraved solid".into());
    };
    let shell = m.get(solid.id(0)?, "CLOSED_SHELL")?;
    let mut mesh = Mesh::new();
    let mut uses = BTreeSet::new();
    for &id in &shell.refs {
        let (face, surface) = m.surface(id)?;
        if surface.kind != "PLANE" || !face.sense()? || face.refs.len() != 2 {
            return Err("Expected one planar outer loop".into());
        }
        let (origin, n) = m.frame(surface)?;
        let outer = m.get(face.id(0)?, "FACE_OUTER_BOUND")?;
        let ring = m.get(outer.id(0)?, "EDGE_LOOP")?;
        let mut vertices = Vec::new();
        let mut ends = Vec::new();
        for &edge in &ring.refs {
            let oriented = m.get(edge, "ORIENTED_EDGE")?;
            let key = oriented.id(0)?;
            let forward = oriented.sense()?;
            let curve = m.get(key, "EDGE_CURVE")?;
            m.get(curve.id(2)?, "LINE")?;
            if !uses.insert((key, forward)) {
                return Err("Repeated planar edge".into());
            }
            let start = curve.id(usize::from(!forward))?;
            ends.push((start, curve.id(usize::from(forward))?));
            let v = m.get(start, "VERTEX_POINT")?;
            let p = m.point(v.id(0)?, "CARTESIAN_POINT")?;
            if dot(sub(p, origin), n).abs() > EPS {
                return Err("Vertex off STEP plane".into());
            }
            vertices.push(p);
        }
        if !outer.sense()?
            || ends.len() < 3
            || ends
                .iter()
                .enumerate()
                .any(|(i, p)| p.1 != ends[(i + 1) % ends.len()].0)
            || !normal(&vertices).iter().all(|c| c.is_finite())
            || dot(normal(&vertices), n) < 1. - EPS
        {
            return Err("Broken planar face winding".into());
        }
        mesh.push(vertices);
    }
    if uses.iter().any(|&(k, f)| !uses.contains(&(k, !f)))
        || bounds(&mesh)
            .iter()
            .zip(limits)
            .any(|(&p, q)| norm(sub(p, q)) > 1e-6)
        || (volume(&mesh) - expected).abs() > 1e-6_f64.max(expected * 1e-9)
    {
        return Err("Engraved STEP shell or measurements changed".into());
    }
    Ok(())
}
