//! Single-feature, dimension-driven solids. Only the display uses chords.
use super::*;
use crate::guided::cad::step::{self, rotary::Surface};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Geometry {
    origin: P,
    axis: P,
    operation: Operation,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    CreateSphere {
        radius: f64,
    },
    CreateCone {
        radius1: f64,
        radius2: f64,
        height: f64,
    },
    CreateTorus {
        major_radius: f64,
        minor_radius: f64,
    },
    Shell {
        size: P,
        thickness: f64,
        remove: End,
    },
    Draft {
        size: P,
        angle: f64,
        neutral_z: f64,
    },
    OffsetShape {
        size: P,
        distance: f64,
    },
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum End {
    Top,
    Bottom,
    Both,
}

pub(super) struct Built {
    pub mesh: Mesh,
    pub volume: f64,
    pub bounds: [P; 2],
    pub step: String,
}

fn dimension(x: f64) -> R<()> {
    if !(0.001..=10000.).contains(&x) {
        return Err("Invalid or collapsed dimension".into());
    }
    Ok(())
}

impl Geometry {
    pub fn build(&self) -> R<Built> {
        use Operation::*;
        positive(norm(self.axis))?;
        let z = unit(self.axis);
        let x = unit(cross(if z[1].abs() < 0.9 { BASIS[1] } else { BASIS[0] }, z));
        let axes = [x, cross(z, x), z];
        let world = |p| add(self.origin, map(axes, p));
        let mut mesh = vec![];
        let mut sections = None;
        let mut rotary = None;
        let mut bounds_exact = None;
        let volume = match self.operation {
            CreateSphere { radius: r } => {
                dimension(r)?;
                rotary = Some(Surface::Sphere(r));
                bounds_exact = Some([sub(self.origin, [r; 3]), add(self.origin, [r; 3])]);
                4. * PI * r.powi(3) / 3.
            }
            CreateTorus {
                major_radius: a,
                minor_radius: b,
            } => {
                dimension(a)?;
                dimension(b)?;
                dimension(a - b)?;
                rotary = Some(Surface::Torus(a, b));
                let half = z.map(|v| a * (1. - v * v).max(0.).sqrt() + b);
                bounds_exact = Some([sub(self.origin, half), add(self.origin, half)]);
                2. * PI * PI * a * b * b
            }
            CreateCone {
                radius1: a,
                radius2: b,
                height: h,
            } => {
                for r in [a, b] {
                    if r != 0. {
                        dimension(r)?
                    }
                }
                dimension(h)?;
                dimension((a - b).abs())?;
                rotary = Some(Surface::Cone(a, b, h));
                let end = world([0., 0., h]);
                let radial = z.map(|v| (1. - v * v).max(0.).sqrt());
                bounds_exact = Some([-1., 1.].map(|sign| {
                    std::array::from_fn(|i| {
                        sign * (sign * self.origin[i] + a * radial[i])
                            .max(sign * end[i] + b * radial[i])
                    })
                }));
                PI * h * (a * a + a * b + b * b) / 3.
            }
            Shell { size, .. } | Draft { size, .. } | OffsetShape { size, .. } => {
                for d in size {
                    dimension(d)?
                }
                let [w, d, h] = size;
                let rect = |inset: f64, height: f64| -> R<Face> {
                    let (a, b) = (w / 2. - inset, d / 2. - inset);
                    dimension(2. * a)?;
                    dimension(2. * b)?;
                    Ok(vec![
                        [-a, -b, height],
                        [a, -b, height],
                        [a, b, height],
                        [-a, b, height],
                    ])
                };
                match self.operation {
                    Shell {
                        thickness: t,
                        remove,
                        ..
                    } => {
                        dimension(t)?;
                        let lo = if matches!(remove, End::Top) { t } else { 0. };
                        let hi = if matches!(remove, End::Bottom) {
                            h - t
                        } else {
                            h
                        };
                        dimension(hi - lo)?;
                        if t >= h {
                            return Err("Wall exceeds height".into());
                        }
                        let outer = kernel::Solid::extrude(kernel::polygon(&rect(0., 0.)?), h)?;
                        let mut tool =
                            kernel::Solid::extrude(kernel::polygon(&rect(t, 0.)?), hi - lo)?;
                        tool.origin[2] = lo;
                        sections = Some(outer.boolean(&tool, Mode::Cut)?);
                        w * d * h - (w - 2. * t) * (d - 2. * t) * (hi - lo)
                    }
                    OffsetShape { distance: t, .. } => {
                        dimension(t.abs())?;
                        dimension(h + 2. * t)?;
                        let mut stock =
                            kernel::Solid::extrude(kernel::polygon(&rect(-t, 0.)?), h + 2. * t)?;
                        stock.origin[2] = -t;
                        sections = Some(stock);
                        (w + 2. * t) * (d + 2. * t) * (h + 2. * t)
                    }
                    Draft {
                        angle, neutral_z, ..
                    } => {
                        if angle.abs() >= 90. || !(0.0..=h).contains(&neutral_z) {
                            return Err("Invalid draft plane or angle".into());
                        }
                        let slope = angle.to_radians().tan();
                        let inset = |v: f64| (v - neutral_z) * slope;
                        mesh = profiles::skin(&[rect(inset(0.), 0.)?, rect(inset(h), h)?])?;
                        let area = |v| (w - 2. * inset(v)) * (d - 2. * inset(v));
                        h * (area(0.) + 4. * area(h / 2.) + area(h)) / 6.
                    }
                    _ => unreachable!(),
                }
            }
        };
        let file = if let Some(s) = rotary {
            mesh = preview(s);
            s.step(self.origin, axes)
        } else if let Some(mut s) = sections {
            s.align(axes, self.origin);
            mesh = s.mesh()?;
            let file = step::mixed(&[(1, &mesh, Some(&s), None, None)])?;
            inspection::verify_export(&file, &step::stock_measures(&s)?, volume, bounds(&mesh))?;
            file
        } else {
            for p in mesh.iter_mut().flatten() {
                *p = world(*p)
            }
            let file = step::mixed(&[(1, &mesh, None, None, None)])?;
            kernel::verify_planar_export(&file, volume, bounds(&mesh))?;
            file
        };
        if rotary.is_some() {
            for p in mesh.iter_mut().flatten() {
                *p = world(*p)
            }
        }
        Ok(Built {
            bounds: bounds_exact.unwrap_or_else(|| bounds(&mesh)),
            mesh,
            volume,
            step: file,
        })
    }
}

// Periodic indexing keeps a single seam. Collapse zero-radius rings to
// triangle fans at sphere poles and cone tips.
fn preview(surface: Surface) -> Mesh {
    const N: usize = 80;
    let mut rings = Vec::<Face>::new();
    let mut m = vec![];
    let mut ring = |r: f64, z: f64| {
        rings.push(
            (0..N)
                .map(|i| {
                    let (s, c) = (TAU * i as f64 / N as f64).sin_cos();
                    [r * c, r * s, z]
                })
                .collect(),
        )
    };
    match surface {
        Surface::Sphere(r) => {
            ring(0., -r);
            for i in 1..N / 2 {
                let (s, c) = (TAU * i as f64 / N as f64).sin_cos();
                ring(r * s, -r * c);
            }
            ring(0., r);
        }
        Surface::Cone(a, b, h) => {
            ring(a, 0.);
            ring(b, h);
            if a > 0. {
                let mut bottom = rings[0].clone();
                bottom.reverse();
                m.push(bottom)
            }
            if b > 0. {
                m.push(rings[1].clone())
            }
        }
        Surface::Torus(a, b) => {
            for i in 0..N {
                let (s, c) = (TAU * i as f64 / N as f64).sin_cos();
                ring(a + b * c, b * s);
            }
            rings.push(rings[0].clone());
        }
    }
    for band in rings.windows(2) {
        for i in 0..N {
            let j = (i + 1) % N;
            let mut face = vec![band[0][i], band[0][j], band[1][j], band[1][i]];
            face.dedup();
            m.push(face);
        }
    }
    m
}
