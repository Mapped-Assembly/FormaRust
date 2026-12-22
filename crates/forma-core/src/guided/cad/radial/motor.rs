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

/// Build the zero-angle STEP, physical model and material inventory from one CAD tree.
pub fn build() -> Result<BTreeMap<String, String>, String> {
    let mut build = Build::default();
    let mut assets = String::new();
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
    let bearing = make(ring(4.5, 2.015, 3.), "bearing", DARK, STEEL)?;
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
    // Insulated winding packs are separated rounded loops. Pack count is
    // a display resolution, independent of the measured electrical constants.
    let mut bands = vec![];
    for (i, w) in [4.15, 4.85, 5.65, 6.5].into_iter().enumerate() {
        let h = 8.8 + w - 2.95;
        let profile = mill(
            blank(w, h, 0.88, 0.55 + (w - 2.95) / 2.),
            vec![blank(2.95, 8.8, 0.88, 0.55)],
        )?;
        bands.push(make(
            profile,
            "winding",
            if i % 2 == 0 {
                "0.92 0.38 0.12"
            } else {
                "0.83 0.29 0.08"
            },
            6350.,
        )?);
    }
    for i in 0..12 {
        let (x, y) = polar(i);
        let along = |r: f64| Placement {
            origin: [r * x, r * y, MID],
            axes: [[-y, x, 0.], Z, [x, y, 0.]],
        };
        fixed += &build.add(&tooth, &format!("tooth_{i}"), along(12.175), "");
        fixed += &build.add(&tip, &format!("tip_{i}"), around(x, y, MID), "");
        for j in 0..8 {
            fixed += &build.add(
                &bands[j / 2],
                &format!("coil_{i}_{j}"),
                along(8.91 + 0.98 * j as f64),
                "",
            );
        }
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
    let tail = make(block(28., 18.9, 1., 1.)?, "connector", PCB, 1850.)?;
    fixed += &build.add(
        &tail,
        "tab",
        Placement {
            origin: [0., -31.05, 16.2],
            ..axial(0.)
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
    let pin = make(block(0.65, 0.65, 5., 0.1)?, "connector", GILT, BRASS)?;
    for i in 0..8 {
        fixed += &build.add(
            &pin,
            &format!("pin_{i}"),
            Placement {
                origin: [(i as f64 - 3.5) * 2.5, -36., 19.2],
                ..axial(0.)
            },
            "",
        );
    }
    let sensor = make(block(2., 1.5, 0.9, 0.2)?, "electronics", DARK, 1800.)?;
    for (i, n) in [0, 4, 8].into_iter().enumerate() {
        let (x, y) = polar(n);
        fixed += &build.add(
            &sensor,
            &format!("hall_{i}"),
            Placement {
                origin: [19. * x, 19. * y, 15.25],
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
    let cad=json!({"reference":"maxon 339286","format":"forma.ec45-v1","drawing":"2019 EN p.263",
        "pole_pairs":drive::POLE_PAIRS,"inferred_slots":12,"radial_gap_mm":GAP_OUTER-GAP_INNER,
        "rotor_parts":rotor_count,"inertia_kg_m2":inertia,"parts":build.records,"assembly_sha256":sha(&step),"model_sha256":sha(&xml)}).to_string();
    Ok(BTreeMap::from([
        ("assembly.step".into(), step),
        ("model.xml".into(), xml),
        ("cad.json".into(), cad),
    ]))
}
