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
