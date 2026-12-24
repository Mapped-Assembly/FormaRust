//! Round a complete polygonal prism using separate axial and rim radii.
//! A circular wall sweeps a toroidal corner, with opposite major-radius
//! offsets at convex and reentrant vertices.
use super::*;
use kernel::Edge;

pub(super) const ID: usize = NETWORK + 1;
pub(super) fn targets(s: &Solid, picks: &mut Picks) {
    let [l] = s.layers.as_slice() else { return };
    let [w] = l.loops.as_slice() else { return };
    if w.len() > 32 || w.iter().any(|e| e.center.is_some()) {
        return;
    }
    let mut turns = String::new();
    for (i, e) in w.iter().enumerate() {
        let before = w[(i + w.len() - 1) % w.len()];
        let turn = cross(before.dir(e.a), e.dir(e.a))[2];
        if turn.abs() < EPS {
            return;
        }
        turns.push(if turn > 0. { '+' } else { '-' });
    }
    let key = format!("network/prism/{}/{turns}", 3 * w.len());
    for e in w {
        let at = |p: P, z| s.world([p[0], p[1], z]);
        picks.push(ID, key.clone(), &[at(e.a, l.lo), at(e.a, l.hi)]);
        for z in [l.lo, l.hi] {
            picks.push(ID, key.clone(), &[at(e.a, z), at(e.b, z)])
        }
    }
}
fn shifted(e: Edge, d: f64) -> Edge {
    let inset = |p| add(p, mul(cross(BASIS[2], e.dir(p)), d));
    Edge {
        a: inset(e.a),
        b: inset(e.b),
        ..e
    }
}
fn rail(e: Edge, z: f64) -> Rail {
    let at = |p: P| [p[0], p[1], z];
    match e.center {
        Some(c) => corner::circle(at(c), e.radius(), unit(sub(e.a, c)), unit(sub(e.b, c))),
        None => line(at(e.a), at(e.b)),
    }
}
pub(super) fn blend(s: &Solid, axial: f64, rims: [f64; 2], radii: Option<&[f64]>) -> R<Shell> {
    let [lower, upper] = rims;
    positive(lower)?;
    positive(upper)?;
    let layer = &s.layers[0];
    let lo = layer.lo + lower;
    let hi = layer.hi - upper;
    if hi - lo <= EPS {
        return Err("Opposing rim trims overlap".into());
    }
    let rounded = kernel::fillet_set(&layer.loops, axial, 0, radii)?;
    let mut shell = Shell::default();
    for &e in &rounded[0] {
        let out = unit(cross(e.dir(e.at(0.5)), BASIS[2]));
        shell.patch(vec![rail(e, lo), rail(e, hi)], out);
    }
    // Each end has a different offset contour. A spherical corner
    // can consume an arc on one end while leaving it on the other.
    for (z, end, side, rim, name) in [
        (lo, layer.lo, -1., lower, "Lower"),
        (hi, layer.hi, 1., upper, "Upper"),
    ] {
        let vertical = mul(BASIS[2], side);
        let mut cap = vec![];
        for &e in &rounded[0] {
            // A reentrant arc expands under inward offset. Only convex
            // arcs have a maximum rim radius set by the upright.
            if let Some(c) = e.center.filter(|_| e.ccw) {
                let remaining = e.radius() - rim;
                if remaining.abs() < 1e-10 {
                    let normals = [unit(sub(e.a, c)), unit(sub(e.b, c)), vertical];
                    shell.spherical_corner([c[0], c[1], z], normals, rim);
                    continue;
                }
                if remaining < 0. {
                    return Err(format!(
                        "Rim radius exceeds convex upright radius on {name} end at ({:.3}, {:.3})",
                        c[0], c[1]
                    ));
                }
            }
            let inset = shifted(e, rim);
            cap.push(inset);
            let mut control = rail(e, end);
            for q in &mut control {
                q[3] *= W
            }
            let out = unit(cross(e.dir(e.at(0.5)), BASIS[2]));
            shell.patch(
                vec![rail(e, z), control, rail(inset, end)],
                add(out, vertical),
            );
        }
        Solid::new(vec![kernel::Layer {
            lo,
            hi,
            loops: vec![cap.clone()],
        }])
        .map_err(|e| format!("{name} rim offset collides with another wall: {e}"))?;
        shell.plane(cap.iter().map(|&e| rail(e, end)).collect(), vertical);
    }
    Ok(shell)
}

pub(super) fn individual(s: &Solid, picks: &mut Picks) {
    let layer = &s.layers[0];
    let contour = &layer.loops[0];
    let mut all = Picks::default();
    targets(s, &mut all);
    let Some(owner) = all.keys.get(&ID) else {
        return;
    };
    for (i, e) in contour.iter().enumerate() {
        let at = |p: P, z| s.world([p[0], p[1], z]);
        let a = at(e.a, layer.lo);
        let b = at(e.a, layer.hi);
        for (j, path) in [[a, b], [a, at(e.b, layer.lo)], [b, at(e.b, layer.hi)]]
            .iter()
            .enumerate()
        {
            picks.push(
                mixed::PRISM + 3 * i + j,
                format!("member/{j}/{i}/{owner}"),
                path,
            );
        }
    }
}
pub(super) fn members(s: &Solid, axial: f64, rim: f64, laws: &Laws) -> R<Shell> {
    if rim > axial {
        return Err("Rim radius exceeds the axial radius".into());
    }
    let layer = &s.layers[0];
    let radius = |i| {
        laws.get(&(mixed::PRISM + 3 * i))
            .map_or(axial, |law| law[0])
    };
    for (&id, &[a, b]) in laws {
        if (id - mixed::PRISM).is_multiple_of(3) && (a != b || a < rim) {
            return Err(format!(
                "Upright {id} requires one radius at least as large as its corner rim"
            ));
        }
    }
    if laws.is_empty() {
        return blend(s, axial, [rim; 2], None);
    }
    let radii: Vec<_> = (0..layer.loops[0].len()).map(radius).collect();
    let rounded = kernel::fillet_set(&layer.loops, axial, 0, Some(&radii))?;
    let (lo, hi) = (layer.lo + rim, layer.hi - rim);
    if hi - lo <= EPS {
        return Err("Opposing rim trims overlap".into());
    }
    let mut shell = Shell::default();
    let mut caps: [Vec<Rail>; 2] = [vec![], vec![]];
    let mut outline = vec![];
    for (index, &e) in rounded[0].iter().enumerate() {
        let i = index / 2;
        let out = unit(cross(e.dir(e.at(0.5)), BASIS[2]));
        let inset = shifted(e, rim);
        let sphere = e.center.is_some() && e.ccw && radius(i) == rim;
        if !sphere {
            outline.push(inset)
        }
        let mut wall = [vec![], vec![]];
        let mut max = [rim; 2];
        let mut varied = false;
        for (j, (z, end, side)) in [(lo, layer.lo, -1.), (hi, layer.hi, 1.)]
            .into_iter()
            .enumerate()
        {
            let vertical = mul(BASIS[2], side);
            let id = mixed::PRISM + 3 * i + j + 1;
            if let Some(&law) = laws.get(&id).filter(|_| e.center.is_none()) {
                max[j] = rim.max(law[0]).max(law[1]);
                let at = |p: P| [p[0], p[1], z];
                let [a, b] = mixed::ribbon(
                    &mut shell,
                    [at(inset.a), at(inset.b)],
                    [out, vertical],
                    rim,
                    law,
                );
                wall[j] = a;
                caps[j].extend(b);
                varied = true;
                continue;
            }
            wall[j].push(rail(e, z));
            if sphere {
                let c = e.center.unwrap();
                let normals = [unit(sub(e.a, c)), unit(sub(e.b, c)), vertical];
                shell.spherical_corner([c[0], c[1], z], normals, rim);
            } else {
                caps[j].push(rail(inset, end));
                let mut control = rail(e, end);
                for q in &mut control {
                    q[3] *= W
                }
                shell.patch(
                    vec![rail(e, z), control, rail(inset, end)],
                    add(out, vertical),
                );
            }
        }
        if varied {
            if max[0] + max[1] >= layer.hi - layer.lo - EPS {
                return Err(format!("Overlapping rim trims along side {}", i + 1));
            }
            let [mut lower, upper] = wall;
            let vertical = |p: P| line([p[0], p[1], lo], [p[0], p[1], hi]);
            lower.push(vertical(e.b));
            lower.extend(upper.into_iter().rev().map(|mut r| {
                r.reverse();
                r
            }));
            let mut last = vertical(e.a);
            last.reverse();
            lower.push(last);
            shell.plane(lower, out)
        } else {
            shell.patch(vec![rail(e, lo), rail(e, hi)], out)
        }
    }
    Solid::new(vec![kernel::Layer {
        lo,
        hi,
        loops: vec![outline],
    }])
    .map_err(|e| format!("Rim offset collides with another wall: {e}"))?;
    for (edges, side) in caps.into_iter().zip([-1., 1.]) {
        if !laws.is_empty() {
            let boundary = edges
                .iter()
                .flat_map(|e| (0..steps(e.len())).map(move |i| sample(e, i)))
                .collect::<Vec<_>>();
            profiles::simple(&boundary).map_err(|_| "Rim radius collides with another wall")?;
        }
        shell.plane(edges, mul(BASIS[2], side))
    }
    Ok(shell)
}
