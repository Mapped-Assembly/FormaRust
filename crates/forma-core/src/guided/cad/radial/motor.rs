//! EC 45 flat, model 339286. Nominal installation geometry from maxon p. 263.
//! The internal construction is illustrative. See docs/ec45.md.
use super::*;
use std::f64::consts::PI;

pub mod drive;
const IRON: &str = "0.21 0.30 0.38";
const DARK: &str = "0.085 0.14 0.20";
const SILVER: &str = "0.67 0.76 0.83";
const GILT: &str = "0.95 0.66 0.24";
const PCB: &str = "0.045 0.36 0.29";
const NORTH: &str = "0.95 0.23 0.17";
const SOUTH: &str = "0.095 0.49 0.89";
const LAMINATION: f64 = 7500.;
const GAP_INNER: f64 = 18.1;
const GAP_OUTER: f64 = 18.5;
const MAGNETS: usize = 2 * drive::POLE_PAIRS;
const MID: f64 = 8.4;

fn axial(z: f64) -> Placement {
    Placement {
        origin: [0., 0., z],
        axes: [[1., 0., 0.], [0., 1., 0.], Z],
    }
}
fn ring(ro: f64, ri: f64, t: f64) -> Shape {
    turn(&[[ro, 0.], [ro, t], [ri, t], [ri, 0.]])
}
fn blank(w: f64, h: f64, t: f64, r: f64) -> Contour {
    Contour {
        x: 0.,
        y: 0.,
        w,
        h,
        r,
        bottom: -t * 0.5,
    }
}
fn mill(stock: Contour, cuts: Vec<Contour>) -> Result<Shape, String> {
    Ok(Shape::Mill(Profile::integrate(stock, cuts)?))
}
fn block(w: f64, h: f64, t: f64, r: f64) -> Result<Shape, String> {
    mill(blank(w, h, t, r), vec![])
}
fn sector(radius: f64, angle: f64, t: f64, base: f64, half_width: f64) -> Shape {
    Shape::Arc(arc::Blank {
        radius,
        half_angle: angle,
        length: t,
        back: vec![[base, half_width], [base, -half_width]],
    })
}
fn around(c: f64, s: f64, z: f64) -> Placement {
    Placement {
        origin: [0., 0., z],
        axes: [[c, s, 0.], [-s, c, 0.], Z],
    }
}
fn pole(i: usize) -> (f64, f64) {
    // Canonical azimuths for the sixteen alternating poles.
    let (s, c) = (2. * PI * i as f64 / MAGNETS as f64).sin_cos();
    let fix = |v: f64| (v * 1e14).round() / 1e14;
    (fix(c), fix(s))
}

const WIRE_R: f64 = 0.23;
const PITCH: f64 = 0.5;
const PASSES: usize = 15;
const LEAD: f64 = 1.95;
const ROOT: f64 = 8.65;
const OUTER: f64 = ROOT + (PASSES - 1) as f64 * PITCH;
const RAILS: [f64; 3] = [16.45, 17.21, 17.97];
const PINS: [usize; 3] = [6, 7, 3];

// Local axes are tangent, shaft and radial. Each return traverses the
// tooth diagonally, advancing one pitch without a splice or hidden seam.
fn conductor() -> Result<step::Wire, String> {
    let mut path = vec![[-LEAD, 14.55 - MID, ROOT]];
    for j in 0..PASSES {
        let r = ROOT + j as f64 * PITCH;
        path.extend([[-LEAD, -4.85, r], [LEAD, -4.85, r]]);
        if j + 1 < PASSES {
            path.extend([[LEAD, 4.85, r], [-LEAD, 4.85, r + PITCH]]);
        }
    }
    path.push([LEAD, 14.55 - MID, OUTER]);
    step::Wire::new(&path, Z, WIRE_R, 0.9)
}
fn wire_body(build: &mut Build, wire: &step::Wire, i: usize, pose: Placement) -> String {
    let name = format!("coil_{i}");
    build
        .solids
        .push(wire.step(&name, build.records.len(), pose));
    let (volume, center, tensor) = wire.properties();
    let density = 8960.;
    let mass = volume * density * 1e-9;
    let inertia = tensor.map(|row| row.map(|v| v * density * 1e-15));
    let phase = [0, 2, 1][i % 3];
    build.records.push(json!({"id":name,"role":"winding","phase":phase,
        "ends":["neutral",format!("tap_{i}")],"length_mm":volume/(PI*WIRE_R*WIRE_R),
        "origin_mm":pose.origin,"axes":pose.axes,"center_of_mass_mm":pose.point(center),
        "volume_mm3":volume,"density_kg_m3":density,"mass_kg":mass,"inertia_tensor_kg_m2":inertia}));
    let [a, b, _] = pose.axes[0];
    let [x, y, z] = center.map(|v| v * 0.001);
    let [[xx, xy, xz], [_, yy, yz], [_, _, zz]] = inertia;
    format!(
        r#"<body name="{name}" pos="0 0 {}" xyaxes="{a} {b} 0 0 0 1"><inertial pos="{x} {y} {z}" mass="{mass}" fullinertia="{xx} {yy} {zz} {xy} {xz} {yz}"/><geom name="viz_{name}" type="mesh" mesh="conductor" contype="0" conaffinity="0" rgba="0.89 0.38 0.12 1"/></body>"#,
        MID * 0.001
    )
}
fn xy(x: f64, y: f64, z: f64) -> Placement {
    Placement {
        origin: [x, y, z],
        ..axial(0.)
    }
}

/// Build the zero-angle STEP, physical model and material inventory from one CAD tree.
pub fn build() -> Result<BTreeMap<String, String>, String> {
    let mut build = Build::default();
    let wire = conductor()?;
    let mut assets = wire.mesh();
    let mut idx = 0;
    let mut make = |shape, role, color, density| {
        idx += 1;
        Prototype::new(shape, role, color, density, idx, &mut assets)
    };
    let mut rotor = String::new();
    let mut fixed = String::new();
    let shaft = make(plate(2., 34.1, 0., 0., None)?, "shaft", SILVER, STEEL)?;
    rotor += &build.add(&shaft, "shaft", axial(16.35), "");
    let bell = make(
        turn(&[
            [20.9, 0.],
            [21.4, 0.5],
            [21.4, 14.9],
            [21.1, 15.2],
            [20.2, 15.2],
            [20.2, 0.],
        ]),
        "rotor",
        IRON,
        STEEL,
    )?;
    rotor += &build.add(&bell, "bell", axial(0.), "");
    let carrier = make(
        turn(&[
            [20.2, 0.],
            [20.2, 1.2],
            [4., 1.2],
            [4., 2.2],
            [2., 2.2],
            [2., 0.],
        ]),
        "rotor",
        DARK,
        ALLOY,
    )?;
    rotor += &build.add(&carrier, "carrier", axial(0.), "");
    for (parity, color, role) in [(0, NORTH, "north"), (1, SOUTH, "south")] {
        let magnet = make(
            sector(20.2, 0.179, 10.8, GAP_OUTER, 3.24),
            role,
            color,
            7500.,
        )?;
        for i in (parity..MAGNETS).step_by(2) {
            let (x, y) = pole(i);
            rotor += &build.add(&magnet, &format!("pole_{i}"), around(x, y, MID), "");
        }
    }
    let rotor_count = build.records.len();
    // Rotor solids are centered about Z, including the off-axis magnet sectors
    // whose local Z axes are parallel to the shaft.
    let inertia: f64 = build
        .records
        .iter()
        .map(|p| {
            let m = p["mass_kg"].as_f64().unwrap();
            let c = &p["center_of_mass_mm"];
            p["principal_inertia_kg_m2"][2].as_f64().unwrap()
                + m * 1e-6 * (c[0].as_f64().unwrap().powi(2) + c[1].as_f64().unwrap().powi(2))
        })
        .sum();

    let housing = make(
        turn(&[
            [5.5, 2.6],
            [5.5, 14.7],
            [7.4, 14.7],
            [7.4, 15.7],
            [5.5, 15.7],
            [5.5, 16.7],
            [4.5, 16.7],
            [4.5, 2.6],
        ]),
        "support",
        SILVER,
        ALLOY,
    )?;
    fixed += &build.add(&housing, "support", axial(0.), "");
    let bearing = make(ring(4.5, 2., 3.), "bearing", DARK, STEEL)?;
    let track = make(ring(4.25, 2.5, 0.2), "bearing", GILT, BRASS)?;
    for (i, z) in [2.7, 13.4].into_iter().enumerate() {
        fixed += &build.add(&bearing, &format!("bearing_{i}"), axial(z), "");
        fixed += &build.add(&track, &format!("track_{i}"), axial(z + 3.), "");
    }
    let yoke = make(ring(8., 5.5, 8.6), "stator", IRON, LAMINATION)?;
    fixed += &build.add(&yoke, "yoke", axial(MID - 4.3), "");
    let tooth = make(block(2.8, 8.6, 8.35, 0.4)?, "stator", IRON, LAMINATION)?;
    let tip = make(
        sector(GAP_INNER, 0.221, 8.6, 16.35, 3.4),
        "stator",
        SILVER,
        LAMINATION,
    )?;
    // A lower lamination bridges the tangent roots and the yoke across a face.
    let web = make(ring(8.34, 5.5, 0.5), "stator", IRON, LAMINATION)?;
    fixed += &build.add(&web, "root_web", axial(3.6), "");
    let former = make(
        mill(
            blank(3.34, 9.14, 7.95, 0.77),
            vec![blank(2.8, 8.6, 7.95, 0.4)],
        )?,
        "insulator",
        DARK,
        1350.,
    )?;
    let neutral = make(ring(9.24, 8.50, 0.25), "neutral", GILT, 8960.)?;
    fixed += &build.add(&neutral, "neutral", axial(14.55), "");
    let feed = make(plate(0.22, 0.7, 0., 0., None)?, "terminal", GILT, 8960.)?;
    for (phase, radius) in RAILS.into_iter().enumerate() {
        let rail = make(ring(radius + 0.27, radius - 0.27, 0.2), "bus", GILT, 8960.)?;
        fixed += &build.add(&rail, &format!("rail_{phase}"), axial(15.5), "");
        let x = (PINS[phase] as f64 - 3.5) * 2.5;
        let y = -(radius * radius - x * x).sqrt();
        let trace = make(block(0.72, 36. + y + 0.8, 0.14, 0.28)?, "bus", GILT, 8960.)?;
        fixed += &build.add(
            &trace,
            &format!("trace_{phase}"),
            xy(x, (y - 36.) / 2., 15.33),
            "",
        );
        let riser = make(plate(0.22, 0.1, 0., 0., None)?, "bus", GILT, 8960.)?;
        fixed += &build.add(&riser, &format!("riser_{phase}"), xy(x, y, 15.45), "");
        let via = make(plate(0.25, 0.3, 0., 0., None)?, "bus", GILT, 8960.)?;
        fixed += &build.add(&via, &format!("via_{phase}"), xy(x, -36., 15.55), "");
    }
    for i in 0..12 {
        let (x, y) = polar(i);
        let along = |r: f64| Placement {
            origin: [r * x, r * y, MID],
            axes: [[-y, x, 0.], Z, [x, y, 0.]],
        };
        fixed += &build.add(&tooth, &format!("tooth_{i}"), along(12.175), "");
        fixed += &build.add(&tip, &format!("tip_{i}"), around(x, y, MID), "");
        fixed += &build.add(&former, &format!("former_{i}"), along(12.335), "");
        fixed += &wire_body(&mut build, &wire, i, along(0.));
        let radius = RAILS[[0, 2, 1][i % 3]];
        let reach = (radius * radius - LEAD * LEAD).sqrt();
        let pad = make(
            block(reach - OUTER + 0.8, 0.78, 0.25, 0.32)?,
            "terminal",
            GILT,
            8960.,
        )?;
        let at = |r: f64, z: f64| Placement {
            origin: [x * r - y * LEAD, y * r + x * LEAD, z],
            ..around(x, y, z)
        };
        fixed += &build.add(
            &pad,
            &format!("tap_{i}"),
            at((reach + OUTER) / 2., 14.675),
            "",
        );
        fixed += &build.add(&feed, &format!("feed_{i}"), at(reach, 15.15), "");
    }

    // Face with three M3 pilot holes on the 22 mm bolt circle. The board
    // behind it closes the 3.9 mm taps. Smooth bores omit thread helices.
    let board = make(plate(21.6, 1., 5.5, 0., None)?, "electronics", PCB, 1850.)?;
    fixed += &build.add(&board, "board", axial(16.2), "");
    let face = make(
        plate(21.6, 3.9, 2.15, 0., Some((3, 11., 1.25)))?,
        "mount",
        SILVER,
        ALLOY,
    )?;
    fixed += &build.add(&face, "flange", around(0., 1., 18.65), "");
    let pilot = make(
        turn(&[
            [6., 0.],
            [6., 2.9],
            [5.7, 3.2],
            [4.4, 3.2],
            [4.4, 2.9],
            [2.1, 2.9],
            [2.1, 0.],
        ]),
        "mount",
        IRON,
        STEEL,
    )?;
    fixed += &build.add(&pilot, "pilot", axial(20.6), "");
    let shield = make(ring(4.35, 2.1, 0.25), "mount", GILT, BRASS)?;
    fixed += &build.add(&shield, "shield", axial(23.5), "");
    // Simplified V1 eight-way header on a PCB tail.
    let bridge = make(block(15., 8., 0.30, 0.65)?, "connector", PCB, 1850.)?;
    fixed += &build.add(&bridge, "bridge", xy(0., -22.55, 15.55), "");
    let holes = (0..8)
        .map(|i| Contour {
            x: 4.95,
            y: (i as f64 - 3.5) * 2.5,
            ..blank(0.65, 0.65, 1., 0.325)
        })
        .collect();
    let tail = make(
        mill(blank(18.9, 28., 1., 1.), holes)?,
        "connector",
        PCB,
        1850.,
    )?;
    fixed += &build.add(
        &tail,
        "tab",
        Placement {
            origin: [0., -31.05, 16.2],
            ..around(0., -1., 0.)
        },
        "",
    );
    let plug = make(
        mill(blank(21., 7., 6., 0.7), vec![blank(19., 5., 6., 0.35)])?,
        "connector",
        DARK,
        1350.,
    )?;
    fixed += &build.add(
        &plug,
        "header",
        Placement {
            origin: [0., -36., 19.7],
            ..axial(0.)
        },
        "",
    );
    let pin = make(plate(0.325, 6., 0., 0., None)?, "connector", GILT, BRASS)?;
    for i in 0..8 {
        fixed += &build.add(
            &pin,
            &format!("pin_{i}"),
            Placement {
                origin: [(i as f64 - 3.5) * 2.5, -36., 18.7],
                ..axial(0.)
            },
            "",
        );
    }
    let sensor = make(block(1.4, 1.5, 0.9, 0.2)?, "electronics", DARK, 1800.)?;
    for (i, n) in [0, 4, 8].into_iter().enumerate() {
        let (x, y) = polar(n);
        fixed += &build.add(
            &sensor,
            &format!("hall_{i}"),
            Placement {
                origin: [19.25 * x, 19.25 * y, 15.25],
                ..around(x, y, 0.)
            },
            "",
        );
    }
    let xml = format!(
        r#"<mujoco model="ec45"><compiler angle="radian" fusestatic="true"/><option timestep="{}" gravity="0 0 0"/><asset>{assets}</asset><worldbody><body name="rotor"><joint type="hinge" name="shaft_joint" axis="0 0 1"/>{rotor}</body>{fixed}</worldbody></mujoco>"#,
        drive::DT
    );
    let step = step::bundle(&build.solids)?
        .replace("Forma rectangular solid", "Forma EC 45 reconstruction");
    let cad=json!({"reference":"maxon 339286","format":"forma.ec45-v2","wire_diameter_mm":2.*WIRE_R,"pitch_mm":PITCH,"phase_pin_indices":PINS,"drawing":"2019 EN p.263",
        "pole_pairs":drive::POLE_PAIRS,"inferred_slots":12,"radial_gap_mm":GAP_OUTER-GAP_INNER,
        "rotor_parts":rotor_count,"inertia_kg_m2":inertia,"parts":build.records,"assembly_sha256":sha(&step),"model_sha256":sha(&xml)}).to_string();
    Ok(BTreeMap::from([
        ("assembly.step".into(), step),
        ("model.xml".into(), xml),
        ("cad.json".into(), cad),
    ]))
}
