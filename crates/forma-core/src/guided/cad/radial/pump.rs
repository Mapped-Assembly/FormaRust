//! Bosch Rexroth PR4-1X/0,63-700WA01M01, drawing-based teaching model.
//! See docs/pr4.md for the distinction between interfaces and inferred cuts.
use super::*;
use std::f64::consts::PI;

const CASE: &str = "0.14 0.28 0.40";
const RIM: &str = "0.33 0.48 0.60";
const METAL: &str = "0.72 0.80 0.88";
const BRONZE: &str = "0.95 0.61 0.21";
const TEAL: &str = "0.08 0.65 0.63";
const HOT: &str = "0.99 0.33 0.11";
const IRON: f64 = 7200.;
const CAM: f64 = 15.;
const BORE: f64 = 8.;
const OUTPUT: f64 = 630.;
const E: f64 = OUTPUT / (6. * PI * (BORE / 2.) * (BORE / 2.));
const RPM: usize = 1450;

fn axial(z: f64) -> Placement {
    Placement {
        origin: [0., 0., z],
        axes: [[1., 0., 0.], [0., 1., 0.], Z],
    }
}
fn disk(x: f64, y: f64, r: f64, t: f64) -> Contour {
    Contour {
        x,
        y,
        w: 2. * r,
        h: 2. * r,
        r,
        bottom: -t / 2.,
    }
}
fn block(w: f64, h: f64, t: f64, r: f64, cuts: Vec<Contour>) -> Result<Shape, String> {
    Ok(Shape::Mill(Profile::integrate(
        Contour {
            x: 0.,
            y: 0.,
            w,
            h,
            r,
            bottom: -t / 2.,
        },
        cuts,
    )?))
}
fn annulus(outer: f64, inner: f64, t: f64) -> Shape {
    turn(&[[outer, 0.], [outer, t], [inner, t], [inner, 0.]])
}
fn cheek(half: f64) -> Shape {
    // The adjacent inserts extend from radius 38 to a recessed spot face at
    // radius 53. Both edges of each cheek follow their 14 mm half width.
    let (s, c) = half.sin_cos();
    let (x, y) = (38. * c + 14. * s, 38. * s - 14. * c);
    Shape::Arc(arc::Blank {
        radius: 55.,
        half_angle: half - (14_f64 / 55.).asin(),
        length: 38.,
        back: vec![[x, y], [x, -y]],
    })
}

/// Compile one minute at the catalog test speed. The motor is the only actuator.
pub fn build() -> Result<BTreeMap<String, String>, String> {
    let mut build = Build::default();
    let mut assets = String::new();
    let mut idx = 0;
    let mut make = |shape, role, color, density| {
        idx += 1;
        Prototype::new(shape, role, color, density, idx, &mut assets)
    };
    let mut fixed = String::new();
    let mut rotating = String::new();
    let mut sliding = String::new();
    let rear = make(plate(55., 11., 0., 0., None)?, "housing", CASE, IRON)?;
    fixed += &build.add(&rear, "rear", axial(5.5), "");
    let mut cuts = vec![disk(0., 0., 14., 10.)];
    let bolt = 31.5 / 2_f64.sqrt();
    for x in [-1., 1.] {
        for y in [-1., 1.] {
            cuts.push(disk(x * bolt, y * bolt, 2.5, 10.));
            cuts.push(disk(x * 28., y * 28., 4.8, 10.));
        }
    }
    let face = make(block(110., 110., 10., 55., cuts)?, "housing", RIM, IRON)?;
    fixed += &build.add(&face, "flange", axial(55.), "");
    let land = make(annulus(55., 14., 1.), "housing", CASE, IRON)?;
    fixed += &build.add(&land, "land", axial(49.), "");
    let cap = make(
        turn(&[[4.7, 0.], [4.7, 9.], [4.3, 9.4], [2., 9.4], [2., 0.]]),
        "fastener",
        METAL,
        STEEL,
    )?;
    for i in 0..4 {
        let pos = Placement {
            origin: [
                if i & 1 == 0 { -28. } else { 28. },
                if i & 2 == 0 { -28. } else { 28. },
                50.,
            ],
            ..axial(0.)
        };
        fixed += &build.add(&cap, &format!("socket_{i}"), pos, "");
    }
    let pilot = make(
        turn(&[[25., 0.], [25., 8.], [24., 9.], [12., 9.], [12., 0.]]),
        "register",
        METAL,
        STEEL,
    )?;
    fixed += &build.add(&pilot, "pilot", axial(60.), "");
    let seal = make(annulus(12., 7.1, 8.), "seal", CASE, IRON)?;
    fixed += &build.add(&seal, "seal", axial(60.), "");
    for (id, z, t) in [("journal_back", 11., 12.), ("journal_front", 37., 23.)] {
        let bearing = make(annulus(14., 7.04, t), "bearing", BRONZE, BRASS)?;
        fixed += &build.add(&bearing, id, axial(z), "");
    }
    for (half, angles) in [(PI / 3., [1, 5]), (PI / 6., [8, 10])] {
        let panel = make(cheek(half), "housing", CASE, IRON)?;
        for i in angles {
            let (x, y) = polar(i);
            let pose = Placement {
                origin: [0., 0., 30.],
                axes: [[x, y, 0.], [-y, x, 0.], Z],
            };
            fixed += &build.add(&panel, &format!("wall_{i}"), pose, "");
        }
    }
    // Local X runs along the shaft. S and P have different axial offsets.
    for (i, id, offset, r, depth) in [
        (3, "P", 0., 5.9, 12.),
        (9, "S", 8., 9.5, 14.),
        (7, "cap_l", 0., 9., 10.),
        (11, "cap_r", 0., 9., 10.),
    ] {
        let (x, y) = polar(i);
        let pose = Placement {
            origin: [45.5 * x, 45.5 * y, 30.],
            axes: [Z, [y, -x, 0.], [x, y, 0.]],
        };
        let boss = make(
            block(38., 28., 15., 0., vec![disk(offset, 0., r, 15.)])?,
            "housing",
            CASE,
            IRON,
        )?;
        fixed += &build.add(&boss, &format!("boss_{id}"), pose, "");
        let at = |d: f64| Placement {
            origin: [x * d, y * d, 30. + offset],
            ..pose
        };
        if i == 3 || i == 9 {
            let seat = make(
                annulus(r, if i == 3 { 2. } else { 6. }, 15. - depth),
                "port",
                if i == 3 { HOT } else { TEAL },
                STEEL,
            )?;
            fixed += &build.add(&seat, &format!("seat_{id}"), at(38.), "");
        } else {
            let plug = make(plate(r, 10., 0., 0., None)?, "plug", RIM, STEEL)?;
            let rim = make(annulus(r, 4., 4.5), "plug", METAL, STEEL)?;
            fixed += &build.add(&plug, &format!("plug_{id}"), at(43.), "");
            fixed += &build.add(&rim, &format!("rim_{id}"), at(48.), "");
        }
    }
    // Nominal cylindrical shaft with a chord seat for the exposed key.
    let shaft = make(plate(7., 62., 0., 0., None)?, "shaft", METAL, STEEL)?;
    rotating += &build.add(&shaft, "shaft", axial(43.), "");
    let chord = (49_f64 - 2.5 * 2.5).sqrt();
    let keyed = make(
        Shape::Arc(arc::Blank {
            radius: 7.,
            half_angle: PI - (2.5_f64 / 7.).asin(),
            length: 16.,
            back: vec![],
        }),
        "shaft",
        METAL,
        STEEL,
    )?;
    rotating += &build.add(
        &keyed,
        "key_seat",
        Placement {
            origin: [0., 0., 82.],
            axes: [[0., -1., 0.], [1., 0., 0.], Z],
        },
        "",
    );
    let tip = make(plate(7., 5., 0., 0., None)?, "shaft", METAL, STEEL)?;
    rotating += &build.add(&tip, "tip", axial(92.5), "");
    let key = make(
        block(5., 16., 9. - chord, 1., vec![])?,
        "key",
        BRONZE,
        STEEL,
    )?;
    rotating += &build.add(
        &key,
        "key",
        Placement {
            origin: [0., (chord + 9.) / 2., 82.],
            axes: [[-1., 0., 0.], Z, [0., 1., 0.]],
        },
        "",
    );
    let cam = make(plate(13.6, 12., 7., -E, None)?, "eccentric", HOT, STEEL)?;
    let race = make(annulus(CAM, 13.6, 12.), "race", BRONZE, STEEL)?;
    rotating += &build.add(
        &cam,
        "eccentric",
        Placement {
            origin: [E, 0., 30.],
            ..axial(0.)
        },
        r#"<geom group="3" name="cam" type="sphere" size="0.015" contype="1" conaffinity="2"/>"#,
    );
    rotating += &build.add(
        &race,
        "race",
        Placement {
            origin: [E, 0., 24.],
            ..axial(0.)
        },
        "",
    );
    let guide = make(
        turn(&[
            [7., 23.],
            [8., 24.],
            [8., 26.],
            [10., 26.],
            [10., 28.],
            [8., 28.],
            [8., 31.],
            [10., 31.],
            [10., 33.],
            [8., 33.],
            [8., 35.],
            [11., 35.],
            [11., 38.],
            [4.01, 38.],
            [4.01, 23.],
        ]),
        "cylinder",
        TEAL,
        STEEL,
    )?;
    let piston = make(
        plate(BORE / 2., 17.5, 0., 0., None)?,
        "piston",
        METAL,
        STEEL,
    )?;
    let shoe = make(plate(6., 2., 0., 0., None)?, "shoe", BRONZE, BRASS)?;
    let mut projections = vec![];
    let mut stations = vec![];
    for (i, n) in [3, 7, 11].into_iter().enumerate() {
        let (x, y) = polar(n);
        let at = |r: f64| Placement {
            origin: [x * r, y * r, 30.],
            axes: [[-y, x, 0.], Z, [x, y, 0.]],
        };
        fixed += &build.add(&guide, &format!("cylinder_{i}"), at(0.), "");
        let start = CAM + E * x;
        let rest = -(6. + E * x) * 0.001;
        let rod = build.placed(
            &piston,
            &format!("piston_{i}"),
            at(start + 10.75),
            axial(9.75),
            "",
        );
        let joint = format!(
            r#"<joint name="slide_{i}" type="slide" axis="0 0 1" stiffness="2000" damping="1" springref="{rest}"/><geom name="pad_{i}" group="3" type="box" size="0.004 0.004 0.001" contype="2" conaffinity="1"/>{rod}"#
        );
        sliding += &build.add(&shoe, &format!("shoe_{i}"), at(start + 1.), &joint);
        stations.push(json!({"axis":[x,y],"start_mm":start}));
        projections.push(json!({"body":format!("shoe_{i}"),"reference":"eccentric","direction":[x,y,0.],"minimum_mm":CAM+1.-0.04,"maximum_mm":CAM+1.+0.02}));
    }
    let xml = format!(
        r#"<mujoco model="pr4"><compiler angle="radian" inertiafromgeom="auto"/><option timestep="0.000125" integrator="implicitfast" gravity="0 0 0"/><default><geom condim="1" solref="0.0003 1" solimp="0.93 0.999 0.0001"/></default><asset>{assets}</asset><worldbody><body name="drive"><joint name="spindle" type="hinge" axis="0 0 1" armature="0.0001" damping="0.001"/>{rotating}</body>{sliding}{fixed}</worldbody><actuator><position name="motor" joint="spindle" kp="300" kv="0.45" forcerange="-10 10"/></actuator></mujoco>"#
    );
    let step =
        step::bundle(&build.solids)?.replace("Forma rectangular solid", "Forma PR4 reconstruction");
    let cad=json!({"format":"forma.pr4-v1","reference":"R900345609","drawing":"RA 11260/08.2017 pp. 3–6","rpm":RPM,
        "nominal_mm3_rev":OUTPUT,"assumed_piston_mm":BORE,"derived_eccentricity_mm":E,"cam_radius_mm":CAM,
        "stations":stations,"parts":build.records,"assembly_sha256":sha(&step)}).to_string();
    let mut files = BTreeMap::from([
        ("assembly.step".to_string(), step),
        ("model.xml".to_string(), xml),
        ("cad.json".to_string(), cad),
    ]);
    let artifacts: Vec<_> = files
        .iter()
        .map(|(path, data)| json!({"path":path,"sha256":sha(data)}))
        .collect();
    let rate = RPM * 6;
    let target = RPM * 360;
    let def = json!({"machine_id":"pr4","axes":[{"axis_id":"shaft","label":"Drive","unit":"degree","minimum":-1,"maximum":target+2,"neutral":0,"max_rate":rate}]});
    let cfg=json!({"format":"forma.mujoco-joints","version":1,"definition":def,"model":"model.xml","artifacts":artifacts,"physical_limits":null,
        "motion_limits":{"enforce_axis_bounds":true,"projections":projections},
        "bindings":{"shaft":{"joint":"spindle","actuator":"motor","control":"position"}}}).to_string();
    let pin = sha(&cfg);
    let action = json!({"action_id":"pump","handler":"move","parameters":{},"parameter_axes":{},"targets":{"shaft":target},"rates":{"shaft":rate},"tool_parameters":[],
        "completion":{"source":"simulated","positions":true,"tolerance":0.2,"conditions":[],"dwell_s":0.02,"timeout_s":61}});
    files.insert("configuration.json".into(), cfg);
    files.insert("machine-package.json".into(),json!({"format":"forma.machine-package","version":1,"definition":def,"adapter":{"configuration_sha256":pin},"actions":[action]}).to_string());
    files.insert("task.json".into(),json!({"format":"forma.native-runtime-task","version":1,"machine_id":"pr4","configuration_sha256":pin,"actions":[{"action_id":"pump","parameters":{}}]}).to_string());
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_and_motion_envelope() {
        let files = build().unwrap();
        let cad: Value = serde_json::from_str(&files["cad.json"]).unwrap();
        assert_eq!(cad["assembly_sha256"], sha(&files["assembly.step"]));
        assert_eq!(files["model.xml"].matches("<position ").count(), 1);
        let stations = cad["stations"].as_array().unwrap();
        assert_eq!(stations.len(), 3);
        for i in 0..3 {
            let dot: f64 = (0..2)
                .map(|j| {
                    stations[i]["axis"][j].as_f64().unwrap()
                        * stations[(i + 1) % 3]["axis"][j].as_f64().unwrap()
                })
                .sum();
            assert!((dot + 0.5).abs() < 1e-12);
        }
        let e = cad["derived_eccentricity_mm"].as_f64().unwrap();
        assert!((3. * PI * 16. * 2. * e - 630.).abs() < 1e-9);
        assert!(CAM + e + 2. < 23. && CAM + e + 19.5 < 38. && CAM - e + 19.5 > 23.);
    }
}
