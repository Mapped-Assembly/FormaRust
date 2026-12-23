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
pub(super) fn blend(s: &Solid, axial: f64, rim: f64, radii: Option<&[f64]>) -> R<Shell> {
    if radii.map_or(rim > axial, |v| v.iter().any(|r| *r < rim)) {
        return Err("Rim radius exceeds the axial radius".into());
    }
    let mut layer = s.layers[0].clone();
    layer.loops = kernel::fillet_set(&layer.loops, axial, 0, radii)?;
    if layer.hi - layer.lo <= 2. * rim + EPS {
        return Err("Opposing rim trims overlap".into());
    }
    let lo = layer.lo + rim;
    let hi = layer.hi - rim;
    let mut shell = Shell::default();
    let mut caps = vec![];
    for &e in &layer.loops[0] {
        let out = unit(cross(e.dir(e.at(0.5)), BASIS[2]));
        shell.patch(vec![rail(e, lo), rail(e, hi)], out);
        let inset = shifted(e, rim);
        let sphere = e.center.is_some() && e.ccw && (e.radius() - rim).abs() < 1e-10;
        if !sphere {
            caps.push(inset)
        }
        for (z, end, side) in [(lo, layer.lo, -1.), (hi, layer.hi, 1.)] {
            let vertical = mul(BASIS[2], side);
            if sphere {
                let c = e.center.unwrap();
                let normals = [unit(sub(e.a, c)), unit(sub(e.b, c)), vertical];
                shell.spherical_corner([c[0], c[1], z], normals, rim);
            } else {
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
    }
    // The innermost offset must still be a single, simple positive loop.
    Solid::new(vec![kernel::Layer {
        lo,
        hi,
        loops: vec![caps.clone()],
    }])
    .map_err(|e| format!("Rim offset collides with another wall: {e}"))?;
    for (z, side) in [(layer.lo, -1.), (layer.hi, 1.)] {
        shell.plane(
            caps.iter().map(|&e| rail(e, z)).collect(),
            mul(BASIS[2], side),
        )
    }
    Ok(shell)
}
