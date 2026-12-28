//! Compile a verified occurrence tree into self-contained SI MuJoCo XML.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    document: Document,
    #[serde(deserialize_with = "distinct")]
    parts: Map<Part>,
    #[serde(deserialize_with = "distinct")]
    drives: Map<Drive>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    step: String,
    sha256: String,
    density_kg_m3: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Drive {
    kp: f64,
    kv: f64,
    effort_limit: f64,
    target: f64,
}

fn numbers(values: &[f64]) -> String {
    values
        .iter()
        .map(f64::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}
fn metres(p: P) -> String {
    numbers(&mul(p, 0.001))
}

// The hull of a straight extrusion is the extrusion of its planar hull.
fn hull(mut points: Vec<P>) -> Vec<P> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut result = vec![];
    for _ in 0..2 {
        let start = result.len();
        for &p in &points {
            while result.len() >= start + 2 {
                let n = result.len();
                let a = result[n - 2];
                if cross(sub(result[n - 1], a), sub(p, a))[2] > 0. {
                    break;
                }
                result.pop();
            }
            result.push(p);
        }
        result.pop();
        points.reverse();
    }
    result
}

struct Stock {
    faces: Mesh,
    properties: Value,
    vertices: String,
    inertial: String,
}
fn stock(part: &Part) -> R<Stock> {
    if format!("{:x}", Sha256::digest(part.step.as_bytes())) != part.sha256 {
        return Err("STEP digest mismatch".into());
    }
    let density = part.density_kg_m3;
    if !(0.01..=100000.).contains(&density) {
        return Err("Invalid density".into());
    }
    let (nodes, report) = inspection::read(&part.step)?;
    let [node] = nodes.as_slice() else {
        return Err("Expected one STEP solid per occurrence".into());
    };
    let Kind::Imported { layers } = &node.feature else {
        return Err("Expected sectional stock".into());
    };
    let [layer] = layers.as_slice() else {
        return Err("Expected a single extrusion layer".into());
    };
    let points: Vec<_> = layer.loops.iter().flatten().map(|e| e.a).collect();
    if points.len() > 128 || layer.loops.iter().flatten().any(|e| e.center.is_some()) {
        return Err("Expected a straight prism with at most 128 corners".into());
    }
    let ring = hull(points);
    if ring.len() < 3 {
        return Err("Degenerate collision hull".into());
    }
    let pose = node.pose;
    let plane = |z| {
        ring.iter()
            .map(|p| add([pose.x, pose.y, pose.z], rotate([p[0], p[1], z], pose)))
            .collect::<Vec<_>>()
    };
    let bottom = plane(layer.lo);
    let top = plane(layer.hi);
    let mut faces = vec![bottom.iter().rev().copied().collect(), top.clone()];
    for i in 0..ring.len() {
        let j = (i + 1) % ring.len();
        faces.push(vec![bottom[i], bottom[j], top[j], top[i]]);
    }
    let solid = &report["solids"][0];
    let vol = solid["volume_mm3"].as_f64().ok_or("Missing volume")?;
    let area: f64 = ring[1..]
        .windows(2)
        .map(|pair| cross(sub(pair[0], ring[0]), sub(pair[1], ring[0]))[2] * 0.5)
        .sum();
    let hull_mm3 = area * (layer.hi - layer.lo);
    if hull_mm3 > vol * 1.001 + 1e-6 {
        return Err(format!(
            "Concave collision: hull {hull_mm3} vs solid {vol} mm3"
        ));
    }
    if layer.loops.len() != 1 || (hull_mm3 - vol).abs() > 1e-6_f64.max(vol * 1e-9) {
        return Err("Collision requires convex stock".into());
    }
    let centre: P =
        serde_json::from_value(solid["centroid_mm"].clone()).map_err(|e| e.to_string())?;
    let inertia: [f64; 6] =
        serde_json::from_value(solid["inertia_mm5"].clone()).map_err(|e| e.to_string())?;
    let tensor = inertia.map(|x| x * density * 1e-15);
    let mass = vol * density * 1e-9;
    let inertial = format!(
        r#"<inertial pos="{}" mass="{mass}" fullinertia="{}"/>"#,
        metres(centre),
        numbers(&tensor)
    );
    let vertices = bottom
        .into_iter()
        .chain(top)
        .map(metres)
        .collect::<Vec<_>>()
        .join(" ");
    Ok(Stock {
        faces,
        vertices,
        inertial,
        properties: json!({"volume_mm3":vol,"hull_mm3":hull_mm3,"centroid_mm":centre,
        "inertia_kg_m2":tensor,"mass_kg":mass,"step_sha256":part.sha256}),
    })
}

/// Derive the complete machine from the immutable source. Never embed caller XML.
pub fn compile_machine(input: &str) -> R<Value> {
    let Input {
        document,
        parts,
        drives,
    } = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let m = &document.mechanical;
    let tree = &m.assembly_snapshot.assembly;
    if m.format != "opencad-identity"
        || m.assembly_snapshot.version != 1
        || !document.mates.is_empty()
        || tree
            .root_ids
            .iter()
            .any(|id| !document.grounded.contains(id))
    {
        return Err("Expected grounded v1 joint trees without closure mates".into());
    }
    let index = tree.index()?;
    let links = m.bindings(&index)?;
    if m.joint_components.as_ref().is_some_and(|v| *v != links) {
        return Err("Stale joint map".into());
    }
    let movable = m
        .kinematic_joints
        .iter()
        .filter(|j| j.r#type != "fixed")
        .count();
    if movable == 0
        || movable != m.axis_joints.len()
        || !m.axis_joints.keys().eq(drives.keys())
        || !index.owners.keys().eq(parts.keys())
    {
        return Err("Require exactly one drive per movable joint and STEP per occurrence".into());
    }
    let mut assets = String::new();
    let mut bodies = String::new();
    let mut motors = String::new();
    let mut metadata = Vec::new();
    let mut controls = vec![];
    let mut placed: Vec<(String, Mesh)> = vec![];
    let mut pairs = Vec::new();
    let mut parents: Vec<&String> = vec![];
    for key in &index.order {
        while parents.last().copied() != index.parent.get(key) {
            parents.pop().ok_or("Invalid tree traversal")?;
            bodies.push_str("</body>");
        }
        parents.push(key);
        let component = &tree.components[key];
        let [occurrence] = component.geometry_refs.as_slice() else {
            return Err("Require one occurrence per body".into());
        };
        let mut part = stock(&parts[occurrence])?;
        let id = index.ids[key];
        let f = index.rest[key];
        for p in part.faces.iter_mut().flatten() {
            *p = add(f.p, map(f.r, *p));
            if !valid(*p) {
                return Err("Placed solid outside range".into());
            }
        }
        for (other, mesh) in &placed {
            let mut common = 0.;
            if overlap(bounds(mesh), bounds(&part.faces)) {
                let mut intersection = boolean(mesh, &part.faces, Mode::Intersect)?;
                let origin = part.faces[0][0];
                for p in intersection.iter_mut().flatten() {
                    *p = sub(*p, origin);
                }
                common = volume(&intersection).abs();
                if !common.is_finite() || common > 1e-6 {
                    return Err(format!(
                        "Initial interference {other} / {occurrence}: {common} mm3"
                    ));
                }
            }
            pairs.push(json!({"a":other,"b":occurrence,"common_mm3":common}));
        }
        placed.push((occurrence.clone(), part.faces));
        let t = &component.transform;
        let [x, y, z, w] = t.rotation_quaternion_xyzw;
        assets.push_str(&format!(
            r#"<mesh name="s{id}" vertex="{}"/>"#,
            part.vertices
        ));
        bodies.push_str(&format!(r#"<body name="b{id}" pos="{}" quat="{w} {x} {y} {z}">{}<geom solref="0.001 1" type="mesh" mesh="s{id}"/>"#,metres(t.translation_mm),part.inertial));
        metadata.push(json!({"component":key,"occurrence":occurrence,"stock":part.properties}));
        if let Some(j) = m
            .kinematic_joints
            .iter()
            .find(|j| j.child_shape_id == *occurrence && j.r#type != "fixed")
        {
            let (aid, _) = m
                .axis_joints
                .iter()
                .find(|(_, v)| **v == j.id)
                .ok_or("Missing drive")?;
            let d = &drives[aid];
            let (lo, hi) = (j.lower_limit, j.upper_limit);
            if lo >= hi
                || lo > 0.
                || hi < 0.
                || !(lo..=hi).contains(&d.target)
                || d.kp <= 0.
                || d.kv < 0.
                || d.effort_limit <= 0.
                || d.kp.max(d.kv).max(d.effort_limit) > 1e9
            {
                return Err("Invalid drive or neutral range".into());
            }
            let (kind, scale) = if j.r#type == "revolute" {
                ("hinge", 1.)
            } else {
                ("slide", 0.001)
            };
            let local = t.place(Frame {
                p: [0.; 3],
                r: BASIS,
            })?;
            let inverse = |v| local.r.map(|e| dot(e, v));
            let axis = inverse(unit(j.axis));
            let pivot = inverse(sub(j.origin_mm, local.p));
            let range = numbers(&[lo * scale, hi * scale]);
            bodies.push_str(&format!(r#"<joint name="j{id}" type="{kind}" pos="{}" axis="{}" limited="true" range="{range}"/>"#,metres(pivot),numbers(&axis)));
            motors.push_str(&format!(r#"<position joint="j{id}" kp="{}" kv="{}" ctrlrange="{range}" forcerange="-{} {}"/>"#,d.kp,d.kv,d.effort_limit,d.effort_limit));
            controls.push(
                json!({"axis_id":aid,"joint_id":j.id,"axis_child":axis,"pivot_child_mm":pivot,
                "unit":j.unit,"target_si":d.target*scale,"range_si":[lo*scale,hi*scale]}),
            );
        }
    }
    bodies.push_str(&"</body>".repeat(parents.len()));
    let targets = drives.iter().map(|(k, v)| (k.clone(), v.target)).collect();
    let target_pose = document.solve(&index, &targets)?;
    let xml = format!(
        r#"<mujoco><compiler angle="radian" inertiafromgeom="false"/><option gravity="0 0 0" timestep="0.0001" integrator="implicitfast"><flag filterparent="disable"/></option><asset>{assets}</asset><worldbody>{bodies}</worldbody><actuator>{motors}</actuator></mujoco>"#
    );
    Ok(
        json!({"model_xml":xml,"bodies":metadata,"controls":controls,"neutral_pairs":pairs,"unobstructed_target":target_pose}),
    )
}
