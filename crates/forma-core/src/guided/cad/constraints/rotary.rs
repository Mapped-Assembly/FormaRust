//! Compile the same solved, cut material cells used for STEP contact validation.
//! The fixture is a prescribed test. Static face mates convey no actuation.
use super::{scale, sub, Assembly, Point};
use serde_json::{json, Value};
use std::fmt::Write;

fn material(label: &str) -> Result<(f64, &'static str), String> {
    // Illustrative bulk densities in kg/m³, not certified alloy properties.
    match label.trim().to_ascii_lowercase().as_str() {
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

impl Assembly {
    /// Rigid mates become fixed children of a single Z spindle through the
    /// root stock centre. Keep each component individually observable.
    pub fn rotary_model(&self) -> Result<(String, Value), String> {
        if self.bodies.is_empty() || self.bodies.len() != self.parts.len() {
            return Err("Finish the constrained assembly before simulation".into());
        }
        let root = &self.bodies[0];
        let pivot = root.pose.point(scale(root.dims, 0.5));
        let mut xml = String::from(
            r#"<mujoco model="forma_rotary"><compiler angle="radian" inertiafromgeom="true"/><option timestep="0.002"/><worldbody>"#,
        );
        let (mut mass, mut inertia) = (0., 0.);
        let mut moment = [0.; 3];
        let mut records = vec![];
        for (i, (part, body)) in self.parts.iter().zip(&self.bodies).enumerate() {
            let (density, rgb) = material(&part.material)?;
            let origin = body.pose.point(scale(body.dims, 0.5));
            let offset = scale(sub(origin, pivot), 0.001);
            write!(xml, r#"<body name="part_{i}" pos="{}">"#, xyz(offset)).unwrap();
            if i == 0 {
                xml.push_str(r#"<joint name="spindle" type="hinge" axis="0 0 1" range="-2 2"/>"#);
            }
            let mut volume = 0.;
            for (j, cell) in body.cells.iter().enumerate() {
                let size = sub(cell.hi, cell.lo);
                let center = super::add(cell.lo, scale(size, 0.5));
                let v = size.iter().product::<f64>();
                if !v.is_finite() || v <= 0. {
                    return Err("Degenerate CAD cell".into());
                }
                volume += v;
                let m = v * 1e-9 * density;
                mass += m;
                moment = super::add(moment, scale(center, m));
                let [x, y, _] = scale(sub(center, pivot), 0.001);
                let [w, h, _] = scale(size, 0.001);
                inertia += m * (x * x + y * y + (w * w + h * h) / 12.);
                write!(xml,r#"<geom name="cell_{i}_{j}" type="box" pos="{}" size="{}" density="{density}" rgba="{rgb} 1"/>"#,
                       xyz(scale(sub(center,origin),0.001)),xyz(scale(size,0.0005))).unwrap();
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
        if !inertia.is_finite() || inertia <= 1e-12 || !mass.is_finite() {
            return Err("Invalid spindle inertia".into());
        }
        // Constant closed-loop bandwidth 40 rad/s and damping ratio 0.9.
        let (kp, kv) = (1600. * inertia, 72. * inertia);
        write!(xml,r#"</body></worldbody><actuator><position name="drive" joint="spindle" kp="{kp}" kv="{kv}" ctrllimited="true" ctrlrange="-2 2"/></actuator></mujoco>"#).unwrap();
        Ok((
            xml,
            json!({"format":"forma.cad-rotary-v1","parts":records,"pivot_mm":pivot,
            "mass_kg":mass,"center_of_mass_mm":scale(moment,1./mass),"inertia_z_kg_m2":inertia,
            "kp":kp,"kv":kv,"fixture":"Rigid face mates, root-centred vertical spindle",
            "density_source":"assumed nominal bulk densities"}),
        ))
    }
}
