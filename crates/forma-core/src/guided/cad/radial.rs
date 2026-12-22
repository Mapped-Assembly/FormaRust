//! Phased radial cam rig. The springs and sliding contacts are passive.
//! The analytic support function is only an inspection reference.
use super::{
    catalog::cone_angle,
    profile::{Contour, Profile},
    step::{self, Placement},
    turning::Section,
    Point,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

mod arc;
pub mod motor;
pub mod pump;

const N: usize = 12;
const R: f64 = 48.;
const THROW: f64 = 5.;
const PITCH: f64 = 34.;
const Z: Point = [0., 0., 1.];
const STEEL: f64 = 7850.;
const BRASS: f64 = 8500.;
const ALLOY: f64 = 2700.;

fn polar(index: usize) -> (f64, f64) {
    let h = 3_f64.sqrt() / 2.;
    [
        (1., 0.),
        (h, 0.5),
        (0.5, h),
        (0., 1.),
        (-0.5, h),
        (-h, 0.5),
        (-1., 0.),
        (-h, -0.5),
        (-0.5, -h),
        (0., -1.),
        (0.5, -h),
        (h, -0.5),
    ][index % N]
}

enum Shape {
    Turn(Section),
    Mill(Profile),
    Arc(arc::Blank),
}
fn turn(path: &[[f64; 2]]) -> Shape {
    Shape::Turn(Section {
        path: path.to_vec(),
        deck: None,
        holes: vec![],
        origins: vec![[0.; 3]],
    })
}
fn plate(
    r: f64,
    t: f64,
    bore: f64,
    offset: f64,
    ring: Option<(usize, f64, f64)>,
) -> Result<Shape, String> {
    let disk = |x, y, r| Contour {
        x,
        y,
        w: 2. * r,
        h: 2. * r,
        r,
        bottom: -t / 2.,
    };
    let mut holes = vec![];
    if bore > 0. {
        holes.push(disk(offset, 0., bore));
    }
    if let Some((count, radius, hole)) = ring {
        for i in 0..count {
            let (x, y) = polar(i * N / count);
            holes.push(disk(x * radius, y * radius, hole));
        }
    }
    Ok(Shape::Mill(Profile::integrate(disk(0., 0., r), holes)?))
}

struct Prototype {
    shape: Shape,
    role: &'static str,
    color: &'static str,
    density: f64,
    mesh: String,
    volume: f64,
    center: Point,
    inertia: Point,
}
impl Prototype {
    fn new(
        shape: Shape,
        role: &'static str,
        color: &'static str,
        density: f64,
        index: usize,
        assets: &mut String,
    ) -> Result<Self, String> {
        let (volume, center, diag, mesh) = match &shape {
            Shape::Arc(p) => {
                assets.push_str(&p.mesh(index));
                let (v, x, i) = p.properties();
                (v, [x, 0., 0.], i, format!("blank_{index}"))
            }
            Shape::Turn(p) => {
                assets.push_str(&p.mesh(index)?);
                let (v, z, i) = p.properties();
                (v, [0., 0., z], i, format!("turned_{index}"))
            }
            Shape::Mill(p) => {
                assets.push_str(&p.mesh(index)?);
                // Circular through cuts mirrored about local X. The off-axis
                // hub bore shifts the first moment and the centroidal inertia.
                let x = -p
                    .cuts
                    .iter()
                    .map(|c| c.x * c.area() * (-2. * c.bottom))
                    .sum::<f64>()
                    / p.volume;
                let shift = p.volume * x * x;
                let [a, b, c] = p.inertia;
                (
                    p.volume,
                    [x, 0., 0.],
                    [a, b - shift, c - shift],
                    format!("profile_{index}"),
                )
            }
        };
        Ok(Self {
            shape,
            role,
            color,
            density,
            mesh,
            volume,
            center,
            inertia: diag.map(|v| v * density * 1e-15),
        })
    }
}

#[derive(Default)]
struct Build {
    records: Vec<Value>,
    solids: Vec<String>,
}
impl Build {
    // Both the analytic B-rep and the rigid body receive the same placement.
    fn add(&mut self, p: &Prototype, name: &str, pose: Placement, inside: &str) -> String {
        self.placed(p, name, pose, pose, inside)
    }
    fn placed(
        &mut self,
        p: &Prototype,
        name: &str,
        pose: Placement,
        local: Placement,
        inside: &str,
    ) -> String {
        let i = self.records.len();
        self.solids.push(match &p.shape {
            Shape::Arc(s) => s.step(name, i, pose),
            Shape::Turn(s) => step::placed_turning(name, i, s, [0.; 3], cone_angle, Some(pose)),
            Shape::Mill(m) => step::placed_profile(name, i, m, [0.; 3], Some(pose)),
        });
        let mass = p.volume * p.density * 1e-9;
        self.records.push(json!({"id":name,"role":p.role,"origin_mm":pose.origin,"axes":pose.axes,
            "center_of_mass_mm":pose.point(p.center),"volume_mm3":p.volume,"density_kg_m3":p.density,
            "mass_kg":mass,"principal_inertia_kg_m2":p.inertia}));
        let [x, y, z] = local.origin.map(|v| v * 0.001);
        let [a, b, c] = local.axes[0];
        let [d, e, f] = local.axes[1];
        let [u, v, w] = p.center.map(|v| v * 0.001);
        let [ix, iy, iz] = p.inertia;
        let mesh = &p.mesh;
        let color = p.color;
        format!(
            r#"<body name="{name}" pos="{x} {y} {z}" xyaxes="{a} {b} {c} {d} {e} {f}"><inertial pos="{u} {v} {w}" mass="{mass}" diaginertia="{ix} {iy} {iz}"/><geom name="viz_{name}" type="mesh" mesh="{mesh}" contype="0" conaffinity="0" rgba="{color} 1"/>{inside}</body>"#
        )
    }
}
fn sha(data: &str) -> String {
    format!("{:x}", Sha256::digest(data.as_bytes()))
}

/// Compile a home-pose STEP and a pinned Forma machine. Speed is the commanded
/// ramp in degrees per second, not a guarantee of actual spindle speed.
pub fn build(banks: usize, rate: u32, fault: &str) -> Result<BTreeMap<String, String>, String> {
    if !(1..=8).contains(&banks)
        || !(180..=3600).contains(&rate)
        || !["nominal", "weak", "missing", "limited"].contains(&fault)
    {
        return Err("Expected 1–8 banks, 180–3600 degrees/s and a supported fault mode".into());
    }
    let mut build = Build::default();
    let mut assets = String::new();
    let mut prototype = |shape, role, color, density, index| {
        Prototype::new(shape, role, color, density, index, &mut assets)
    };
    let length = PITCH * (banks - 1) as f64;
    let axle = prototype(
        turn(&[
            [16., -17.],
            [16., length + 13.],
            [14., length + 15.],
            [9., length + 15.],
            [9., -17.],
        ]),
        "shaft",
        "0.43 0.53 0.64",
        STEEL,
        0,
    )?;
    let cam = prototype(
        plate(R, 20., 16., -THROW, Some((6, 33., 7.)))?,
        "eccentric",
        "0.96 0.40 0.12",
        ALLOY,
        1,
    )?;
    let base = prototype(
        plate(108., 4., 34., 0., Some((12, 101., 3.)))?,
        "plate",
        "0.15 0.23 0.31",
        ALLOY,
        2,
    )?;
    let guide = prototype(
        turn(&[
            [11., 0.],
            [12.5, 1.5],
            [12.5, 5.],
            [9.5, 5.],
            [9.5, 11.],
            [11., 11.],
            [11., 13.],
            [9.5, 13.],
            [9.5, 19.],
            [11., 19.],
            [11., 21.],
            [9.5, 21.],
            [9.5, 27.],
            [12.5, 27.],
            [12.5, 30.5],
            [11., 32.],
            [6., 32.],
            [6., 0.],
        ]),
        "sleeve",
        "0.19 0.62 0.68",
        ALLOY,
        3,
    )?;
    let rod = prototype(
        turn(&[
            [5.8, 4.],
            [5.8, 58.],
            [7.8, 58.],
            [8.8, 59.],
            [8.8, 64.],
            [7.8, 65.],
            [3.5, 65.],
            [3.5, 4.],
        ]),
        "ram",
        "0.74 0.82 0.89",
        STEEL,
        4,
    )?;
    let shoe = prototype(
        plate(9., 4., 0., 0., None)?,
        "shoe",
        "0.98 0.68 0.25",
        BRASS,
        5,
    )?;
    let home = |x, y, z| Placement {
        origin: [x, y, z],
        axes: [[1., 0., 0.], [0., 1., 0.], Z],
    };
    let mut rotor = String::from(
        r#"<body name="drive"><joint name="spindle" type="hinge" axis="0 0 1" damping="0.015" armature="0.002"/>"#,
    );
    rotor.push_str(&build.add(&axle, "shaft", home(0., 0., 0.), ""));
    let mut bodies = String::new();
    let mut tests = vec![];
    let mut projections = vec![];
    let mut stations = vec![];
    for bank in 0..banks {
        let z = bank as f64 * PITCH;
        let (c, s) = polar(5 * bank);
        let layer = 1u32 << bank;
        let face = 1u32 << (bank + 8);
        // The sphere and cylinder have identical radial support at the
        // constrained shoe midplane. Collision categories isolate adjacent banks.
        let surface = format!(
            r#"<geom name="cam_{bank}" group="3" type="sphere" size="0.048" contype="{layer}" conaffinity="{face}"/>"#
        );
        let offset = Placement {
            origin: [THROW * c, THROW * s, z],
            axes: [[c, s, 0.], [-s, c, 0.], Z],
        };
        rotor.push_str(&build.add(&cam, &format!("wheel_{bank}"), offset, &surface));
        bodies.push_str(&build.add(&base, &format!("plate_{bank}"), home(0., 0., z - 14.5), ""));
        for n in 0..N {
            let i = bank * N + n;
            let (x, y) = polar(n);
            let (a, b) = polar(n + N * 4 - 5 * bank);
            let start = R + THROW * a;
            let at = |r: f64| Placement {
                origin: [x * r, y * r, z],
                axes: [[-y, x, 0.], Z, [x, y, 0.]],
            };
            bodies.push_str(&build.add(&guide, &format!("guide_{i}"), at(65.), ""));
            let preload = if i == 0 && fault == "weak" { 2.5 } else { 8. };
            let rest = -(preload + THROW * a) * 0.001;
            let (kind, mask) = if i == 0 && fault == "missing" {
                (0, 0)
            } else {
                (face, layer)
            };
            let joint = format!(
                r#"<joint name="slide_{i}" type="slide" axis="0 0 1" stiffness="850" damping="1.2" springref="{rest}"/><geom group="3" name="pad_{i}" type="box" size="0.007 0.004 0.002" pos="0 0 0.002" contype="{kind}" conaffinity="{mask}"/>"#
            );
            // Shoe is fixed to the moving rod. Emit world coordinates to STEP,
            // but the physical child must use the local assembly transform.
            let shoe_body = build.placed(
                &shoe,
                &format!("shoe_{i}"),
                at(start + 2.),
                home(0., 0., 2.),
                "",
            );
            bodies.push_str(&build.add(
                &rod,
                &format!("ram_{i}"),
                at(start),
                &(joint + &shoe_body),
            ));
            // Measure from the cam body center to the actual shoe face.
            // Allow 0.35 mm solver compliance and 0.10 mm separation.
            projections.push(
                json!({"body":format!("ram_{i}"),"reference":format!("wheel_{bank}"),
                "direction":[x,y,0.],"minimum_mm":R-0.35,"maximum_mm":R+0.1}),
            );
            stations.push(json!({"index":i,"bank":bank,"axis":[x,y],"phase":[a,b],"start_mm":start,"preload_mm":preload}));
            tests.push(json!({"observation":format!("geom:pad_{i}:normal_force_n"),"operator":"gte","value":0.1}));
        }
    }
    rotor.push_str("</body>");
    let torque = if fault == "limited" { 0.025 } else { 12. };
    let xml = format!(
        r#"<mujoco model="radial_drive"><compiler angle="radian" inertiafromgeom="auto"/><option timestep="0.001" integrator="implicitfast"/><default><geom condim="1" solref="0.003 1"/></default><asset>{assets}</asset><worldbody>{rotor}{bodies}</worldbody><actuator><position name="motor" joint="spindle" kp="100" kv="2" forcerange="-{torque} {torque}"/></actuator></mujoco>"#
    );
    let step =
        step::bundle(&build.solids)?.replace("Forma rectangular solid", "Forma radial cam drive");
    let cad=json!({"format":"forma.radial-v1","banks":banks,"rate":rate,"fault":fault,"torque_nm":torque,
        "cam_radius_mm":R,"eccentricity_mm":THROW,"stations":stations,"parts":build.records,"assembly_sha256":sha(&step)}).to_string();
    let mut files = BTreeMap::from([
        ("assembly.step".to_string(), step),
        ("model.xml".to_string(), xml),
        ("cad.json".to_string(), cad),
    ]);
    let artifacts: Vec<_> = files
        .iter()
        .map(|(path, data)| json!({"path":path,"sha256":sha(data)}))
        .collect();
    let def = json!({"machine_id":"radial","axes":[{"axis_id":"shaft","label":"Camshaft","unit":"degree","minimum":-1,"maximum":361,"neutral":0,"max_rate":rate}]});
    let cfg = json!({"format":"forma.mujoco-joints","version":1,"definition":def,"model":"model.xml","artifacts":artifacts,"physical_limits":null,
        "motion_limits":{"enforce_axis_bounds":true,"projections":projections},
        "bindings":{"shaft":{"joint":"spindle","actuator":"motor","control":"position"}}});
    let pin = sha(&cfg.to_string());
    let mut actions = vec![];
    let mut calls = vec![];
    for (name, target) in [("forward", 360), ("reverse", 0)] {
        actions.push(json!({"action_id":name,"handler":"move","parameters":{},"parameter_axes":{},
            "targets":{"shaft":target},"rates":{"shaft":rate},"tool_parameters":[],
            "completion":{"source":"simulated","positions":true,"tolerance":0.2,"conditions":tests,"dwell_s":0.08,"timeout_s":5}}));
        calls.push(json!({"action_id":name,"parameters":{}}));
    }
    files.insert("configuration.json".into(), cfg.to_string());
    files.insert("machine-package.json".into(),json!({"format":"forma.machine-package","version":1,"definition":def,"adapter":{"configuration_sha256":pin},"actions":actions}).to_string());
    files.insert("task.json".into(),json!({"format":"forma.native-runtime-task","version":1,"machine_id":"radial","configuration_sha256":pin,"actions":calls}).to_string());
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsupported_experiments_before_building() {
        for (banks, rate, mode) in [
            (0, 360, "nominal"),
            (9, 360, "nominal"),
            (2, 179, "nominal"),
            (2, 3601, "nominal"),
            (2, 360, "unknown"),
        ] {
            assert!(build(banks, rate, mode).is_err());
        }
    }

    #[test]
    fn rotated_banks_use_one_actuator_and_independent_contacts() {
        let files = build(2, 360, "nominal").unwrap();
        let cad: Value = serde_json::from_str(&files["cad.json"]).unwrap();
        assert_eq!(cad["parts"].as_array().unwrap().len(), 77);
        assert_eq!(cad["stations"].as_array().unwrap().len(), 24);
        assert_eq!(cad["assembly_sha256"], sha(&files["assembly.step"]));
        let xml = &files["model.xml"];
        assert_eq!(xml.matches("<position ").count(), 1);
        assert_eq!(xml.matches("type=\"slide\"").count(), 24);
        assert!(xml.contains("contype=\"2\" conaffinity=\"512\""));
        for station in cad["stations"].as_array().unwrap() {
            let i = station["index"].as_u64().unwrap();
            let bank = i as usize / N;
            let (x, y) = polar(i as usize);
            let (a, b) = polar(5 * bank);
            let radius = station["start_mm"].as_f64().unwrap();
            assert!((radius - R - THROW * (x * a + y * b)).abs() < 1e-10);
        }
    }

    #[test]
    fn preload_fault_changes_physics_pin_but_preserves_home_geometry() {
        let normal = build(1, 360, "nominal").unwrap();
        let weak = build(1, 360, "weak").unwrap();
        assert_eq!(normal["assembly.step"], weak["assembly.step"]);
        assert_ne!(normal["task.json"], weak["task.json"]);
        let rest = |xml: &str| {
            xml.split("springref=\"")
                .skip(1)
                .map(|s| s.split('"').next().unwrap().parse::<f64>().unwrap())
                .collect::<Vec<_>>()
        };
        let before = rest(&normal["model.xml"]);
        let after = rest(&weak["model.xml"]);
        assert_eq!(before.len(), N);
        assert_eq!(&before[1..], &after[1..]);
        assert!((after[0] - before[0] - 0.0055).abs() < 1e-12);
    }
}
