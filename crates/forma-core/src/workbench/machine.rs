//! Convert accepted components to editable features and regenerate a complete
//! machine package from the solved document. Never reuse pre-edit motion bytes.
use super::*;
use crate::guided::{
    cad::{
        constraints::{material, Axis, Motion},
        step,
    },
    studio::{compile_bundle, digest},
};
use std::fmt::Write;

fn number(x: &Value) -> R<f64> {
    x.as_f64()
        .ok_or_else(|| "Missing component dimension".into())
}
fn decode<T: serde::de::DeserializeOwned>(v: &Value) -> R<T> {
    serde_json::from_value(v.clone()).map_err(|e| e.to_string())
}
fn motion_type(motion: &str) -> R<Motion> {
    match motion {
        "inspection" => Ok(Motion::Inspection),
        "linear" => Ok(Motion::Linear),
        "index" => Ok(Motion::Index),
        "xy" => Ok(Motion::Xy),
        "xyc" => Ok(Motion::Xyc),
        _ => Err("Use a linear, index, XY, XYC or inspection assembly".into()),
    }
}
impl Design {
    /// Import the accepted top-mounted, planar stage subset. Verify reconstructed
    /// stock, cut volumes and placements before handing the features to the UI.
    pub fn guided_document(cad: &str) -> R<String> {
        let report: Value = serde_json::from_str(cad).map_err(|e| e.to_string())?;
        let motion = report["motion"].as_str().unwrap_or("inspection");
        motion_type(motion)?;
        let rows = report["features_and_mates"]
            .as_array()
            .ok_or("Expected a CAD audit")?;
        if rows.is_empty() || rows.len() > 32 {
            return Err("Select a completed guided assembly".into());
        }
        let mut nodes = vec![];
        let mut ids = BTreeMap::new();
        let mut expected = vec![];
        let mut origin = [0.; 3];
        for (i, row) in rows.iter().enumerate() {
            let part = &row["component"];
            let name: String = decode(&part["id"])?;
            let alloy: String = decode(&part["material"])?;
            material(&alloy)?;
            let dims: P = decode(&part["dimensions_mm"])?;
            let [width, height, thickness] = dims;
            if !row["profile"].is_null() || decode::<[P; 3]>(&row["pose"]["axes"])? != BASIS {
                return Err("This import requires unturned rectangular stock. Profiled and turned models keep their original simulator.".into());
            }
            let position = add(decode(&row["pose"]["origin_mm"])?, mul(dims, 0.5));
            let supports: Vec<String> = decode(&part["supports"])?;
            let mut pose = Pose::default();
            if i == 0 {
                origin = [position[0], position[1], position[2] - thickness / 2.]
            } else {
                let [parent] = supports.as_slice() else {
                    return Err("Choose one support per component".into());
                };
                let mate = &row["mates"][parent];
                if mate["parent_face"] != "top" || mate["child_face"] != "bottom" {
                    return Err("Use bottom-to-top face mates".into());
                }
                pose.parent = *ids.get(parent).ok_or("Missing support")?;
                pose.mate = Mate::Stack;
                [pose.x, pose.y] = decode(&mate["offset_mm"])?;
            }
            let profile = nodes.len() as Id + 1;
            nodes.push(Node {
                step_assembly: None,
                finish: None,
                id: profile,
                name: format!("{name} sketch"),
                material: String::new(),
                pose: Pose::default(),
                feature: Kind::Rectangle {
                    x: 0.,
                    y: 0.,
                    width,
                    height,
                },
            });
            let mut body = profile + 1;
            nodes.push(Node {
                step_assembly: None,
                finish: None,
                id: body,
                name: name.clone(),
                material: alloy,
                pose,
                feature: Kind::Extrude {
                    profile,
                    height: thickness,
                },
            });
            for feature in row["features"].as_array().ok_or("Missing feature list")? {
                let [x, y] = decode(&feature["offset_mm"])?;
                let width = number(&feature["width_mm"])?;
                let height = number(&feature["height_mm"])?;
                let feature = match feature["kind"].as_str() {
                    Some("pocket") => Kind::Pocket {
                        body,
                        x,
                        y,
                        width,
                        height,
                        depth: number(&feature["depth_mm"])?,
                    },
                    Some("through") => Kind::Opening {
                        body,
                        x,
                        y,
                        width,
                        height,
                    },
                    _ => return Err("Unsupported guided cutter".into()),
                };
                body += 1;
                nodes.push(Node {
                    step_assembly: None,
                    finish: None,
                    id: body,
                    name: String::new(),
                    material: String::new(),
                    pose: Pose::default(),
                    feature,
                });
            }
            ids.insert(name, body);
            expected.push((sub(position, origin), number(&row["volume_mm3"])?));
        }
        check_reload(&nodes)?;
        let scene = build(&nodes)?;
        if scene.bodies.len() != expected.len() {
            return Err("Imported body count mismatch".into());
        }
        for (b, (p, v)) in scene.bodies.iter().zip(expected) {
            if norm(sub(centre(b.bounds), p)) > 1e-5 || (v - b.volume).abs() > 1e-7 * v {
                return Err("Imported shape or pose differs from the guided design".into());
            }
        }
        Ok(json!({"version":1,"motion":motion,"nodes":nodes}).to_string())
    }

    // Resolve the validated feature history in document order. Keep the
    // original assignments sparse so later stock edits still propagate.
    pub(super) fn stock_materials(&self) -> BTreeMap<Id, &str> {
        let mut materials = BTreeMap::new();
        for node in &self.nodes {
            let label = if node.material.is_empty() {
                node.stock_input().map_or("aluminum", |id| materials[&id])
            } else {
                node.material.as_str()
            };
            materials.insert(node.id, label);
        }
        materials
    }

    /// Regenerate the active revision and bind the design bytes to the machine.
    pub fn machine(&self, motion: &str) -> R<String> {
        let motion = motion_type(motion)?;
        let scene = build(&self.nodes)?;
        if !scene.paths.is_empty() || !scene.surfaces.is_empty() {
            return Err("Curves and surface sheets have no solid mass for simulation".into());
        }
        if scene.solver.is_some() && !matches!(motion, Motion::Inspection) {
            return Err("Use rigid inspection here, or Test joint travel in the assembly inspector for supported mechanisms.".into());
        }
        if !scene.clashes.is_empty() {
            return Err("Resolve interference before simulation".into());
        }
        if scene.bodies.is_empty() {
            return Err("Create at least one solid".into());
        }
        let document = json!({"version":1,"motion":motion,"nodes":self.nodes}).to_string();
        let materials = self.stock_materials();
        let mut meta = BTreeMap::new();
        let mut cuts = BTreeMap::<Id, Vec<Value>>::new();
        for n in &self.nodes {
            let input = n.stock_input();
            let (order, mut name) = input
                .and_then(|id| meta.get(&id).cloned())
                .unwrap_or_else(|| (n.id, format!("body_{}", n.id)));
            if !n.name.is_empty() {
                name.clone_from(&n.name)
            }
            meta.insert(n.id, (order, name));
            let mut features = input
                .and_then(|id| cuts.get(&id).cloned())
                .unwrap_or_default();
            if let Kind::Pocket {
                x,
                y,
                width,
                height,
                ..
            }
            | Kind::Opening {
                x,
                y,
                width,
                height,
                ..
            } = n.feature
            {
                let mut f =
                    json!({"kind":"through","offset_mm":[x,y],"width_mm":width,"height_mm":height});
                if let Kind::Pocket { depth, .. } = n.feature {
                    f["kind"] = json!("pocket");
                    f["depth_mm"] = json!(depth)
                }
                features.push(f);
            }
            cuts.insert(n.id, features);
        }
        let mut bodies = scene.bodies;
        bodies.sort_by_key(|b| meta[&b.id].0);
        let shapes: Vec<_> = bodies
            .iter()
            .map(|b| {
                (
                    b.id,
                    &b.mesh,
                    b.shape.as_ref(),
                    b.patch.as_ref(),
                    b.spatial.as_ref(),
                )
            })
            .collect();
        let bundle = step::mixed(&shapes)?;
        let mut files = BTreeMap::new();
        let mut hashes = vec![];
        let mut rows = vec![];
        for (i, b) in bodies.iter().enumerate() {
            let (_, name) = &meta[&b.id];
            let alloy = materials[&b.id];
            let solid = step::mixed(&shapes[i..=i])?;
            if solid.matches("MANIFOLD_SOLID_BREP(").count()
                + solid.matches("BREP_WITH_VOIDS(").count()
                != 1
            {
                return Err(format!("Body #{} contains disconnected shells", b.id));
            }
            hashes.push(digest(solid.as_bytes()));
            files.insert(format!("{i:03}-part-{}.step", b.id), solid);
            rows.push(json!({"node":b.id,"component":{"id":name,"material":alloy,"dimensions_mm":sub(b.bounds[1],b.bounds[0])},"features":cuts[&b.id],"volume_mm3":b.volume,"center_mm":centre(b.bounds)}));
        }
        let (xml, mut report) = physics(&bodies, &rows, motion)?;
        report["component_sha256"] = json!(hashes);
        report["assembly_sha256"] = json!(digest(bundle.as_bytes()));
        report["source_sha256"] = json!(digest(document.as_bytes()));
        report["features_and_mates"] = json!(rows);
        let (_, package) =
            compile_bundle(xml, report, bundle, motion).map_err(|e| e.to_string())?;
        files.extend(package);
        for b in &bodies {
            if self
                .nodes
                .iter()
                .any(|n| n.id == b.id && matches!(n.feature, Kind::Detail { .. }))
            {
                files.insert(format!("collision-{}.xml", b.id), detail::collision(b)?);
            }
        }
        files.insert("design.forma.json".to_string(), document);
        serde_json::to_string(&files).map_err(|e| e.to_string())
    }
}

// Integrate signed tetrahedra in coordinates relative to the bounding centre.
// A concave pocket is therefore subtracted even though MuJoCo builds a hull.
pub(super) struct Properties {
    pub(super) mass: f64,
    pub(super) com: P,
    pub(super) inertia: [f64; 6],
    pub(super) vertices: String,
    pub(super) faces: String,
}
fn properties(b: &Body, density: f64) -> R<Properties> {
    local_properties(b, density, centre(b.bounds), BASIS)
}
pub(super) fn local_properties(b: &Body, density: f64, mid: P, axes: [P; 3]) -> R<Properties> {
    let mut first = [0.; 3];
    let mut second = [0.; 6];
    let pairs = [(0, 0), (1, 1), (2, 2), (0, 1), (0, 2), (1, 2)];
    let mut vertices = String::new();
    let mut faces = String::new();
    let mut ids = BTreeMap::new();
    for polygon in &b.mesh {
        let points: Vec<_> = polygon
            .iter()
            .map(|p| axes.map(|u| dot(u, sub(*p, mid))))
            .collect();
        for i in 2..points.len() {
            let tri = [points[0], points[i - 1], points[i]];
            let [a, c, d] = tri;
            if norm(cross(sub(c, a), sub(d, a))) < 1e-10 {
                continue;
            }
            let volume = dot(a, cross(c, d)) / 6.;
            let sum = add(a, add(c, d));
            first = add(first, mul(sum, volume / 4.));
            for (k, (x, y)) in pairs.iter().copied().enumerate() {
                second[k] +=
                    volume * (sum[x] * sum[y] + tri.iter().map(|p| p[x] * p[y]).sum::<f64>()) / 20.;
            }
            for p in tri {
                let next = ids.len();
                let key = p.map(|v| (v * 1e7).round() as i64);
                let j = ids.entry(key).or_insert_with(|| {
                    write!(vertices, "{} ", xyz(mul(p, 0.001))).unwrap();
                    next
                });
                write!(faces, "{j} ").unwrap();
            }
        }
    }
    let com = mul(first, 1. / b.volume);
    for (k, (x, y)) in pairs.into_iter().enumerate() {
        second[k] = (second[k] - b.volume * com[x] * com[y]) * density * 1e-15
    }
    let [x, y, z, xy, xz, yz] = second;
    let inertia = [y + z, x + z, x + y, -xy, -xz, -yz];
    let mass = b.volume * density * 1e-9;
    if mass < 1e-8 || inertia[..3].iter().any(|v| !v.is_finite() || *v < 1e-12) {
        return Err("Body too small for stable dynamics".into());
    }
    Ok(Properties {
        mass,
        com,
        inertia,
        vertices,
        faces,
    })
}
fn xyz([x, y, z]: P) -> String {
    format!("{x} {y} {z}")
}
fn area(b: &Body, side: usize) -> f64 {
    b.mesh
        .iter()
        .filter(|p| p.iter().all(|v| (v[2] - b.bounds[side][2]).abs() < EPS))
        .map(|p| {
            p.windows(2)
                .map(|v| cross(sub(v[0], p[0]), sub(v[1], p[0]))[2])
                .sum::<f64>()
                .abs()
                / 2.
        })
        .sum()
}

// Serial stages use the same joint ordering, gains and task planner as Studio.
// A positive conservative overlap bound holds over the entire swept range.
fn guides(bodies: &[Body], motion: Motion) -> R<(f64, Vec<Axis>)> {
    let mut limit = 100.;
    let mut axes = vec![];
    let count = match motion {
        Motion::Inspection => return Ok((limit, axes)),
        Motion::Xy => 2,
        Motion::Xyc => 3,
        _ => 1,
    };
    if bodies.len() <= count {
        return Err("Add a bed and one stage per driven axis".into());
    }
    for (i, pair) in bodies.windows(2).enumerate() {
        let (parent, child) = (&pair[0], &pair[1]);
        let a = parent.bounds;
        let b = child.bounds;
        let delta = sub(centre(a), centre(b));
        if delta[0].hypot(delta[1]) > EPS || (a[1][2] - b[0][2]).abs() > EPS {
            return Err(format!(
                "Center body #{} on top of #{} for this guide",
                child.id, parent.id
            ));
        }
        let size = sub(a[1], a[0]);
        let dims = sub(b[1], b[0]);
        let mut travel = 100.;
        if i < count && (motion == Motion::Index || i == 2) {
            let r = child
                .mesh
                .iter()
                .flatten()
                .map(|p| {
                    let d = sub(*p, centre(b));
                    d[0].hypot(d[1])
                })
                .fold(0., f64::max);
            if !Axis::rotary_fits(r, size[0].min(size[1]), EPS) {
                return Err("Rotary sweep exceeds support".into());
            }
        } else {
            if dims[0] > size[0] + EPS || dims[1] > size[1] + EPS {
                return Err("Stage overhangs its support".into());
            }
            if i < count {
                travel = ((size[i] - dims[i]) * 0.45).floor();
                if !(2.0..=10000.).contains(&travel) {
                    return Err("Insufficient slide travel".into());
                }
                if i == 0 {
                    limit = travel
                }
            }
        }
        let contact = area(child, 0) - (size[0] * size[1] - area(parent, 1)).max(0.);
        if contact <= EPS {
            return Err("Cannot guarantee material overlap during travel".into());
        }
        if count > 1 && i < count {
            axes.push(Axis::workbench(i, travel, contact))
        }
    }
    Ok((limit, axes))
}
fn physics(bodies: &[Body], rows: &[Value], motion: Motion) -> R<(String, Value)> {
    let (limit, mut axes) = guides(bodies, motion)?;
    let multi = !axes.is_empty();
    let rigid = motion == Motion::Inspection;
    let slide = motion == Motion::Linear;
    let pivot = centre(bodies[0].bounds);
    let mut records = vec![];
    let mut assets = String::new();
    let mut world = String::new();
    let (mut total, mut moving, mut inertia) = (0., 0., 0.);
    let mut moment = [0.; 3];
    let (joint, kind, axis, range) = if slide {
        ("guide", "slide", "1 0 0", limit * 0.001)
    } else {
        ("spindle", "hinge", "0 0 1", 2.)
    };
    for (i, b) in bodies.iter().enumerate() {
        let part = &rows[i]["component"];
        let alloy = part["material"].as_str().ok_or("Missing material")?;
        let (density, rgb) = material(alloy)?;
        let props = properties(b, density)?;
        let m = props.mass;
        let mid = centre(b.bounds);
        let center = add(mid, props.com);
        let off = mul(sub(center, pivot), 0.001);
        let iz = props.inertia[2] + m * (off[0].powi(2) + off[1].powi(2));
        total += m;
        moment = add(moment, mul(center, m));
        if rigid || i > 0 {
            moving += m;
            inertia += iz
        }
        if multi && i > 0 {
            if let Some(a) = axes.get(i - 1) {
                a.open(&mut world)
            }
            for a in axes.iter_mut().take(i) {
                a.carry(m, iz)
            }
        } else if !multi && i == usize::from(!rigid) {
            write!(world,r#"<body name="carrier"><joint name="{joint}" type="{kind}" axis="{axis}" range="-{range} {range}"/>"#).unwrap();
        }
        write!(
            assets,
            r#"<mesh name="solid_{i}" vertex="{}" face="{}"/>"#,
            props.vertices, props.faces
        )
        .unwrap();
        let [xx, yy, zz, xy, xz, yz] = props.inertia;
        write!(world,r#"<body name="part_{i}" pos="{}"><inertial pos="{}" mass="{m}" fullinertia="{xx} {yy} {zz} {xy} {xz} {yz}"/><geom name="workpiece_{i}" type="mesh" mesh="solid_{i}" contype="0" conaffinity="0" rgba="{rgb} 1"/></body>"#,xyz(mul(sub(mid,pivot),0.001)),xyz(mul(props.com,0.001))).unwrap();
        records.push(json!({"id":part["id"],"node":b.id,"body":format!("part_{i}"),"material":alloy,"density_kg_m3":density,"volume_mm3":b.volume,"mass_kg":m,"center_mm":mid,"center_of_mass_mm":center,"inertia_kg_m2":props.inertia}));
    }
    world.push_str(&"</body>".repeat(axes.len().max(1)));
    let mut drives = String::new();
    let fixture = match motion {
        Motion::Linear => "X carriage",
        Motion::Index => "Z index",
        Motion::Xy => "XY stage",
        Motion::Xyc => "XYC stage",
        _ => "Rigid spindle",
    };
    let mut report = json!({"format":"forma.workbench-machine-v1","motion":motion,"parts":records,
 "pivot_mm":pivot,"mass_kg":total,"center_of_mass_mm":mul(moment,1./total),
 "fixture":format!("Workbench · {fixture} · ideal guides"),"contacts_enabled":false});
    if multi {
        let data = axes
            .iter()
            .map(|a| a.drive(&mut drives))
            .collect::<R<Vec<_>>>()?;
        report["axes"] = json!(data);
    } else {
        let load = if slide { moving } else { inertia };
        let (kp, kv) = (1600. * load, 72. * load);
        write!(drives,r#"<position name="drive" joint="{joint}" kp="{kp}" kv="{kv}" ctrllimited="true" ctrlrange="-{range} {range}"/>"#).unwrap();
        report["kp"] = json!(kp);
        report["kv"] = json!(kv);
        report["travel_limit"] = json!(limit);
        report["moving_mass_kg"] = json!(moving);
        report["moving_inertia_z_kg_m2"] = json!(inertia);
    }
    Ok((
        format!(
            r#"<mujoco model="forma_workbench"><compiler angle="radian" inertiafromgeom="auto"/><option timestep="0.002"/><asset>{assets}</asset><worldbody>{world}</worldbody><actuator>{drives}</actuator></mujoco>"#
        ),
        report,
    ))
}
