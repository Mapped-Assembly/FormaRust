//! Compile the same solved, cut material cells used for STEP contact validation.
//! The fixture is a prescribed test. Static face mates convey no actuation.
use super::{scale, sub, Assembly, Point};
use serde_json::{json, Value};
use std::fmt::Write;

pub(crate) fn material(label: &str) -> Result<(f64, &'static str), String> {
    // Illustrative bulk densities in kg/m³, not certified alloy properties.
    let name = label.trim().to_ascii_lowercase();
    match name.strip_prefix("solid ").unwrap_or(&name) {
        "aluminum" | "aluminium" | "aluminum alloy" => Ok((2700., "0.46 0.66 0.74")),
        "steel" => Ok((7850., "0.72 0.81 0.86")),
        "brass" => Ok((8500., "0.95 0.65 0.24")),
        "nylon" => Ok((1150., "0.16 0.77 0.64")),
        _ => Err(format!("No rotary-test density for {label}")),
    }
}

fn xyz([x, y, z]: Point) -> String {
    format!("{x} {y} {z}")
}

/// Explicit test boundary for a solved assembly.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    /// Rotate the complete rigid assembly on an external fixture.
    Inspection,
    /// Translate the first top mount and its descendants on an ideal X guide.
    Linear,
    /// Rotate the first top mount and its descendants on an ideal vertical bearing.
    Index,
    /// Serial X and Y slides above a fixed bed.
    Xy,
    /// Serial X and Y slides carrying a vertical rotary table.
    Xyc,
    /// Turned spindle in a stationary bearing with a ring of tools.
    Carousel,
    /// Spin a single measured catalog part for inspection.
    Part,
}

impl Assembly {
    /// Rigid mates become fixed children of a single Z spindle through the
    /// root stock centre. Keep each component individually observable.
    pub fn rotary_model(&self) -> Result<(String, Value), String> {
        self.motion_model(Motion::Inspection)
    }

    /// Replace supported face mates with the requested ideal joints at home.
    pub fn motion_model(&self, motion: Motion) -> Result<(String, Value), String> {
        if self.bodies.is_empty() || self.bodies.len() != self.parts.len() {
            return Err("Finish the constrained assembly before simulation".into());
        }
        let mut axes = self.axes(motion)?;
        let multi = !axes.is_empty();
        let root = &self.bodies[0];
        let pivot = root.pose.point(scale(root.dims, 0.5));
        let stage = motion != Motion::Inspection;
        let slide = motion == Motion::Linear;
        let mut limit = 100.;
        if stage && !multi {
            let table = self
                .bodies
                .get(1)
                .ok_or("A stage requires a base and a top carriage")?;
            if self
                .parts
                .iter()
                .skip(2)
                .any(|p| p.supports.contains(&self.parts[0].id))
                || self
                    .bodies
                    .iter()
                    .skip(1)
                    .flat_map(|b| &b.cells)
                    .any(|c| c.lo[2] < root.dims[2] - super::EPS)
                || !table
                    .cells
                    .iter()
                    .any(|c| (c.lo[2] - root.dims[2]).abs() <= super::EPS)
            {
                return Err("Use one top-mounted carriage. Mount any other parts to the carriage, or choose rigid inspection.".into());
            }
            let c = table.pose.point(scale(table.dims, 0.5));
            if (c[0] - pivot[0]).abs() > super::EPS || (c[1] - pivot[1]).abs() > super::EPS {
                return Err("Center the moving stage on the base".into());
            }
            if slide {
                let margin = table
                    .cells
                    .iter()
                    .map(|b| b.lo[0].min(root.dims[0] - b.hi[0]))
                    .fold(f64::INFINITY, f64::min);
                limit = (margin * 0.9).floor();
                if !(2.0..=10000.0).contains(&limit) {
                    return Err(
                        "Use a base wider than the carriage for X travel (2–10000 mm per side)"
                            .into(),
                    );
                }
            }
        }
        let mut xml = String::from(
            r#"<mujoco model="forma_rotary"><compiler angle="radian" inertiafromgeom="true"/><option timestep="0.002"/><worldbody>"#,
        );
        if stage {
            xml = xml.replace("forma_rotary", "forma_stage");
        }
        let (mut moving_mass, mut moving_inertia) = (0., 0.);
        let (mut mass, mut inertia) = (0., 0.);
        let mut moment = [0.; 3];
        let mut records = vec![];
        let mut assets = String::new();
        for (i, (part, body)) in self.parts.iter().zip(&self.bodies).enumerate() {
            let (density, rgb) = material(&part.material)?;
            let origin = body.pose.point(scale(body.dims, 0.5));
            let offset = scale(sub(origin, pivot), 0.001);
            if multi && i > 0 {
                if i == 1 {
                    xml.push_str("</body>")
                }
                if let Some(axis) = axes.get(i - 1) {
                    axis.open(&mut xml)
                }
            } else if stage && i == 1 {
                // A separate rigid group keeps STEP body origins and cell coordinates intact.
                xml.push_str(r#"</body><body name="carrier">"#);
                if slide {
                    let m = limit * 0.001;
                    write!(
                        xml,
                        r#"<joint name="guide" type="slide" axis="1 0 0" range="-{m} {m}"/>"#
                    )
                    .unwrap();
                } else {
                    xml.push_str(
                        r#"<joint name="spindle" type="hinge" axis="0 0 1" range="-2 2"/>"#,
                    );
                }
            }
            write!(xml, r#"<body name="part_{i}" pos="{}">"#, xyz(offset)).unwrap();
            if i == 0 && !stage {
                xml.push_str(r#"<joint name="spindle" type="hinge" axis="0 0 1" range="-2 2"/>"#);
            }
            if let Some(p) = &body.curved {
                if !multi {
                    return Err("Use XY or XYC for profiled stages".into());
                }
                assets.push_str(&p.mesh(i)?);
                let volume = p.volume;
                let m = volume * 1e-9 * density;
                let diag = p.inertia.map(|v| v * 1e-15 * density);
                let iz = diag[2] + m * (offset[0] * offset[0] + offset[1] * offset[1]);
                let center = super::add(origin, [0., 0., p.z]);
                moment = super::add(moment, scale(center, m));
                mass += m;
                inertia += iz;
                for axis in axes.iter_mut().take(i) {
                    axis.carry(m, iz)
                }
                // Mesh convexification cannot change the analytic inertial frame.
                let rgb = if i == 0 && density == 7850. {
                    "0.25 0.32 0.4"
                } else if density == 2700. {
                    "0.24 0.51 0.71"
                } else {
                    rgb
                };
                write!(xml,r#"<inertial pos="0 0 {}" mass="{m}" diaginertia="{}"/><geom name="profile_{i}" type="mesh" mesh="profile_{i}" contype="0" conaffinity="0" rgba="{rgb} 1"/>"#,p.z*0.001,xyz(diag)).unwrap();
                if i > 0 {
                    xml.push_str("</body>")
                }
                records.push(json!({"id":part.id,"body":format!("part_{i}"),"material":part.material,
                    "density_kg_m3":density,"volume_mm3":volume,"mass_kg":m,"pose":body.pose,
                    "center_mm":origin,"center_of_mass_mm":center,"inertia_kg_m2":diag,"geometry":"analytic_profile"}));
                continue;
            }
            let mut volume = 0.;
            for (j, cell) in body.shape.cells.iter().enumerate() {
                let size = sub(cell.hi, cell.lo);
                let center = body.pose.point(super::add(cell.lo, scale(size, 0.5)));
                let v = size.iter().product::<f64>();
                if !v.is_finite() || v <= 0. {
                    return Err("Degenerate CAD cell".into());
                }
                volume += v;
                let m = v * 1e-9 * density;
                mass += m;
                moment = super::add(moment, scale(center, m));
                let [x, y, _] = scale(sub(center, pivot), 0.001);
                // Project each local box axis into the plane normal to the spindle.
                let radial = body
                    .pose
                    .axes
                    .iter()
                    .zip(scale(size, 0.001))
                    .map(|(axis, d)| d * d * (axis[0] * axis[0] + axis[1] * axis[1]))
                    .sum::<f64>();
                let iz = m * (x * x + y * y + radial / 12.);
                inertia += iz;
                for axis in axes.iter_mut().take(i) {
                    axis.carry(m, iz)
                }
                if i > 0 {
                    moving_mass += m;
                    moving_inertia += iz;
                }
                // Ideal bearing. All moving material stays on or above the bed plane.
                let filter = if multi || (stage && i == 0) {
                    r#" contype="0" conaffinity="0""#
                } else {
                    ""
                };
                write!(xml,r#"<geom name="cell_{i}_{j}" type="box" pos="{}" size="{}" xyaxes="{} {}" density="{density}"{filter} rgba="{rgb} 1"/>"#,
                       xyz(scale(sub(center,origin),0.001)),xyz(scale(size,0.0005)),xyz(body.pose.axes[0]),xyz(body.pose.axes[1])).unwrap();
            }
            if (body.shape.volume - volume).abs() > body.shape.volume * 1e-8 {
                return Err("CAD cell and shell volumes disagree".into());
            }
            if i > 0 {
                xml.push_str("</body>");
            }
            records.push(
                json!({"id":part.id,"body":format!("part_{i}"),"material":part.material,
                "density_kg_m3":density,"volume_mm3":volume,"mass_kg":volume*1e-9*density,
                "cells":body.cells.len(),"pose":body.pose,"center_mm":origin}),
            );
        }
        if !assets.is_empty() {
            xml = xml
                .replace("inertiafromgeom=\"true\"", "inertiafromgeom=\"auto\"")
                .replace(
                    "<worldbody>",
                    &format!("<asset>{assets}</asset><worldbody>"),
                );
        }
        if !inertia.is_finite() || inertia <= 1e-12 || !mass.is_finite() {
            return Err("Invalid spindle inertia".into());
        }
        if multi {
            xml.push_str(&"</body>".repeat(axes.len()));
            xml.push_str("</worldbody><actuator>");
            let drives = axes
                .iter()
                .map(|axis| axis.drive(&mut xml))
                .collect::<Result<Vec<_>, _>>()?;
            xml.push_str("</actuator></mujoco>");
            return Ok((
                xml,
                json!({"format":"forma.cad-stage-v2","motion":motion,"parts":records,
                "pivot_mm":pivot,"mass_kg":mass,"center_of_mass_mm":scale(moment,1./mass),
                "inertia_z_kg_m2":inertia,"axes":drives,"density_source":"assumed nominal bulk densities",
                "fixture":if motion==Motion::Xyc{"Fixed bed · X / Y slides · rotary C table"}else{"Fixed bed · X / Y slides"}}),
            ));
        }
        // Constant closed-loop bandwidth 40 rad/s and damping ratio 0.9.
        let load = match motion {
            Motion::Inspection => inertia,
            Motion::Linear => moving_mass,
            Motion::Index => moving_inertia,
            Motion::Xy | Motion::Xyc => unreachable!(),
            Motion::Carousel | Motion::Part => return Err("Require turned profiles".into()),
        };
        if !load.is_finite() || load <= 1e-12 {
            return Err("Insufficient moving inertia".into());
        }
        let (kp, kv) = (1600. * load, 72. * load);
        let (joint, range) = if slide {
            ("guide", limit * 0.001)
        } else {
            ("spindle", 2.)
        };
        write!(xml,r#"</body></worldbody><actuator><position name="drive" joint="{joint}" kp="{kp}" kv="{kv}" ctrllimited="true" ctrlrange="-{range} {range}"/></actuator></mujoco>"#).unwrap();
        let mut report = json!({"format":"forma.cad-rotary-v1","parts":records,"pivot_mm":pivot,
            "mass_kg":mass,"center_of_mass_mm":scale(moment,1./mass),"inertia_z_kg_m2":inertia,
            "kp":kp,"kv":kv,"fixture":"Rigid face mates, root-centred vertical spindle",
            "density_source":"assumed nominal bulk densities"});
        if stage {
            report["format"] = json!("forma.cad-stage-v1");
            report["motion"] = json!(motion);
            report["travel_limit"] = json!(limit);
            report["moving_mass_kg"] = json!(moving_mass);
            report["moving_inertia_z_kg_m2"] = json!(moving_inertia);
            report["fixture"] = json!(if slide {
                "Fixed bed · ideal X guide"
            } else {
                "Fixed bed · ideal Z bearing"
            });
        }
        Ok((xml, report))
    }
}
