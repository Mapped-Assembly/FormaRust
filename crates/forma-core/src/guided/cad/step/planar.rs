//! Indexed planar B-rep. Split T junctions from CSG and require exactly
//! two opposite uses of every edge before emitting any assembly bytes.
use super::*;
use std::collections::BTreeSet;
fn dot(a: Point, b: Point) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn length(a: Point) -> f64 {
    dot(a, a).sqrt()
}
#[cfg(test)]
type Part = (u32, Vec<Vec<Point>>);
#[cfg(test)]
pub(crate) fn workbench(parts: &[Part]) -> Result<String, String> {
    mixed(
        &parts
            .iter()
            .map(|(id, m)| (*id, m, None, None, None))
            .collect::<Vec<_>>(),
    )
}
type ShapeRef<'a> = (
    u32,
    &'a Vec<Vec<Point>>,
    Option<&'a crate::workbench::kernel::Solid>,
    Option<&'a (
        crate::workbench::spline::Skin,
        crate::workbench::kernel::Solid,
    )>,
    Option<&'a crate::workbench::spatial::Boundary>,
);
pub(crate) fn mixed(parts: &[ShapeRef<'_>]) -> Result<String, String> {
    if parts.is_empty() {
        return Err("Create a solid before exporting".into());
    }
    let mut file = header("workbench");
    file.text = file
        .text
        .replace("Forma rectangular solid", "Forma workbench");
    let mut solids = vec![];
    for &(id, mesh, shape, patch, spatial) in parts {
        if let Some(boundary) = spatial {
            solids.extend(super::spatial::emit(&mut file, boundary, id));
            continue;
        }
        if let Some((patch, stock)) = patch {
            solids.extend(super::analytic::emit(&mut file, stock, id, Some(patch))?);
            continue;
        }
        if let Some(shape) = shape {
            solids.extend(super::analytic::emit(&mut file, shape, id, None)?);
            continue;
        }
        let mut pos = Vec::new();
        let mut keys = BTreeMap::new();
        let mut loops = vec![];
        for f in mesh {
            let mut ring = vec![];
            for &p in f {
                let key = p.map(|v| (v * 1e7).round() as i64);
                let i = *keys.entry(key).or_insert_with(|| {
                    pos.push(p);
                    pos.len() - 1
                });
                ring.push(i);
            }
            loops.push(ring)
        }
        if pos.len() > 6000 {
            return Err("Export limited to 6000 vertices per part".into());
        }
        let points: Vec<_> = pos
            .iter()
            .map(|[x, y, z]| file.add(format!("CARTESIAN_POINT('',({x:.16E},{y:.16E},{z:.16E}))")))
            .collect();
        let vertices: Vec<_> = points
            .iter()
            .map(|p| file.add(format!("VERTEX_POINT('',{p})")))
            .collect();
        let mut edges = BTreeMap::new();
        let mut uses = BTreeMap::new();
        let mut faces = vec![];
        let mut adj = vec![vec![]; loops.len()];
        for (index, f) in loops.iter().enumerate() {
            let mut oriented = vec![];
            for i in 0..f.len() {
                let a = f[i];
                let b = f[(i + 1) % f.len()];
                let d = sub(pos[b], pos[a]);
                let l = length(d);
                if l < 1e-7 {
                    return Err("Edge below STEP tolerance".into());
                }
                let mut chain = vec![(0., a), (l, b)];
                for (k, &p) in pos.iter().enumerate() {
                    if k == a || k == b {
                        continue;
                    }
                    let r = sub(p, pos[a]);
                    let t = dot(r, d) / l;
                    if t > 1e-7 && t < l - 1e-7 && length(cross(r, d)) < 1e-7 * l {
                        chain.push((t, k))
                    }
                }
                chain.sort_by(|a, b| a.0.total_cmp(&b.0));
                for pair in chain.windows(2) {
                    let (a, b) = (pair[0].1, pair[1].1);
                    let key = (a.min(b), a.max(b));
                    let e = edges.entry(key).or_insert_with(|| {
                        let (u, v) = key;
                        let dir = file.unit_direction(sub(pos[v], pos[u]));
                        let vector = file.add(format!("VECTOR('',{dir},1.)"));
                        let line = file.add(format!("LINE('',{},{vector})", points[u]));
                        file.add(format!(
                            "EDGE_CURVE('',{},{},{line},.T.)",
                            vertices[u], vertices[v]
                        ))
                    });
                    if uses.insert((a, b), index).is_some() {
                        return Err("Non-manifold STEP edge".into());
                    }
                    let sense = if a < b { ".T." } else { ".F." };
                    oriented.push(file.add(format!("ORIENTED_EDGE('',*,*,{e},{sense})")));
                }
            }
            let boundary = file.add(format!("EDGE_LOOP('',({}))", oriented.join(",")));
            let bound = file.add(format!("FACE_OUTER_BOUND('',{boundary},.T.)"));
            let u = sub(pos[f[1]], pos[f[0]]);
            let n = f
                .iter()
                .skip(2)
                .map(|&i| cross(u, sub(pos[i], pos[f[0]])))
                .find(|&v| length(v) > 1e-10)
                .ok_or("Collapsed STEP face")?;
            let normal = file.unit_direction(n);
            let reference = file.unit_direction(u);
            let axes = file.add(format!(
                "AXIS2_PLACEMENT_3D('',{},{normal},{reference})",
                points[f[0]]
            ));
            let plane = file.add(format!("PLANE('',{axes})"));
            faces.push(file.add(format!("ADVANCED_FACE('',({bound}),{plane},.T.)")));
        }
        for (&(a, b), &i) in &uses {
            adj[i].push(*uses.get(&(b, a)).ok_or("Open STEP shell")?)
        }
        let mut seen = BTreeSet::new();
        for i in 0..faces.len() {
            if seen.contains(&i) {
                continue;
            }
            let mut stack = vec![i];
            let mut group = vec![];
            let mut vol = 0.;
            while let Some(j) = stack.pop() {
                if seen.insert(j) {
                    stack.extend(adj[j].iter().copied());
                    group.push(faces[j].clone());
                    let face = &mesh[j];
                    for e in face.windows(2) {
                        vol += dot(face[0], cross(e[0], e[1]))
                    }
                }
            }
            if vol <= 0. {
                return Err("Enclosed voids cannot be exported yet".into());
            }
            let shell = file.add(format!("CLOSED_SHELL('',({}))", group.join(",")));
            solids.push(file.add(format!("MANIFOLD_SOLID_BREP('Part {id}',{shell})")));
        }
    }
    Ok(finish(file, &solids.join(",")))
}
