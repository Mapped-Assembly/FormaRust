//! Unit-density volume moments of imported solids, independent of display tessellation.
use super::*;
use crate::workbench::spline::{intersection::composite, Patch};

const PAIRS: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (0, 1), (0, 2), (1, 2)];
const INVALID: &str = "Invalid STEP volume moments";

#[derive(Default)]
struct Moments {
    volume: f64,
    first: P,
    second: [f64; 6],
}

impl Moments {
    // A vertical column averaged over its height. For a sectional boundary
    // also integrate the radial coordinate r from 0 to 1 with density 2r.
    fn column(&mut self, volume: f64, [x, y, z]: P, height: f64, fan: bool) {
        let (mean, square) = if fan { (2. / 3., 0.5) } else { (1., 1.) };
        self.volume += volume;
        self.first = add(self.first, mul([mean * x, mean * y, z], volume));
        let products = [
            square * x * x,
            square * y * y,
            z * z + height * height / 12.,
            square * x * y,
            mean * x * z,
            mean * y * z,
        ];
        for (total, value) in self.second.iter_mut().zip(products) {
            *total += volume * value;
        }
    }

    fn agrees(&self, other: &Self) -> bool {
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.);
        close(self.volume, other.volume)
            && self
                .first
                .iter()
                .zip(other.first)
                .all(|(&a, b)| close(a, b))
            && self
                .second
                .iter()
                .zip(other.second)
                .all(|(&a, b)| close(a, b))
    }

    fn placed(self, origin: P, node: &Node) -> R<Value> {
        let v = self.volume;
        if !v.is_finite() || v <= 0. {
            return Err(INVALID.into());
        }
        let mean = mul(self.first, 1. / v);
        let pose = node.pose;
        let centroid = add([pose.x, pose.y, pose.z], rotate(add(origin, mean), pose));
        // Center before applying the occurrence rotation. Large world
        // translations must not enter the parallel-axis subtraction.
        let mut central = [[0.; 3]; 3];
        for ((i, j), moment) in PAIRS.into_iter().zip(self.second) {
            central[i][j] = moment - v * mean[i] * mean[j];
            central[j][i] = central[i][j];
        }
        let [a, b, c] = central;
        if a[0] <= 0. || cross(a, b)[2] <= 0. || dot(a, cross(b, c)) <= 0. {
            return Err(INVALID.into());
        }
        let axes = BASIS.map(|p| rotate(p, pose));
        let rows = BASIS.map(|p| axes.map(|axis| dot(axis, p)));
        let [xx, yy, zz, xy, xz, yz] = PAIRS.map(|(i, j)| dot(rows[i], map(central, rows[j])));
        let inertia = [yy + zz, xx + zz, xx + yy, -xy, -xz, -yz];
        if !centroid.iter().chain(&inertia).all(|q| q.is_finite()) {
            return Err(INVALID.into());
        }
        Ok(json!({"id":node.id,"volume_mm3":v,"centroid_mm":centroid,"inertia_mm5":inertia}))
    }
}

fn sectional(layers: &[Layer]) -> R<(Moments, P)> {
    let mut out = Moments::default();
    let origin = layers[0].loops[0][0].a;
    let origin = [origin[0], origin[1], layers[0].lo];
    let mut expected = 0.;
    for layer in layers {
        let h = layer.hi - layer.lo;
        let z = layer.lo - origin[2] + h * 0.5;
        for wire in &layer.loops {
            expected += area(wire) * h;
            for edge in wire {
                // Signed boundary fans subtract internal loops automatically.
                let sweep = edge.sweep();
                for (t, w) in composite(if edge.center.is_some() { 4 } else { 1 }) {
                    let point = edge.at(t);
                    let tangent = match edge.center {
                        Some(c) => mul(left(sub(point, c)), sweep),
                        None => sub(edge.b, edge.a),
                    };
                    let p = sub(point, origin);
                    out.column(0.5 * w * h * cross(p, tangent)[2], [p[0], p[1], z], h, true);
                }
            }
        }
    }
    if (out.volume - expected).abs() > 1e-7 * expected.max(1.) {
        return Err("STEP integrated and sectional volumes disagree".into());
    }
    Ok((out, origin))
}

fn roof(patch: &Patch, budget: &mut usize) -> R<(Moments, P)> {
    let [x, y, _, _] = patch.net[0][0];
    let mut previous = Moments::default();
    // Integrate the actual rational surface and projected Jacobian on
    // each nonempty knot rectangle. Refine until all ten moments agree.
    for n in [1, 2, 4, 8, 16] {
        let mut out = Moments::default();
        let rule: Vec<_> = composite(n).collect();
        for u in patch.u.knots.windows(2).filter(|w| w[1] > w[0]) {
            for v in patch.v.knots.windows(2).filter(|w| w[1] > w[0]) {
                *budget = budget
                    .checked_sub(rule.len() * rule.len())
                    .ok_or("STEP spline integration limit")?;
                let (du, dv) = (u[1] - u[0], v[1] - v[0]);
                for &(a, wa) in &rule {
                    for &(b, wb) in &rule {
                        let [[px, py, h], tu, tv] = patch.jet(u[0] + a * du, v[0] + b * dv);
                        let jac = cross(tu, tv)[2];
                        if jac <= 0. {
                            return Err("Folded STEP roof projection".into());
                        }
                        out.column(
                            wa * wb * du * dv * jac * h,
                            [px - x, py - y, h * 0.5],
                            h,
                            false,
                        );
                    }
                }
            }
        }
        if n > 1 && out.agrees(&previous) {
            return Ok((out, [x, y, 0.]));
        }
        previous = out;
    }
    Err("STEP roof moments did not converge".into())
}

pub(super) fn report(nodes: &[Node]) -> R<Value> {
    let mut budget = 1_000_000;
    let mut solids = Vec::with_capacity(nodes.len());
    for node in nodes {
        let (moments, origin) = match &node.feature {
            Kind::Imported { layers } => sectional(layers)?,
            Kind::Nurbs { patch } => roof(patch, &mut budget)?,
            _ => return Err(INVALID.into()),
        };
        solids.push(moments.placed(origin, node)?);
    }
    Ok(
        json!({"frame":"world","inertia_about":"centroid","components":["xx","yy","zz","xy","xz","yz"],"solids":solids}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn imported(text: &str) -> Vec<Node> {
        let doc: Value = serde_json::from_str(&Design::import_step(text).unwrap()).unwrap();
        serde_json::from_value(doc["nodes"].clone()).unwrap()
    }

    #[test]
    fn step_moments_ignore_world_translation() {
        let mut nodes = imported(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/step179/nested-blocks.step"
        )));
        let before = report(&nodes).unwrap();
        for node in &mut nodes {
            node.pose.x += 900_000.;
            node.pose.y -= 700_000.;
        }
        let after = report(&nodes).unwrap();
        for i in 0..nodes.len() {
            let a = &before["solids"][i];
            let b = &after["solids"][i];
            assert_eq!(a["inertia_mm5"], b["inertia_mm5"]);
            assert!(
                (b["centroid_mm"][0].as_f64().unwrap()
                    - a["centroid_mm"][0].as_f64().unwrap()
                    - 900_000.)
                    .abs()
                    < 1e-8
            );
        }
    }

    #[test]
    fn step_moments_rational_parameterization_and_limits() {
        let mut nodes = imported(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/step179/roof.step"
        )));
        let Kind::Nurbs { patch } = &mut nodes[0].feature else {
            panic!("expected a spline roof")
        };
        // Flat 20 x 12 x 5 roof with a nonuniform rational parameterization.
        patch.net[1][1] = [10., 6., 5., 2.];
        assert!(roof(patch, &mut 63).is_err());
        let (raw, _) = roof(patch, &mut 1_000_000).unwrap();
        assert!((raw.volume - 1200.).abs() < 1e-6);
        let doc = report(&nodes).unwrap();
        let solid = &doc["solids"][0];
        for (i, want) in [16900., 42500., 54400., 0., 0., 0.].iter().enumerate() {
            assert!((solid["inertia_mm5"][i].as_f64().unwrap() - want).abs() < 1e-6);
        }
        assert!(Moments::default().placed([0.; 3], &nodes[0]).is_err());
    }

    #[test]
    fn step_moments_match_independent_references() {
        let expected: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/step179/moments.json"
        )))
        .unwrap();
        for (name, reference) in expected.as_object().unwrap() {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/step179")
                .join(name);
            let doc: Value = serde_json::from_str(
                &Design::import_step(&std::fs::read_to_string(path).unwrap()).unwrap(),
            )
            .unwrap();
            let mut solids = doc["step_properties"]["solids"].as_array().unwrap().clone();
            solids.sort_by(|a, b| {
                a["centroid_mm"][0]
                    .as_f64()
                    .unwrap()
                    .total_cmp(&b["centroid_mm"][0].as_f64().unwrap())
            });
            assert_eq!(solids.len(), reference.as_array().unwrap().len());
            for (got, want) in solids.iter().zip(reference.as_array().unwrap()) {
                let value = |v: &Value| v.as_f64().unwrap();
                assert!(
                    (value(&got["volume_mm3"]) - value(&want["volume_mm3"])).abs() < 1e-6,
                    "{name}: {got}"
                );
                for (field, count) in [("centroid_mm", 3), ("inertia_mm5", 6)] {
                    for i in 0..count {
                        let target = value(&want[field][i]);
                        let tolerance = if count == 6 {
                            1e-6 + 1e-8 * target.abs()
                        } else {
                            1e-6
                        };
                        assert!(
                            (value(&got[field][i]) - target).abs() < tolerance,
                            "{name} {field} {i}: {got} vs {want}"
                        );
                    }
                }
            }
        }
    }
}
