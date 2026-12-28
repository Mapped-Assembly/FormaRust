//! Parametric mechanism and enclosure programs. All dimensions in mm.
use super::*;
use kernel::{Layer, Solid};
use std::f64::consts::{PI, TAU};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Program {
    SpurGearPair {
        driver_ref: String,
        driven_ref: String,
        driver_teeth: u32,
        driven_teeth: u32,
        module_mm: f64,
        pressure_angle_deg: f64,
        face_width_mm: f64,
        bore_diameter_mm: f64,
        backlash_mm: f64,
        cycle_seconds: f64,
    },
    PrintInPlaceHinge {
        fixed_ref: String,
        moving_ref: String,
        hinge_length_mm: f64,
        barrel_diameter_mm: f64,
        pin_diameter_mm: f64,
        radial_clearance_mm: f64,
        axial_clearance_mm: f64,
        wall_thickness_mm: f64,
        leaf_width_mm: f64,
        leaf_thickness_mm: f64,
        travel_deg: f64,
        stop_thickness_mm: f64,
    },
    MonolithicFlexureHinge {
        fixed_ref: String,
        moving_ref: String,
        flexure_thickness_mm: f64,
        flexure_width_mm: f64,
        flexure_length_mm: f64,
        rigid_body_length_mm: f64,
        rigid_body_width_mm: f64,
        rigid_body_thickness_mm: f64,
        bend_direction: Direction,
        nominal_travel_deg: f64,
        preview_samples: usize,
        young_mpa: f64,
        load_n: f64,
    },
    HardwareIr {
        size_mm: P,
        wall_mm: f64,
        component_placements: Vec<Placement>,
    },
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Direction {
    PositiveZ,
    NegativeZ,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Placement {
    ref_des: String,
    position_mm: P,
    size_mm: P,
    rz_deg: f64,
}

type Parts = Vec<(String, Solid)>;
fn rect([x, y, z]: P, [w, d, h]: P) -> R<Solid> {
    let p = profiles::sketch(&Kind::Rectangle {
        x,
        y,
        width: w,
        height: d,
    })?;
    let mut s = Solid::extrude(kernel::polygon(&p), h)?;
    s.origin[2] = z - h / 2.;
    Ok(s)
}
fn cylinder(r: f64, lo: f64, hi: f64) -> R<Solid> {
    positive(r)?;
    Solid::new(vec![Layer {
        lo,
        hi,
        loops: vec![kernel::circle(r, true)],
    }])
}
fn valid_ref(k: &str) -> bool {
    (1..=64).contains(&k.len())
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}
fn distinct(a: &str, b: &str) -> R<()> {
    if a == b || !valid_ref(a) || !valid_ref(b) {
        return Err("Invalid or repeated reference".into());
    }
    Ok(())
}

struct Gear {
    module: f64,
    alpha: f64,
    width: f64,
    bore: f64,
    backlash: f64,
}
impl Gear {
    // Preserve the benchmark's 12 radial flank intervals and six chords
    // across each tip and root. The bore stays circular.
    fn make(&self, n: u32, x: f64, phase: f64) -> R<Solid> {
        let pitch = self.module * n as f64 / 2.;
        let root = pitch - 1.25 * self.module;
        let tip = pitch + self.module;
        let base = pitch * self.alpha.cos();
        let start = base.max(root);
        if self.bore >= root - self.module {
            return Err("Insufficient root wall".into());
        }
        let half = |r: f64| {
            let phi = (base / r).min(1.).acos();
            PI / (2. * n as f64) - self.backlash / (4. * pitch) + self.alpha.tan()
                - self.alpha
                - phi.tan()
                + phi
        };
        let a = half(start);
        let b = half(tip);
        let step = TAU / n as f64;
        if b <= 0. || a >= step / 2. {
            return Err("Invalid tooth span".into());
        }
        let mut points = vec![];
        for i in 0..n {
            let mut push = |r: f64, t: f64| {
                let (s, c) = (phase + step * i as f64 + t).sin_cos();
                points.push([r * c, r * s, 0.]);
            };
            if start - root > EPS {
                push(root, -a)
            }
            let radius = |k| start + (tip - start) * k as f64 / 12.;
            for k in 0..=12 {
                let r = radius(k);
                push(r, -half(r))
            }
            for k in 1..6 {
                push(tip, -b + 2. * b * k as f64 / 6.)
            }
            for k in (0..=12).rev() {
                let r = radius(k);
                push(r, half(r))
            }
            if start - root > EPS {
                push(root, a)
            }
            for k in 1..6 {
                push(root, a + (step - 2. * a) * k as f64 / 6.)
            }
        }
        // Generated radial order guarantees a simple outer loop. The
        // general imported-profile limit stays at 600 untrusted edges.
        let mut loops = vec![kernel::polygon(&points)];
        if self.bore > 0. {
            loops.push(kernel::circle(self.bore, false))
        }
        Ok(Solid {
            layers: vec![Layer {
                lo: -self.width / 2.,
                hi: self.width / 2.,
                loops,
            }],
            axes: BASIS,
            origin: [x, 0., 0.],
        })
    }
}

fn hardware(size: P, t: f64, placements: Vec<Placement>) -> R<(Parts, Value)> {
    let [w, d, h] = size;
    positive(t)?;
    if placements.is_empty() || placements.len() > 31 || h <= t {
        return Err("Invalid enclosure".into());
    }
    let tray = rect([0.; 3], size)?
        .boolean(&rect([0., 0., t], [w - 2. * t, d - 2. * t, h])?, Mode::Cut)?;
    let mut parts: Parts = vec![("enclosure".into(), tray)];
    let mut stages = vec![json!({"install":"enclosure"})];
    for p in placements {
        let [x, y, z] = p.position_mm;
        let [a, b, c] = p.size_mm;
        let axes = BASIS.map(|v| {
            rotate(
                v,
                Pose {
                    yaw: p.rz_deg,
                    ..Default::default()
                },
            )
        });
        let half = |i: usize| (a * axes[0][i].abs() + b * axes[1][i].abs()) / 2.;
        if w / 2. - t - x.abs() - half(0) < 0.1
            || d / 2. - t - y.abs() - half(1) < 0.1
            || z - c / 2. < t - h / 2. - EPS
            || z + c / 2. > h / 2. + EPS
        {
            return Err("Component outside tray clearance".into());
        }
        let mut body = rect([0.; 3], p.size_mm)?;
        body.align(axes, p.position_mm);
        for (key, other) in &parts {
            distinct(key, &p.ref_des)?;
            if key == "enclosure" {
                continue;
            }
            // Separating axes for the complete vertical insertion sweep.
            let gap = |n: P| {
                let extent = |s: &Solid| {
                    s.layers[0].loops[0]
                        .iter()
                        .map(|e| dot(map(s.axes, e.a), n).abs())
                        .fold(0., f64::max)
                };
                dot(sub(body.origin, other.origin), n).abs() - extent(&body) - extent(other)
            };
            if other.origin[2] + other.layers[0].hi > z - c / 2. + EPS
                && [axes[0], axes[1], other.axes[0], other.axes[1]]
                    .into_iter()
                    .all(|n| gap(n) < 0.1)
            {
                return Err("Blocked insertion".into());
            }
        }
        stages
            .push(json!({"install":p.ref_des,"from_mm":[x,y,h/2.+c/2.+1.],"to_mm":p.position_mm}));
        parts.push((p.ref_des, body));
    }
    Ok((parts, json!({"stages":stages})))
}

impl Program {
    fn build(self) -> R<(Parts, Value)> {
        match self {
            Self::HardwareIr {
                size_mm,
                wall_mm,
                component_placements,
            } => hardware(size_mm, wall_mm, component_placements),
            Self::SpurGearPair {
                driver_ref,
                driven_ref,
                driver_teeth: a,
                driven_teeth: b,
                module_mm: m,
                pressure_angle_deg: angle,
                face_width_mm: w,
                bore_diameter_mm: bore,
                backlash_mm: lash,
                cycle_seconds: period,
            } => {
                distinct(&driver_ref, &driven_ref)?;
                if ![a, b].into_iter().all(|n| (18..=120).contains(&n))
                    || !(0.5..=5.).contains(&m)
                    || !(20. ..=25.).contains(&angle)
                    || !(0.001..=50.).contains(&w)
                    || bore < 0.
                    || (bore > 0. && bore < 0.002)
                    || !(0. ..m * 0.2).contains(&lash)
                    || !(1. ..=60.).contains(&period)
                {
                    return Err("Invalid gear parameters".into());
                }
                let gear = Gear {
                    module: m,
                    alpha: angle.to_radians(),
                    width: w,
                    bore: bore / 2.,
                    backlash: lash,
                };
                let distance = m * (a + b) as f64 / 2.;
                let phase = PI - PI / b as f64;
                let parts = vec![
                    (driver_ref.clone(), gear.make(a, -distance / 2., 0.)?),
                    (driven_ref.clone(), gear.make(b, distance / 2., phase)?),
                ];
                let (mut g, mut r) = (a, b);
                while r != 0 {
                    (g, r) = (r, g % r)
                }
                let ratio = -(a as f64) / b as f64;
                let turns = b / g;
                let count = 360.max(120 * turns.max(a / g));
                let samples: Vec<_> = (0..=count)
                    .map(|i| {
                        let t = i as f64 / count as f64;
                        let q = TAU * t * turns as f64;
                        [period * t, q, q * ratio]
                    })
                    .collect();
                Ok((
                    parts,
                    json!({"axis":[0,0,1],"driver":driver_ref,"driven":driven_ref,"center_distance_mm":distance,"phase_rad":phase,"ratio":ratio,"time_driver_driven_rad":samples}),
                ))
            }
            Self::MonolithicFlexureHinge {
                fixed_ref,
                moving_ref,
                flexure_thickness_mm: t,
                flexure_width_mm: w,
                flexure_length_mm: l,
                rigid_body_length_mm: a,
                rigid_body_width_mm: b,
                rigid_body_thickness_mm: c,
                bend_direction,
                nominal_travel_deg,
                preview_samples,
                young_mpa: e,
                load_n: f,
            } => {
                distinct(&fixed_ref, &moving_ref)?;
                for v in [t, w, l, a, b, c, e, nominal_travel_deg] {
                    positive(v)?
                }
                if t >= c
                    || w > b
                    || l <= 2.
                    || a <= 5.
                    || nominal_travel_deg > 60.
                    || !(3..=201).contains(&preview_samples)
                    || f < 0.
                {
                    return Err("Invalid flexure".into());
                }
                let overlap = (l * 0.12).clamp(0.5, 1.5);
                let span = l - 2. * overlap;
                let mut body = rect([0.; 3], [l + 2. * overlap, w, t])?;
                for sign in [-1., 1.] {
                    body = body.boolean(
                        &rect([sign * (span + a) / 2., 0., 0.], [a, b, c])?,
                        Mode::Union,
                    )?
                }
                let sign = if matches!(bend_direction, Direction::PositiveZ) {
                    1.
                } else {
                    -1.
                };
                let stiffness = e * w * t.powi(3) / (4. * span.powi(3));
                let delta = sign * f / stiffness;
                if delta.abs() > span * 0.1 {
                    return Err("Outside small deflection model".into());
                }
                let samples: Vec<_> = (0..preview_samples)
                    .map(|i| {
                        let q = nominal_travel_deg.to_radians() * i as f64
                            / (preview_samples - 1) as f64;
                        [0., -sign * (q / 2.).sin(), 0., (q / 2.).cos()]
                    })
                    .collect();
                Ok((
                    vec![("flexure".into(), body)],
                    json!({"fixed":fixed_ref,"moving":moving_ref,"preview_xyzw":samples,"span_mm":span,"stiffness_n_mm":stiffness,"deflection_mm":delta,"root_stress_mpa":6.*f*span/(w*t*t)}),
                ))
            }
            Self::PrintInPlaceHinge {
                fixed_ref,
                moving_ref,
                hinge_length_mm: l,
                barrel_diameter_mm: diam,
                pin_diameter_mm: pin,
                radial_clearance_mm: r,
                axial_clearance_mm: g,
                wall_thickness_mm: t,
                leaf_width_mm: w,
                leaf_thickness_mm: h,
                travel_deg,
                stop_thickness_mm: s,
            } => {
                distinct(&fixed_ref, &moving_ref)?;
                for v in [l, diam, pin, r, g, t, w, h, travel_deg, s] {
                    positive(v)?
                }
                let (p, b) = (pin / 2., diam / 2.);
                let hole = p + r;
                let outer = hole + t;
                let cap = (b - r).min(p + (2. * r).max(0.8));
                let end = l / 2.;
                let mid = (l - 2. * g) / 4.;
                let land = b + r + s;
                if outer > b
                    || cap <= hole
                    || mid < 3.
                    || w <= land + s
                    || h >= outer
                    || travel_deg > 150.
                {
                    return Err("Invalid hinge clearance or retention".into());
                }
                // Keep full-length leaf roots outside the opposing barrel.
                // Bridges enter only the knuckles belonging to this leaf.
                let leaf = |sign: f64| -> R<Solid> {
                    let start = b + r;
                    let base = rect([sign * (start + w) / 2., 0., 0.], [w - start, h, l])?;
                    base.boolean(
                        &rect([sign * land, s / 2., 0.], [s, h + s, l.min(10.)])?,
                        Mode::Union,
                    )
                };
                let bridge = |side: f64, lo: f64, hi: f64| {
                    rect([side * land / 2., 0., (hi + lo) / 2.], [land, h, hi - lo])
                };
                let mut fixed = leaf(-1.)?;
                for (lo, hi) in [(-end, -mid - g), (mid + g, end)] {
                    let boss = cylinder(outer, lo, hi)?
                        .boolean(&bridge(-1., lo, hi)?, Mode::Union)?
                        .boolean(&cylinder(hole, lo, hi)?, Mode::Cut)?;
                    fixed = fixed.boolean(&boss, Mode::Union)?;
                }
                let mut moving = leaf(1.)?
                    .boolean(&bridge(1., -mid, mid)?, Mode::Union)?
                    .boolean(&cylinder(b, -mid, mid)?, Mode::Union)?;
                let tip = end + g + t.max(1.2);
                moving = moving.boolean(&cylinder(p, -tip, tip)?, Mode::Union)?;
                for (lo, hi) in [(-tip, -end - g), (end + g, tip)] {
                    moving = moving.boolean(&cylinder(cap, lo, hi)?, Mode::Union)?
                }
                let axes = [BASIS[1], BASIS[2], BASIS[0]];
                fixed.align(axes, [0.; 3]);
                moving.align(axes, [0.; 3]);
                let mut samples = vec![];
                for i in 0..=travel_deg.ceil() as usize {
                    let q = travel_deg.min(i as f64);
                    let mut placed = moving.clone();
                    placed.align(
                        BASIS.map(|v| {
                            rotate(
                                v,
                                Pose {
                                    roll: q,
                                    ..Default::default()
                                },
                            )
                        }),
                        [0.; 3],
                    );
                    match fixed.boolean(&placed, Mode::Intersect) {
                        Err(e) if e == "Boolean has no solid volume" => (),
                        Err(e) => return Err(e),
                        Ok(_) => return Err(format!("Hinge interference at {q} degrees")),
                    }
                    samples.push(q.to_radians());
                }
                Ok((
                    vec![(fixed_ref.clone(), fixed), (moving_ref.clone(), moving)],
                    json!({"fixed":fixed_ref,"moving":moving_ref,"axis":[1,0,0],"angles_rad":samples,"radial_mm":hole-p,"axial_mm":g,"retention_mm":cap-hole}),
                ))
            }
        }
    }
}

/// Generate a reproducible multi-solid STEP and editable source with motion or stage data.
pub fn generate(input: &[u8]) -> R<(String, Value)> {
    let source: Value = serde_json::from_slice(input).map_err(|e| e.to_string())?;
    limits(&source)?;
    let program: Program = serde_json::from_slice(input).map_err(|e| e.to_string())?;
    let (parts, behavior) = program.build()?;
    let empty = vec![];
    let shapes: Vec<_> = parts
        .iter()
        .enumerate()
        .map(|(i, (_, s))| (i as Id + 1, &empty, Some(s), None, None))
        .collect();
    let step = crate::guided::cad::step::mixed(&shapes)?;
    let bodies: Vec<_> = parts
        .iter()
        .enumerate()
        .map(|(i, (id, s))| {
            json!({"ref":id,"step_part":i+1,"volume_mm3":s.volume(),
              "origin":s.origin,"axes":s.axes,"layers":s.layers})
        })
        .collect();
    Ok((
        step,
        json!({"source":source,"bodies":bodies,"behavior":behavior}),
    ))
}
