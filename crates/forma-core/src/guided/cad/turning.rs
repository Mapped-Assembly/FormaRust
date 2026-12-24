//! Hollow turned parts, expressed as an ordered radius/height section in mm.
//! A single accepted section drives the analytic STEP, display mesh and inertia.
use super::{constraints::material, profile::Contour, step, Component, Point, Run};
use serde_json::{json, Value};
use std::{
    f64::consts::{PI, TAU},
    fmt::Write,
};

pub(super) struct Section {
    pub path: Vec<[f64; 2]>,
    pub deck: Option<usize>,
    pub holes: Vec<Contour>,
    pub(super) origins: Vec<Point>,
}

impl Section {
    pub fn segments(&self) -> impl Iterator<Item = ([f64; 2], [f64; 2])> + '_ {
        self.path
            .iter()
            .copied()
            .zip(self.path.iter().copied().cycle().skip(1))
    }

    // Integrate signed disks along each meridian segment. A linear radius
    // gives degree <=4 for every integrand, exact with three Gauss nodes.
    // Pockets are equally spaced and number >=3, preserving axial symmetry
    // of the second moment tensor.
    pub(super) fn properties(&self) -> (f64, f64, Point) {
        let (mut v, mut m, mut ix, mut iz) = (0., 0., 0., 0.);
        let g = (0.6_f64).sqrt();
        for ([a, z], [b, h]) in self.segments() {
            for (t, w) in [(-g, 5.), (0., 8.), (g, 5.)] {
                let u = (1. + t) * 0.5;
                let r2 = (a + u * (b - a)).powi(2);
                let y = z + u * (h - z);
                let dv = PI * (h - z) * r2 * w / 18.;
                v += dv;
                m += dv * y;
                ix += dv * (r2 / 4. + y * y);
                iz += dv * r2 / 2.;
            }
        }
        if let Some(deck) = self.deck {
            for c in &self.holes {
                let d = self.path[deck][1] - c.bottom;
                let z = c.bottom + d / 2.;
                let dv = PI * c.r * c.r * d;
                v -= dv;
                m -= dv * z;
                ix -= dv * (c.r * c.r / 4. + c.y * c.y + z * z + d * d / 12.);
                iz -= dv * (c.r * c.r / 2. + c.x * c.x + c.y * c.y);
            }
        }
        ix -= m * m / v;
        (v, m / v, [ix, ix, iz])
    }
}

/// Parameterized five-operation tool carousel. The pattern copies a single
/// accepted tool, without introducing independent model calls for identical parts.
pub struct Carousel {
    parts: Vec<Component>,
    sections: Vec<Section>,
    count: usize,
    choices: Vec<Value>,
}
const ROLES: [&str; 5] = ["pedestal", "bushing", "spindle", "carrier", "holder"];

// Nominal radial gaps in mm. These are concept defaults, without tolerance bands.
const SEAT_GAP: f64 = 0.04;
const JOURNAL_GAP: f64 = 0.06;
const PILOT_GAP: f64 = 0.04;
const SOCKET_GAP: f64 = 0.08;

impl Carousel {
    /// Require a serial graph and round blanks before any component is committed.
    pub fn new(run: &Run) -> Result<Self, String> {
        let brief = run.journal.brief.to_lowercase();
        let count = brief
            .split_once("ring of ")
            .and_then(|(_, s)| s.split_whitespace().next()?.parse().ok())
            .filter(|n| (4..=12).contains(n))
            .ok_or("Specify a ring of 4 to 12 sockets")?;
        let parts = run.cad_components()?;
        let turn = run.turn();
        for (p, role) in parts.iter().zip(ROLES) {
            let source = turn["decomposition"]["components"]
                .as_array()
                .and_then(|a| a.iter().find(|v| v["id"] == p.id))
                .and_then(|v| v["source"].as_str())
                .unwrap_or("");
            if !source.to_lowercase().contains(role) {
                return Err(format!("Expected {role} in support order"));
            }
        }
        Self::from_parts(parts, count)
    }

    fn from_parts(parts: Vec<Component>, count: usize) -> Result<Self, String> {
        if parts.len() != ROLES.len() {
            return Err("Supply pedestal, bushing, spindle, carrier and holder".into());
        }
        for (i, p) in parts.iter().enumerate() {
            let [w, h, t] = p.dimensions_mm;
            if w != h
                || !(12.0..=900.).contains(&w)
                || !(10.0..=600.).contains(&t)
                || p.supports.len() != i.min(1)
                || (i > 0 && p.supports[0] != parts[i - 1].id)
            {
                return Err(format!("Require serial round stock for {}", p.id));
            }
            material(&p.material)?;
        }
        let [[base, _, a], [bush, _, b], [shaft, _, c], [disk, _, d], [tool, _, e]] =
            std::array::from_fn(|i| parts[i].dimensions_mm);
        // Bound every permitted design choice, including pocket spacing and
        // remaining floor thickness. The spindle pilot fits inside the hub.
        if bush > base * 0.48
            || bush < 36.
            || b > a * 0.55
            || b < 20.
            || shaft < bush
            || shaft > disk * 0.38
            || bush * 0.28 + 1. >= disk * 0.1
            || c * 0.66 - d * 0.2 <= b
            || c * 0.34 <= 8.
            || c * 0.66 >= a + d * 0.2
            || d < 24.
            || tool < 20.
            || e < d * 0.6
            || tool > disk * 0.16
            || tool + 2. > disk * 0.76 * (PI / count as f64).sin()
        {
            return Err(
                "Incompatible bearing seat, spindle length, carrier or tool spacing".into(),
            );
        }
        Ok(Self {
            parts,
            sections: vec![],
            count,
            choices: vec![],
        })
    }
    pub(crate) fn pending(&self) -> Option<Value> {
        let i = self.sections.len();
        let p = self.parts.get(i)?;
        let (field, values) = match i {
            0 => ("waist_percent", json!([48, 52, 56])),
            1 => (
                "journal_diameter_mm",
                json!([20, 22, 24].map(|k| (p.dimensions_mm[0] * k as f64 / 50.).floor() as i32)),
            ),
            2 => ("passage_percent", json!([32, 40, 48])),
            3 => ("pitch_percent", json!([76, 78, 80])),
            _ => ("neck_percent", json!([48, 52, 56])),
        };
        Some(
            json!({"task_id":format!("feature/{}",p.id),"kind":"turning",
            "inputs":{"component":p,"role":ROLES[i],"sockets":self.count,"upstream":self.choices},
            "instructions":"Select a turned feature for this component. Percentages are relative to the blank diameter except passage, which is relative to journal diameter. Prefer generous wall thickness.",
            "response_schema":{"type":"object","properties":{(field):{"type":"integer","enum":values}},
                "required":[field],"additionalProperties":false}}),
        )
    }
    pub(crate) fn accept(&mut self, reply: &Value) -> Result<Value, String> {
        let task = self.pending().ok_or("Finished turning")?;
        let schema = &task["response_schema"];
        let key = schema["required"][0].as_str().unwrap();
        if reply.as_object().map(|m| m.len()) != Some(1)
            || !schema["properties"][key]["enum"]
                .as_array()
                .unwrap()
                .contains(&reply[key])
        {
            return Err(format!("Choose an advertised {key}"));
        }
        let i = self.sections.len();
        let s = self.section(i, reply[key].as_f64().unwrap());
        let (volume, _, diag) = s.properties();
        if !(volume > 0. && diag.iter().all(|v| *v > 0. && v.is_finite())) {
            return Err("Degenerate turned stock".into());
        }
        let cuts = s
            .holes
            .iter()
            .map(|c| {
                json!({"kind":"pocket","shape":"circle","offset_mm":[c.x,c.y],
            "diameter_mm":2.*c.r,"depth_mm":s.path[s.deck.unwrap()][1]-c.bottom})
            })
            .collect::<Vec<_>>();
        let row = json!({"component":self.parts[i],"role":ROLES[i],"selection":reply,"origins_mm":s.origins,
            "profile":{"diameter_mm":self.parts[i].dimensions_mm[0],"radius_z_mm":s.path},
            "volume_mm3":volume,"features":cuts});
        self.sections.push(s);
        self.choices.push(reply.clone());
        Ok(row)
    }
    fn section(&self, i: usize, value: f64) -> Section {
        let [[_, _, a], [bush, _, b], [_, _, c], [_, _, d], [tool, _, _]] =
            std::array::from_fn(|j| self.parts[j].dimensions_mm);
        let [diam, _, h] = self.parts[i].dimensions_mm;
        let r = diam / 2.;
        let seat = bush * 0.39;
        let lip = b * 0.16;
        let thrust = a + lip;
        let hub = thrust + c * 0.34;
        let pilot = bush * 0.28;
        let mut origins = vec![[0., 0., 0.]];
        let mut holes = vec![];
        let mut deck = None;
        let f = value * 0.01;
        // Walk from the bottom outside corner, up the exterior and back
        // through the bore. Axial shoulders position each successive part.
        let path = match i {
            0 => {
                let w = r * f;
                let bore = bush * 0.31;
                let neck = bush * 0.54;
                vec![
                    [r * 0.96, 0.],
                    [r, h * 0.04],
                    [r, h * 0.11],
                    [r * 0.97, h * 0.14],
                    [r * 0.84, h * 0.14],
                    [r * 0.81, h * 0.17],
                    [r * 0.81, h * 0.23],
                    [w, h * 0.52],
                    [w, h * 0.76],
                    [neck, h * 0.83],
                    [neck, h * 0.91],
                    [neck + 2., h * 0.93],
                    [neck + 2., h * 0.98],
                    [neck, h],
                    [seat + SEAT_GAP, h],
                    [seat + SEAT_GAP, h - b + lip],
                    [bore, h - b + lip],
                    [bore, 0.],
                ]
            }
            1 => {
                origins[0][2] = thrust - h;
                let j = value / 2. + JOURNAL_GAP;
                vec![
                    [seat - 1., 0.],
                    [seat, 1.],
                    [seat, h - lip],
                    [r - 1., h - lip],
                    [r, h - lip + 1.],
                    [r, h - 1.],
                    [r - 1., h],
                    [j + 1., h],
                    [j, h - 1.],
                    [j, h * 0.55],
                    [j + 1., h * 0.55],
                    [j + 1., h * 0.45],
                    [j, h * 0.45],
                    [j, 1.],
                    [j + 1., 0.],
                ]
            }
            2 => {
                let j = self.choices[1]["journal_diameter_mm"].as_f64().unwrap() / 2.;
                let t = h * 0.66 - d * 0.2;
                origins[0][2] = thrust - t;
                let u = h - d * 0.2;
                vec![
                    [j - 1., 0.],
                    [j, 1.],
                    [j, t],
                    [r * 0.72, t],
                    [r * 0.76, t + 2.],
                    [r * 0.76, u - 5.],
                    [r, u - 3.],
                    [r, u],
                    [pilot, u],
                    [pilot, h - 1.],
                    [pilot - 1., h],
                    [j * f + 1., h],
                    [j * f, h - 1.],
                    [j * f, 0.],
                ]
            }
            3 => {
                origins[0][2] = hub;
                let pocket = tool * 0.33 + SOCKET_GAP;
                for n in 0..self.count {
                    let (s, c) = (TAU * n as f64 / self.count as f64).sin_cos();
                    holes.push(Contour {
                        x: r * f * c,
                        y: r * f * s,
                        r: pocket,
                        w: 2. * pocket,
                        h: 2. * pocket,
                        bottom: h * 0.67,
                    });
                }
                // The annular deck lies between the rim and dish.
                deck = Some(12);
                vec![
                    [r * 0.38, 0.],
                    [r * 0.41, h * 0.09],
                    [r * 0.41, h * 0.22],
                    [r * 0.68, h * 0.5],
                    [r * 0.92, h * 0.5],
                    [r, h * 0.64],
                    [r, h * 0.73],
                    [r * 0.967, h * 0.75],
                    [r * 0.967, h * 0.82],
                    [r, h * 0.84],
                    [r, h * 0.95],
                    [r * 0.98, h],
                    [r * 0.96, h],
                    [r * 0.59, h],
                    [r * 0.54, h * 0.82],
                    [r * 0.37, h * 0.57],
                    [r * 0.26, h * 0.57],
                    [r * 0.22, h * 0.66],
                    [r * 0.22, h * 0.77],
                    [r * 0.2, h * 0.82],
                    [pilot + PILOT_GAP, h * 0.82],
                    [pilot + PILOT_GAP, 0.],
                ]
            }
            _ => {
                let t = d * 0.32;
                origins = self.sections[3]
                    .holes
                    .iter()
                    .map(|c| [c.x, c.y, hub + d - t])
                    .collect();
                let z = |k: f64| t + (h - t) * k;
                vec![
                    [r * 0.60, 0.],
                    [r * 0.66, 1.],
                    [r * 0.66, t],
                    [r * 0.94, t],
                    [r, z(0.04)],
                    [r, z(0.14)],
                    [r * 0.82, z(0.19)],
                    [r * 0.82, z(0.25)],
                    [r, z(0.3)],
                    [r, z(0.36)],
                    [r * 0.93, z(0.40)],
                    [r * 0.79, z(0.40)],
                    [r * f, z(0.84)],
                    [r * f, z(0.96)],
                    [r * (f - 0.06), h],
                    [r * 0.32, h],
                    [r * 0.26, z(0.96)],
                    [r * 0.26, z(0.52)],
                    [r * 0.35, z(0.48)],
                    [r * 0.35, 0.],
                ]
            }
        };
        Section {
            path,
            holes,
            deck,
            origins,
        }
    }
    pub(crate) fn step(&self, i: usize) -> Result<String, String> {
        let s = self.sections.get(i).ok_or("Unaccepted profile")?;
        Ok(step::revolve(&self.parts[i].id, i, s, s.origins[0]))
    }
    pub(crate) fn assemble(&self, files: &[String]) -> Result<String, String> {
        if self.pending().is_some() || files.len() != self.parts.len() {
            return Err("Incomplete carousel".into());
        }
        let mut solids = files.to_vec();
        let tool = &self.sections[4];
        for (i, &origin) in tool.origins.iter().enumerate().skip(1) {
            solids.push(step::revolve(
                &format!("{}_{}", self.parts[4].id, i + 1),
                4 + i,
                tool,
                origin,
            ));
        }
        Ok(step::bundle(&solids)?.replace("Forma rectangular solid", "Forma turned assembly"))
    }
    pub(crate) fn model(&self) -> Result<(String, Value), String> {
        if self.pending().is_some() {
            return Err("Incomplete carousel".into());
        }
        let mut assets = String::new();
        let mut bodies = String::new();
        let mut records = vec![];
        let (mut mass, mut load) = (0., 0.);
        for (i, (p, s)) in self.parts.iter().zip(&self.sections).enumerate() {
            assets.push_str(&s.mesh(i)?);
            let (density, rgb) = material(&p.material)?;
            let color = match (i, p.material.to_lowercase().as_str()) {
                (0, "steel") => "0.23 0.31 0.42",
                (3, "aluminum") => "0.09 0.47 0.57",
                _ => rgb,
            };
            let (vol, z, diag) = s.properties();
            let m = vol * 1e-9 * density;
            let [ix, iy, iz] = diag.map(|v| v * 1e-15 * density);
            if i == 2 {
                bodies.push_str(r#"<body name="rotor"><joint name="spindle" type="hinge" axis="0 0 1" range="-6.4 6.4"/>"#);
            }
            for &[x, y, h] in &s.origins {
                let n = records.len();
                let (u, v, w, c) = (x * 0.001, y * 0.001, h * 0.001, z * 0.001);
                mass += m;
                if i >= 2 {
                    load += iz + m * (u * u + v * v)
                }
                write!(bodies,r#"<body name="part_{n}" pos="{u} {v} {w}"><inertial pos="0 0 {c}" mass="{m}" diaginertia="{ix} {iy} {iz}"/><geom name="turn_{n}" type="mesh" mesh="turned_{i}" contype="0" conaffinity="0" rgba="{color} 1"/></body>"#).unwrap();
                records.push(json!({"id":p.id,"body":format!("part_{n}"),"role":ROLES[i],"material":p.material,
                    "density_kg_m3":density,"volume_mm3":vol,"mass_kg":m,"center_mm":[x,y,h],"center_of_mass_mm":[x,y,h+z],
                    "inertia_kg_m2":[ix,iy,iz],"geometry":"turned"}));
            }
        }
        let (kp, kv) = (1600. * load, 72. * load);
        let xml = format!(
            r#"<mujoco model="forma_carousel"><compiler angle="radian" inertiafromgeom="auto"/><option timestep="0.002"/><asset>{assets}</asset><worldbody>{bodies}</body></worldbody><actuator><position name="drive" joint="spindle" kp="{kp}" kv="{kv}" ctrllimited="true" ctrlrange="-6.4 6.4"/></actuator></mujoco>"#
        );
        Ok((
            xml,
            json!({"format":"forma.carousel-v1","motion":"carousel","parts":records,
            "mass_kg":mass,"moving_inertia_z_kg_m2":load,"kp":kp,"kv":kv,"fixture":"Fixed pedestal · ideal C axis",
            "density_source":"assumed nominal bulk densities","radial_clearance_mm":{"seat":SEAT_GAP,"journal":JOURNAL_GAP,"pilot":PILOT_GAP,"socket":SOCKET_GAP}}),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn machine() -> Carousel {
        let parts = [
            [230., 114.],
            [96., 38.],
            [104., 136.],
            [308., 58.],
            [46., 86.],
        ]
        .into_iter()
        .enumerate()
        .map(|(i, [d, h])| Component {
            id: ROLES[i].into(),
            material: "steel".into(),
            dimensions_mm: [d, d, h],
            assumptions: Value::Null,
            supports: if i == 0 {
                vec![]
            } else {
                vec![ROLES[i - 1].into()]
            },
        })
        .collect();
        Carousel::from_parts(parts, 8).unwrap()
    }
    #[test]
    fn turned_ring() {
        let mut a = machine();
        let mut files = vec![];
        while let Some(action) = a.pending() {
            let schema = &action["response_schema"];
            let k = schema["required"][0].as_str().unwrap();
            assert!(a.accept(&json!({(k):0})).is_err());
            assert_eq!(a.pending(), Some(action.clone()));
            a.accept(&json!({(k):schema["properties"][k]["enum"][1]}))
                .unwrap();
            files.push(a.step(files.len()).unwrap());
        }
        let file = a.assemble(&files).unwrap();
        assert_eq!(file.matches("=MANIFOLD_SOLID_BREP(").count(), 12);
        assert!(file.contains("CONICAL_SURFACE"));
        let (xml, report) = a.model().unwrap();
        assert_eq!(report["parts"].as_array().unwrap().len(), 12);
        assert_eq!(xml.matches("<mesh name=").count(), 5);
        let moving: f64 = report["parts"].as_array().unwrap()[2..]
            .iter()
            .map(|p| {
                let r2 = p["center_mm"][0].as_f64().unwrap().powi(2)
                    + p["center_mm"][1].as_f64().unwrap().powi(2);
                p["inertia_kg_m2"][2].as_f64().unwrap() + r2 * 1e-6 * p["mass_kg"].as_f64().unwrap()
            })
            .sum();
        assert!((moving - report["moving_inertia_z_kg_m2"].as_f64().unwrap()).abs() < 1e-12);
    }

    #[test]
    fn accepts_larger_twelve_station_pattern() {
        let mut parts = machine().parts;
        parts[3].dimensions_mm = [380., 380., 62.];
        let mut a = Carousel::from_parts(parts, 12).unwrap();
        let mut files = vec![];
        while let Some(action) = a.pending() {
            let schema = &action["response_schema"];
            let k = schema["required"][0].as_str().unwrap();
            a.accept(&json!({(k):schema["properties"][k]["enum"][0]}))
                .unwrap();
            files.push(a.step(files.len()).unwrap());
        }
        let file = a.assemble(&files).unwrap();
        assert_eq!(file.matches("=MANIFOLD_SOLID_BREP(").count(), 16);
        assert_eq!(a.sections[3].holes.len(), 12);
        assert!((a.sections[4].origins[0][0] - 144.4).abs() < 1e-9);
    }

    #[test]
    fn signed_integration_matches_annular_cylinder() {
        let s = Section {
            path: vec![[12., 0.], [12., 14.], [5., 14.], [5., 0.]],
            deck: None,
            holes: vec![],
            origins: vec![],
        };
        let (v, z, [ix, iy, iz]) = s.properties();
        let vol = PI * (144. - 25.) * 14.;
        assert!((v - vol).abs() < 1e-9 && (z - 7.).abs() < 1e-9);
        assert!((ix - vol * ((144. + 25.) / 4. + 196. / 12.)).abs() < 1e-8);
        assert_eq!(ix, iy);
        assert!((iz - vol * (144. + 25.) / 2.).abs() < 1e-8);
    }

    #[test]
    fn reject_incompatible_interfaces_before_committing_stock() {
        for (part, diameter, length) in [
            (1, 120., 38.),
            (2, 104., 54.),
            (2, 104., 230.),
            (4, 60., 86.),
            (4, 46., 20.),
        ] {
            let mut parts = machine().parts;
            parts[part].dimensions_mm = [diameter, diameter, length];
            assert!(Carousel::from_parts(parts, 8).is_err());
        }
    }
}
