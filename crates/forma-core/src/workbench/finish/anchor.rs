//! Metric coordinates on authored supports, independent of tessellation.
use super::{Layer, Target};
use crate::workbench::{
    add, cross, mul, norm, rotate, spline, unit, Design, Kind, Mate, Node, P, R,
};
use serde_json::{json, Value};
use std::f64::consts::TAU;

type Uv = [f64; 2];

fn check_uv(q: Uv) -> R<()> {
    if !q.iter().all(|x| (0.0..=1.0).contains(x)) {
        return Err("Finish coordinates must be normalized UV".into());
    }
    Ok(())
}

// A half-open chart avoids an artificial jump at the authored 0/1 seam.
fn offset(x: f64, periodic: bool) -> f64 {
    if periodic {
        (x + 0.5).rem_euclid(1.) - 0.5
    } else {
        x
    }
}

fn regular([_, u, v]: [P; 3]) -> R<()> {
    if norm(u) < 1e-10 || norm(v) < 1e-10 || norm(cross(unit(u), unit(v))) < 1e-8 {
        return Err("Unresolved finish at singular tangent frame".into());
    }
    Ok(())
}

// Five-point Gauss-Legendre quadrature, split at every knot and periodic seam.
// Refine locally for rational weights. Never accept a failed convergence check.
fn arc(speed: &impl Fn(f64) -> f64, a: f64, b: f64, depth: u8) -> R<f64> {
    let integral = |l: f64, r: f64| {
        let m = (l + r) * 0.5;
        let h = (r - l) * 0.5;
        let pair = |x: f64| speed(m - h * x) + speed(m + h * x);
        h * (0.5688888888888889 * speed(m)
            + 0.4786286704993665 * pair(0.5384693101056831)
            + 0.2369268850561891 * pair(0.906179845938664))
    };
    let mid = (a + b) * 0.5;
    let fine = integral(a, mid) + integral(mid, b);
    if (fine - integral(a, b)).abs() < 1e-7 {
        return Ok(fine);
    }
    if depth >= 7 {
        return Err("Finish arc length did not converge".into());
    }
    Ok(arc(speed, a, mid, depth + 1)? + arc(speed, mid, b, depth + 1)?)
}

fn length(p: &spline::Patch, axis: usize, start: Uv, end: f64, periodic: bool) -> R<f64> {
    let a = start[axis];
    let delta = offset(end - a, periodic);
    if delta == 0. {
        return Ok(0.);
    }
    let b = a + delta;
    let knots = if axis == 0 { &p.u.knots } else { &p.v.knots };
    let mut split = vec![a, b];
    for &k in knots.iter().filter(|&&k| (0.0..=1.).contains(&k)) {
        for t in [k - 1., k, k + 1.] {
            if a.min(b) < t && t < a.max(b) {
                split.push(t)
            }
        }
    }
    split.sort_by(f64::total_cmp);
    split.dedup();
    let speed = |t: f64| {
        let mut q = start;
        q[axis] = if periodic { t.rem_euclid(1.) } else { t };
        norm(p.jet(q[0], q[1])[axis + 1])
    };
    let mut total = 0.;
    for w in split.windows(2) {
        total += arc(&speed, w[0], w[1], 0)?
    }
    Ok(total * delta.signum())
}

pub(super) struct Frame {
    pub(super) point: P,
    pub(super) u: P,
    pub(super) normal: P,
    pub(super) mm: Uv,
}

pub(super) fn frame(nodes: &[Node], node: &Node, layer: &Layer, q: Uv) -> R<Frame> {
    check_uv(q)?;
    let a = layer.origin_uv.unwrap_or([0.5, 0.5]);
    check_uv(a)?;
    if nodes
        .iter()
        .any(|n| matches!(n.feature, Kind::Assembly { .. }))
        && !matches!(node.feature, Kind::Surface { .. })
    {
        return Err("Unresolved finish on a solver-placed solid".into());
    }
    if !matches!(node.pose.mate, Mate::Free) || node.pose.parent != 0 {
        return Err("Unresolved finish on a mated feature".into());
    }
    let [s, t] = q;
    let [ds, dt] = [s - a[0], t - a[1]];
    match &node.feature {
        Kind::Surface { surface } if layer.target == Target::Sheet => {
            if surface.cut(a) {
                return Err("Unresolved finish origin inside trim".into());
            }
            if surface.cut(q) {
                return Err("Finish sample clipped by trim".into());
            }
            let patch = surface.patch()?;
            regular(patch.jet(a[0], a[1]))?;
            let jet = patch.jet(s, t);
            regular(jet)?;
            let [point, u, v] = jet;
            Ok(Frame {
                point,
                u: unit(u),
                normal: unit(cross(u, v)),
                mm: [
                    length(&patch, 0, a, s, surface.u.periodic)?,
                    length(&patch, 1, [s, a[1]], t, surface.v.periodic)?,
                ],
            })
        }
        Kind::Extrude { profile, height } => {
            let sketch = nodes
                .iter()
                .find(|n| n.id == *profile)
                .ok_or("Deleted finish profile")?;
            let relief = |t: f64, length: f64| -> R<f64> {
                if let Some(Node {
                    feature: Kind::Detail { pattern, .. },
                    ..
                }) = super::successor(nodes, node.id)?
                {
                    pattern.displacement(t, length)
                } else {
                    Ok(0.)
                }
            };
            if layer.target == Target::Cylinder {
                let Kind::Circle { x, y, radius } = sketch.feature else {
                    return Err("Unresolved cylindrical support".into());
                };
                let (sn, cs) = (TAU * s).sin_cos();
                let outer = radius + relief(t * height, *height)?;
                return Ok(Frame {
                    point: [x + outer * cs, y + outer * sn, height * t],
                    u: [-sn, cs, 0.],
                    normal: [cs, sn, 0.],
                    mm: [TAU * radius * offset(ds, true), height * dt],
                });
            }
            let z = match layer.target {
                Target::StartCap => 0.,
                Target::EndCap => *height,
                _ => return Err("Ambiguous finish support: select one face".into()),
            };
            let (x, y, w, h) = match sketch.feature {
                Kind::Rectangle {
                    x,
                    y,
                    width,
                    height,
                } => (x, y, width, height),
                Kind::Circle { x, y, radius } => {
                    if [q, a]
                        .iter()
                        .any(|[i, j]| (i - 0.5).hypot(j - 0.5) > 0.5 + 1e-12)
                    {
                        return Err("Finish outside cap".into());
                    }
                    (x, y, 2. * radius, 2. * radius)
                }
                _ => return Err("Unsupported finish cap profile".into()),
            };
            let sign = if z == 0. { -1. } else { 1. };
            let z = if z > 0. && matches!(sketch.feature, Kind::Rectangle { .. }) {
                z + relief(s * w, w)?
            } else {
                z
            };
            Ok(Frame {
                point: [x + w * (s - 0.5), y + h * (t - 0.5), z],
                u: [1., 0., 0.],
                normal: [0., 0., sign],
                mm: [ds * w, dt * h * sign],
            })
        }
        _ => Err("Unresolved finish support".into()),
    }
}

pub(super) fn validate(nodes: &[Node], node: &Node, layer: &Layer) -> R<()> {
    frame(nodes, node, layer, layer.origin_uv.unwrap_or([0.5, 0.5])).map(|_| ())
}

impl Design {
    /// Sample a named layer on its local face, returning millimetres and a world-space frame.
    pub fn finish_sample(&self, owner: u32, id: &str, u: f64, v: f64) -> R<String> {
        let node = self
            .nodes
            .iter()
            .find(|n| n.id == owner)
            .ok_or("Deleted finish owner")?;
        let layer = node
            .finish
            .as_ref()
            .and_then(|r| r.layers.iter().find(|l| l.id == id))
            .ok_or("Unknown finish layer")?;
        let f = frame(&self.nodes, node, layer, [u, v])?;
        let (sn, cs) = layer.angle_deg.to_radians().sin_cos();
        let tangent = add(mul(f.u, cs), mul(cross(f.normal, f.u), sn));
        let distance = cs * f.mm[0] + sn * f.mm[1];
        let turns = distance / layer.pitch_mm + self.finish_phase(owner, id)?;
        let pose = node.pose;
        let point = add(rotate(f.point, pose), [pose.x, pose.y, pose.z]);
        let result: Value = json!({"point_mm":point,"normal":rotate(f.normal,pose),"tangent":rotate(tangent,pose),"offset_mm":f.mm,"distance_mm":distance,"turns":turns,"phase":turns.rem_euclid(1.)});
        Ok(result.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const PLATE: &str = include_str!("../../../../../fixtures/surface-recipes/plate.json");
    const BRUSH: &str = include_str!("../../../../../fixtures/surface-recipes/brush.json");
    fn sample(d: &Design, id: u32, u: f64, v: f64) -> Value {
        serde_json::from_str(&d.finish_sample(id, "grain", u, v).unwrap()).unwrap()
    }
    fn near(x: f64, y: f64) {
        assert!((x - y).abs() < 1e-6, "{x} vs {y}")
    }
    fn load(j: &Value) -> Design {
        let mut d = Design::default();
        d.edit(0, &j.to_string(), false).unwrap();
        d
    }
    #[test]
    fn plane_rotation_cylinder_edit_and_seam() {
        let mut j: Value = serde_json::from_str(BRUSH).unwrap();
        j["nodes"][1]["finish"]["layers"][0]["angle_deg"] = json!(0);
        j["nodes"][1]["pose"] = json!({"yaw":90});
        let d = load(&j);
        let p = sample(&d, 2, 0.525, 0.5);
        near(p["distance_mm"].as_f64().unwrap(), 2.);
        near(p["point_mm"][1].as_f64().unwrap(), 2.);
        near(p["tangent"][1].as_f64().unwrap(), 1.);
        j["nodes"][0]["feature"] = json!({"kind":"circle","radius":16,"x":0,"y":0});
        for l in j["nodes"][1]["finish"]["layers"].as_array_mut().unwrap() {
            l["target"] = json!("cylinder");
            l["origin_uv"] = json!([0., 0.5]);
        }
        let mut d = load(&j);
        for r in [16., 18.] {
            if r == 18. {
                d.edit(
                    1,
                    r#"{"op":"set","id":1,"field":"/feature/radius","value":18}"#,
                    false,
                )
                .unwrap();
            }
            let u = 1. / (TAU * r);
            let dist = |u| sample(&d, 2, u, 0.5)["distance_mm"].as_f64().unwrap();
            near(dist(u) - dist(1. - u), 2.);
            near(dist(1.), dist(0.));
        }
    }

    #[test]
    fn plate_tracks_arc_and_moved_trim() {
        let mut d = Design::default();
        d.edit(0, PLATE, false).unwrap();
        let dist = |d: &Design| sample(d, 1, 1., 0.5)["distance_mm"].as_f64().unwrap();
        near(dist(&d), 120. * TAU / 12.);
        assert!(d.finish_sample(1, "grain", 0.65, 0.5).is_err());
        d.edit(1,r#"{"op":"trim","id":1,"loop_id":7,"points":[[0.75,0.44],[0.85,0.44],[0.85,0.56],[0.75,0.56]]}"#,false).unwrap();
        d.edit(
            2,
            r#"{"op":"set","id":1,"field":"/feature/surface/tolerance_mm","value":0.05}"#,
            false,
        )
        .unwrap();
        assert!(d.finish_sample(1, "grain", 0.65, 0.5).is_ok());
        assert!(d.finish_sample(1, "grain", 0.8, 0.5).is_err());
        near(dist(&d), 120. * TAU / 12.);
        let bad = r#"{"op":"trim","id":1,"loop_id":7,"points":[[0.4,0.4],[0.6,0.4],[0.6,0.6],[0.4,0.6]]}"#;
        assert!(d.edit(3, bad, false).unwrap_err().contains("origin"));
        let mut j: Value = serde_json::from_str(PLATE).unwrap();
        for row in j["nodes"][0]["feature"]["surface"]["net"]
            .as_array_mut()
            .unwrap()
        {
            for pole in row.as_array_mut().unwrap() {
                for i in 0..2 {
                    pole[i] = json!(pole[i].as_f64().unwrap() * 1.25)
                }
            }
        }
        d.edit(3, &j.to_string(), false).unwrap();
        near(dist(&d), 150. * TAU / 12.);
        d.edit(4, r#"{"op":"delete","id":1}"#, false).unwrap();
        assert!(d
            .finish_sample(1, "grain", 0.5, 0.5)
            .unwrap_err()
            .contains("Deleted"));
    }
    #[test]
    fn periodic_sheet_and_invalid_attachments() {
        let mut sleeve: Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/surface177/sleeve.json"
        ))
        .unwrap();
        let plate: Value = serde_json::from_str(PLATE).unwrap();
        sleeve["nodes"][0]["finish"] = plate["nodes"][0]["finish"].clone();
        sleeve["nodes"][0]["finish"]["layers"][0]["origin_uv"] = json!([0., 0.1]);
        let d = load(&json!({"op":"load","nodes":sleeve["nodes"]}));
        assert_eq!(
            sample(&d, 1, 0., 0.1)["phase"],
            sample(&d, 1, 1., 0.1)["phase"]
        );
        assert!(d.finish_sample(1, "grain", 1., 0.5).is_err());
        assert!(d.finish_sample(1, "grain", f64::NAN, 0.5).is_err());
        assert!(regular([[0.; 3], [1., 0., 0.], [2., 0., 0.]]).is_err());
        let mut d = Design::default();
        d.edit(0, BRUSH, false).unwrap();
        let split = r#"{"op":"add","node":{"id":3,"feature":{"kind":"opening","body":2,"x":0,"y":0,"width":4,"height":4}}}"#;
        assert!(d
            .edit(1, split, false)
            .unwrap_err()
            .contains("Unresolved finish"));
        assert!(d.finish_sample(2, "grain", 0.5, 0.5).is_ok());
    }
}
