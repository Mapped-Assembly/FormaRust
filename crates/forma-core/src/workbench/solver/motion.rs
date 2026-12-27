//! Export the solved configuration as the reference pose of a MuJoCo tree.
//! Body origins are the centres of exact rectangular extrusions. Joint
//! anchors and axes are expressed in the child frame, including datum offsets.
use super::*;
mod four_bar;
use crate::guided::cad::constraints::material;
use std::fmt::Write;

fn xyz([x, y, z]: P) -> String {
    format!("{x} {y} {z}")
}

struct Link {
    pose: Frame,
    size: P,
    density: f64,
    color: &'static str,
    incoming: Option<usize>,
}

struct Tree<'a> {
    graph: &'a [Constraint],
    links: BTreeMap<Id, Link>,
    world: String,
    drives: String,
    joints: Vec<Value>,
}

impl Tree<'_> {
    fn emit(&mut self, id: Id, parent: Frame) -> R<f64> {
        let link = &self.links[&id];
        let Frame { p, r } = link.pose;
        let local = |v| parent.r.map(|a| dot(a, v));
        let size = link.size;
        let mut mass = link.density * size.iter().product::<f64>();
        write!(self.world,r#"<body name="part_{id}" pos="{}" xyaxes="{} {}"><geom type="box" size="{}" density="{}" rgba="{} 1"/>"#,
            xyz(mul(local(sub(p,parent.p)),0.001)),xyz(local(r[0])),xyz(local(r[1])),xyz(mul(size,0.5)),link.density,link.color).unwrap();
        let incoming = link.incoming;
        let pose = link.pose;
        let children: Vec<_> = self
            .graph
            .iter()
            .filter(|c| c.a == id && matches!(c.kind, Relation::Prismatic | Relation::Revolute))
            .map(|c| c.b)
            .collect();
        for child in children {
            mass += self.emit(child, pose)?;
        }
        if let Some(i) = incoming {
            let c = &self.graph[i];
            let (Some([lo, hi]), Some(target)) = (c.limits, c.drive) else {
                return Err(format!("Joint {} requires limits and a drive", i + 1));
            };
            if lo >= hi {
                return Err("Joint travel must be positive".into());
            }
            let slide = matches!(c.kind, Relation::Prismatic);
            let (kind, scale) = if slide {
                ("slide", 0.001)
            } else {
                ("hinge", 1f64.to_radians())
            };
            let (min, max, home) = (lo * scale, hi * scale, target * scale);
            let name = format!("joint_{id}");
            // Conservative load estimate for test servos. MuJoCo computes
            // the physical inertia from the boxes and damps the actuator.
            let load = if slide {
                mass
            } else {
                mass * (dot(size, size) / 12. + dot(c.q, c.q) * 1e-6)
            };
            let kp = 3600. * load;
            write!(self.world,r#"<joint name="{name}" type="{kind}" pos="{}" axis="{}" ref="{home}" limited="true" range="{min} {max}"/>"#,xyz(mul(c.q,0.001)),xyz(unit(c.v))).unwrap();
            write!(self.drives,r#"<position name="drive_{id}" joint="{name}" kp="{kp}" dampratio="1.05" ctrllimited="true" ctrlrange="{min} {max}"/>"#).unwrap();
            self.joints
                .push(json!({"index":i,"body":id,"scale":scale,"home":home,"range":[min,max]}));
        }
        self.world.push_str("</body>");
        Ok(mass)
    }
}

impl Design {
    /// Return an articulated MJCF and actuator mapping for the committed
    /// driven box tree or planar four-bar. The model uses SI units and zero gravity.
    pub fn joint_model(&self) -> R<String> {
        let Some(Node {
            feature: Kind::Assembly { grounded, .. },
            ..
        }) = self.nodes.last()
        else {
            return Err("Add an assembly graph first".into());
        };
        let [root] = grounded.as_slice() else {
            return Err("Ground exactly one root for joint motion".into());
        };
        let mut scene = build(&self.nodes)?;
        if !scene.clashes.is_empty() {
            return Err("Resolve interference before joint motion".into());
        }
        let report = scene.solver.take().ok_or("Missing solved frames")?;
        if report.resolved.len() == 4
            && report
                .resolved
                .iter()
                .all(|c| matches!(c.kind, Relation::Revolute))
            && scene.bodies.len() == 4
        {
            return four_bar::model(self, &scene.bodies, &report, *root);
        }
        let graph = report.resolved;
        let mut tree = Tree {
            graph: &graph,
            links: BTreeMap::new(),
            world: String::new(),
            drives: String::new(),
            joints: vec![],
        };
        let node = |id| {
            self.nodes
                .iter()
                .find(|n| n.id == id)
                .ok_or("Missing extrusion")
        };
        for b in &scene.bodies {
            let n = node(b.id)?;
            let Kind::Extrude { profile, height } = n.feature else {
                return Err("Joint motion requires rectangular extrusions".into());
            };
            let Kind::Rectangle {
                width,
                height: depth,
                ..
            } = node(profile)?.feature
            else {
                return Err("Joint motion requires a rectangular profile".into());
            };
            let (density, color) = material(if n.material.is_empty() {
                "aluminum"
            } else {
                &n.material
            })?;
            tree.links.insert(
                b.id,
                Link {
                    pose: report.frames[&b.id],
                    size: mul([width, depth, height], 0.001),
                    density,
                    color,
                    incoming: None,
                },
            );
        }
        for (i, c) in graph.iter().enumerate() {
            match c.kind {
                Relation::Prismatic | Relation::Revolute => {
                    let child = tree.links.get_mut(&c.b).ok_or("Missing child link")?;
                    if c.b == *root || child.incoming.replace(i).is_some() {
                        return Err("Expected one parent for each moving body".into());
                    }
                }
                Relation::Parallel => {
                    // Conservatively require every hinge to preserve this direction.
                    let axis = map(report.frames[&c.a].r, unit(c.u));
                    for hinge in graph
                        .iter()
                        .filter(|k| matches!(k.kind, Relation::Revolute))
                    {
                        let pivot = map(report.frames[&hinge.b].r, unit(hinge.v));
                        if norm(cross(axis, pivot)) > 1e-7 {
                            return Err("Parallel guide can rotate out of alignment".into());
                        }
                    }
                }
                _ => {
                    return Err(
                        "Only slide, hinge and invariant parallel mates are supported".into(),
                    )
                }
            }
        }
        tree.emit(
            *root,
            Frame {
                p: [0.; 3],
                r: BASIS,
            },
        )?;
        if tree.joints.is_empty() || tree.joints.len() + 1 != tree.links.len() {
            return Err("All parts must connect to the grounded joint tree".into());
        }
        let xml = format!(
            r#"<mujoco model="workbench_joints"><compiler angle="radian"/><option timestep="0.0005" gravity="0 0 0" integrator="implicitfast"><flag filterparent="disable"/></option><worldbody>{}</worldbody><actuator>{}</actuator></mujoco>"#,
            tree.world, tree.drives
        );
        Ok(json!({"xml":xml,"joints":tree.joints,"frames":report.frames}).to_string())
    }
}
