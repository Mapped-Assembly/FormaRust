//! Single-part inspection from a measured round or milled blank. The same
//! dimensions drive the analytic solid, inspection mesh and inertial frame.
mod inspection;
use super::{
    constraints::material,
    profile::{Contour, Profile},
    step,
    turning::Section,
    Component, Point, Run,
};
use serde::Deserialize;
use serde_json::{json, Value};

/// Normalized stock recipes available to both hosts.
pub const RECIPES: &str = include_str!("catalog.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Recipe {
    pub name: String,
    pub material: String,
    pub size: Point,
    pub bore: f64,
    // Ordered meridian, in percent of outer radius and axial length.
    // Zero radius means the surface of the through bore.
    #[serde(default)]
    section: Vec<[u8; 2]>,
    #[serde(default)]
    corner: u8,
    // Center as percent of each axis, cutter spans as percent of the
    // shorter side, depth as percent of thickness. Mirror across X and Y.
    #[serde(default)]
    cuts: Vec<[u8; 5]>,
    // Eight through holes. Pitch radius and hole diameter in percent of OD.
    #[serde(default)]
    bolt_circle: Option<[u8; 2]>,
}

pub(crate) fn recipes() -> Vec<Recipe> {
    serde_json::from_str(RECIPES).expect("checked catalog")
}

impl Recipe {
    pub(crate) fn round(&self) -> bool {
        !self.section.is_empty() || self.corner == 50 && self.size[0] == self.size[1]
    }
    fn solid(&self, [w, h, t]: Point, bore: f64) -> Result<Solid, String> {
        if ![w, h, t].iter().all(|d| (1.0..=2000.).contains(d)) || (self.round() && w != h) {
            return Err(
                "Use dimensions from 1 to 2000 mm. Round blanks require equal width and height."
                    .into(),
            );
        }
        if !bore.is_finite() || (self.bore == 0. && bore != 0.) || (self.bore > 0. && bore < 0.5) {
            return Err(
                "Use a bore of at least 0.5 mm for bored parts and zero for other parts.".into(),
            );
        }
        if !self.section.is_empty() {
            let mut path = Vec::new();
            for &[r, z] in &self.section {
                let radius = if r == 0 {
                    bore / 2.
                } else {
                    let d = w * f64::from(r) / 100.;
                    if d - bore < 0.5 {
                        return Err("Bore intersects a step or leaves less than 0.25 mm of radial clearance.".into());
                    }
                    d / 2.
                };
                path.push([radius, t * f64::from(z) / 100.]);
            }
            return Ok(Solid::Lathe(Section {
                path,
                deck: None,
                holes: vec![],
                origins: vec![[0.; 3]],
            }));
        }
        let span = w.min(h);
        let stock = Contour {
            x: 0.,
            y: 0.,
            w,
            h,
            r: span * f64::from(self.corner) / 100.,
            bottom: -t / 2.,
        };
        let mut cuts = vec![];
        if bore > 0. {
            cuts.push(Contour {
                x: 0.,
                y: 0.,
                w: bore,
                h: bore,
                r: bore / 2.,
                bottom: stock.bottom,
            });
        }
        if let Some([pitch, diameter]) = self.bolt_circle {
            let r = span * f64::from(pitch) / 100.;
            let d = span * f64::from(diameter) / 100.;
            let q = r * std::f64::consts::FRAC_1_SQRT_2;
            for (x, y) in [
                (r, 0.),
                (q, q),
                (0., r),
                (-q, q),
                (-r, 0.),
                (-q, -q),
                (0., -r),
                (q, -q),
            ] {
                cuts.push(Contour {
                    x,
                    y,
                    w: d,
                    h: d,
                    r: d / 2.,
                    bottom: stock.bottom,
                });
            }
        }
        for &[cx, cy, a, b, depth] in &self.cuts {
            let symmetric = |v: u8, side: f64| {
                let x = side * f64::from(v) / 100.;
                if v == 0 {
                    vec![0.]
                } else {
                    vec![-x, x]
                }
            };
            let u = span * f64::from(a) / 100.;
            let v = span * f64::from(b) / 100.;
            for x in symmetric(cx, w) {
                for y in symmetric(cy, h) {
                    cuts.push(Contour {
                        x,
                        y,
                        w: u,
                        h: v,
                        r: u.min(v) / 2.,
                        bottom: if depth == 100 {
                            stock.bottom
                        } else {
                            t / 2. - t * f64::from(depth) / 100.
                        },
                    });
                }
            }
        }
        Ok(Solid::Mill(Profile::integrate(stock, cuts)?))
    }
}

// Catalog STEP hashes must survive a change of host. Native and browser atan
// can differ by one ulp. Reduce positive slopes to |x| <= tan(pi/8), then
// evaluate 24 terms using only IEEE arithmetic (remainder < 4e-21 rad).
pub(super) fn cone_angle(slope: f64) -> f64 {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, SQRT_2};
    let reciprocal = slope > 1.;
    let t = if reciprocal { 1. / slope } else { slope };
    let (base, x) = if t > SQRT_2 - 1. {
        (FRAC_PI_4, (t - 1.) / (t + 1.))
    } else {
        (0., t)
    };
    let mut sum = 0.;
    for i in (0..24).rev() {
        sum = 1. / f64::from(2 * i + 1) - x * x * sum;
    }
    let angle = base + x * sum;
    if reciprocal {
        FRAC_PI_2 - angle
    } else {
        angle
    }
}

#[test]
fn catalog_cones_match_reference_angles() {
    for i in 0..=10000 {
        let slope = f64::from(i) / 10000.;
        for v in [slope, 1. / slope] {
            assert!((cone_angle(v) - v.atan()).abs() < 5e-16);
        }
    }
}

enum Solid {
    Lathe(Section),
    Mill(Profile),
}
impl Solid {
    fn measure(&self) -> (f64, f64, Point) {
        match self {
            Self::Lathe(s) => s.properties(),
            Self::Mill(p) => (p.volume, p.z, p.inertia),
        }
    }
}

/// One measured component, with all design decisions stored in the feature journal.
pub struct Part {
    part: Component,
    recipe: Recipe,
    bore: f64,
    solid: Option<Solid>,
}

impl Part {
    pub(crate) fn new(run: &Run) -> Result<Self, String> {
        let mut parts = run.cad_components()?;
        if parts.len() != 1 {
            return Err("Catalog inspection requires exactly one component".into());
        }
        let part = parts.remove(0);
        material(&part.material)?;
        let source = run
            .journal
            .brief
            .trim()
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let (_, tail) = source.split_once(' ').ok_or("Missing part description")?;
        let description = tail
            .strip_prefix("a ")
            .or_else(|| tail.strip_prefix("an "))
            .unwrap_or(tail);
        let description = description
            .strip_prefix(&format!("{} ", part.material.to_ascii_lowercase()))
            .ok_or("Use the specified material")?;
        let recipe = recipes()
            .into_iter()
            .find(|r| description.starts_with(&format!("{} ", r.name.to_ascii_lowercase())))
            .ok_or("Use a catalog part name and one measured sentence")?;
        let [w, h, t] = part.dimensions_mm;
        let expected = format!(
            "{} {w} mm wide, {h} mm high and {t} mm thick",
            recipe.name.to_ascii_lowercase()
        );
        let rest = description
            .strip_prefix(&expected)
            .ok_or("Use the measured catalog brief with width, height and thickness in mm")?;
        let bore = if rest.is_empty() && recipe.bore == 0. {
            0.
        } else {
            rest.strip_prefix(" with a ")
                .and_then(|s| s.strip_suffix(" mm bore"))
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v > 0.)
                .ok_or("Use the exact feature list for this part. Additional operations are unsupported.")?
        };
        recipe
            .solid(part.dimensions_mm, bore)?
            .screen(recipe.bolt_circle.is_some())?;
        Ok(Self {
            part,
            recipe,
            bore,
            solid: None,
        })
    }

    pub(crate) fn pending(&self) -> Option<Value> {
        if self.solid.is_some() {
            return None;
        }
        let names = recipes()
            .into_iter()
            .filter(|r| r.section.is_empty() == self.recipe.section.is_empty())
            .map(|r| r.name)
            .collect::<Vec<_>>();
        Some(
            json!({"kind":"catalog","task_id":format!("feature/{}",self.part.id),
            "instructions":"Identify the requested part by its exact catalog name. Keep the specified bore.",
            "inputs":{"part":self.part,"requested":self.recipe.name,"bore_mm":self.bore},
            "response_schema":{"type":"object","additionalProperties":false,"required":["name","bore_mm"],"properties":{
            "name":{"type":"string","enum":names},"bore_mm":{"type":"number","enum":[self.bore]}}}}),
        )
    }
    pub(crate) fn accept(&mut self, reply: &Value) -> Result<Value, String> {
        if self.solid.is_some()
            || reply.as_object().map(|o| o.len()) != Some(2)
            || reply["name"] != self.recipe.name
            || reply["bore_mm"].as_f64() != Some(self.bore)
        {
            return Err(format!(
                "Require {} with bore {} mm",
                self.recipe.name, self.bore
            ));
        }
        let s = self.recipe.solid(self.part.dimensions_mm, self.bore)?;
        s.screen(self.recipe.bolt_circle.is_some())?;
        let (v, _, diag) = s.measure();
        if v <= 0. || !diag.iter().all(|x| x.is_finite() && *x > 0.) {
            return Err("Invalid solid inertia".into());
        }
        let (profile, features) = match &s {
            Solid::Lathe(p) => (
                json!({"diameter_mm":self.part.dimensions_mm[0],"radius_z_mm":p.path}),
                json!([]),
            ),
            Solid::Mill(p) => (json!({"corner_radius_mm":p.stock.r}), p.features()),
        };
        self.solid = Some(s);
        Ok(
            json!({"component":self.part,"role":self.recipe.name,"profile":profile,"features":features,
            "origins_mm":[[0,0,0]],"bore_mm":self.bore,"volume_mm3":v}),
        )
    }
    pub(crate) fn step(&self, i: usize) -> Result<String, String> {
        if i != 0 {
            return Err("Unknown part index".into());
        }
        let id = &self.part.id;
        Ok(match self.solid.as_ref().ok_or("Unaccepted part")? {
            Solid::Lathe(s) => step::revolve_with_angle(id, 0, s, [0.; 3], cone_angle),
            Solid::Mill(p) => step::profile(id, 0, p, [0.; 3])
                .replace("Forma rectangular solid", "Forma machined part"),
        })
    }
    pub(crate) fn assemble(&self, files: &[String]) -> Result<String, String> {
        let [solid] = files else {
            return Err("Require one STEP file".into());
        };
        if *solid != self.step(0)? {
            return Err("Changed part file".into());
        }
        Ok(solid.clone())
    }

    pub(crate) fn model(&self) -> Result<(String, Value), String> {
        let s = self.solid.as_ref().ok_or("Unaccepted part")?;
        let (mesh, name) = match s {
            Solid::Lathe(p) => (p.mesh(0)?, "turned_0"),
            Solid::Mill(p) => (p.mesh(0)?, "profile_0"),
        };
        let (density, rgb) = material(&self.part.material)?;
        let (volume, z, diag) = s.measure();
        let m = volume * density * 1e-9;
        let [ix, iy, iz] = diag.map(|v| v * density * 1e-15);
        let (clearance, fixture) = s.screen(self.recipe.bolt_circle.is_some())?;
        let (asset, walls, follower, interface) = match fixture {
            Some(f) => f.build(),
            None => (String::new(), String::new(), String::new(), Value::Null),
        };
        let c = z * 0.001;
        let xml = format!(
            r#"<mujoco model="forma_part"><compiler angle="radian" inertiafromgeom="auto"/><option timestep="0.001" integrator="implicitfast"/><asset>{mesh}{asset}</asset><worldbody><body name="part_0"><joint name="spindle" type="hinge" axis="0 0 1" range="-2 2" armature="0.005" damping="0.015"/><inertial pos="0 0 {c}" mass="{m}" diaginertia="{ix} {iy} {iz}"/><geom name="stock" type="mesh" mesh="{name}" contype="0" conaffinity="0" rgba="{rgb} 1"/>{walls}</body>{follower}</worldbody><actuator><position name="drive" joint="spindle" kp="40" kv="2" forcerange="-2 2" ctrllimited="true" ctrlrange="-2 2"/></actuator></mujoco>"#
        );
        let part = json!({"id":self.part.id,"body":"part_0","geometry":"catalog","center_mm":[0,0,0],
            "material":self.part.material,"density_kg_m3":density,"volume_mm3":volume,"mass_kg":m,"center_of_mass_mm":[0,0,z],"inertia_kg_m2":[ix,iy,iz]});
        Ok((
            xml,
            json!({"format":"forma.part-v1","motion":"part","parts":[part],"mass_kg":m,
            "manufacturing":clearance, "pin_interface":interface,
            "drive":{"torque_limit_nm":2.0,"armature_kg_m2":0.005,"damping_nm_s_rad":0.015},
            "fixture":format!("{} · {}",self.recipe.name, if self.recipe.bolt_circle.is_some() {"Loaded pin test"} else {"Spindle inspection"}),"density_source":"assumed nominal bulk densities"}),
        ))
    }
}
