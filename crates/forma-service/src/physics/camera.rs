//! Read-only orthographic software camera over scoped, compiled MuJoCo geometry.
use super::Engine;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, error::Error, f64::consts::TAU, slice};

const W: usize = 448;
const H: usize = 336;
type Point = [f64; 3];
type Face = [Point; 3];
type R<T> = Result<T, Box<dyn Error>>;

struct Scene {
    faces: Vec<(Face, [f32; 3])>,
    low: Point,
    high: Point,
    overhead: bool,
}

impl Scene {
    fn add(&mut self, face: Face, color: [f32; 3]) -> R<()> {
        if self.faces.len() >= 900_000 {
            return Err("Camera triangle budget exceeded".into());
        }
        let projected = face.map(|[x, y, z]| {
            if self.overhead {
                [x, y, z]
            } else {
                // Camera looks from -Y and +Z with model +X to the right.
                [x, 0.6 * y + 0.8 * z, -0.8 * y + 0.6 * z]
            }
        });
        for p in projected {
            for (i, v) in p.into_iter().enumerate() {
                if !v.is_finite() {
                    return Err("Invalid camera geometry".into());
                }
                self.low[i] = self.low[i].min(v);
                self.high[i] = self.high[i].max(v);
            }
        }
        self.faces.push((projected, color));
        Ok(())
    }

    fn draw(&self) -> R<(Vec<u8>, f64, Point)> {
        let center = std::array::from_fn(|i| (self.high[i] + self.low[i]) * 0.5);
        let scale = 0.92
            * (W as f64 / (self.high[0] - self.low[0]))
                .min(H as f64 / (self.high[1] - self.low[1]));
        if !scale.is_finite() || scale <= 0. {
            return Err("No visible scoped geometry".into());
        }
        let mut image = [231, 236, 242].repeat(W * H);
        let mut depth = vec![f64::NEG_INFINITY; W * H];
        let mut remaining = 24_000_000usize;
        for (face, color) in &self.faces {
            let [a, b, c] = face.map(|p| {
                [
                    (p[0] - center[0]) * scale + W as f64 / 2.,
                    (center[1] - p[1]) * scale + H as f64 / 2.,
                    (p[2] - center[2]) * scale,
                ]
            });
            let [u, v] = [b, c].map(|p| [p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
            let nx = u[1] * v[2] - u[2] * v[1];
            let ny = u[2] * v[0] - u[0] * v[2];
            let nz = u[0] * v[1] - u[1] * v[0];
            if nz.abs() < 1e-9 {
                continue;
            }
            let light = 0.54
                + 0.46
                    * ((-0.35 * nx - 0.48 * ny + 0.8 * nz) / (nx * nx + ny * ny + nz * nz).sqrt())
                        .abs();
            let rgb = color.map(|v| (255. * f64::from(v) * light).round() as u8);
            let bounds = |i: usize, limit: usize| {
                (a[i].min(b[i]).min(c[i]).floor() as usize).min(limit)
                    ..(a[i].max(b[i]).max(c[i]).ceil() as usize).min(limit)
            };
            let xs = bounds(0, W);
            let ys = bounds(1, H);
            remaining = remaining
                .checked_sub(xs.len() * ys.len())
                .ok_or("Camera raster budget exceeded")?;
            for y in ys {
                for x in xs.clone() {
                    let dx = x as f64 + 0.5 - a[0];
                    let dy = y as f64 + 0.5 - a[1];
                    let s = (dx * v[1] - dy * v[0]) / nz;
                    let t = (dy * u[0] - dx * u[1]) / nz;
                    if s < 0. || t < 0. || s + t > 1. {
                        continue;
                    }
                    let z = a[2] + s * u[2] + t * v[2];
                    let i = y * W + x;
                    if z > depth[i] {
                        depth[i] = z;
                        image[3 * i..3 * i + 3].copy_from_slice(&rgb);
                    }
                }
            }
        }
        if !depth.iter().any(|v| v.is_finite()) {
            return Err("No visible scoped pixels".into());
        }
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, W as u32, H as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&image)?;
        Ok((bytes, 1. / scale, center))
    }
}

/// Sample only named, explicitly allowed visual groups. No model reload, forward or step.
pub(super) fn capture(engine: &Engine, allowed: &BTreeSet<String>, view: &str) -> R<Value> {
    let overhead = match view {
        "top" => true,
        "oblique" => false,
        _ => return Err("Unknown camera".into()),
    };
    let mut scene = Scene {
        faces: vec![],
        low: [f64::INFINITY; 3],
        high: [f64::NEG_INFINITY; 3],
        overhead,
    };
    let mut visible = 0;
    // SAFETY: Engine owns both pointers for this immutable borrow. Indices and packed
    // buffer offsets below come from the compiled model and its matching mjData.
    unsafe {
        let m = &*engine.model;
        let d = &*engine.data;
        for i in 0..m.ngeom as usize {
            if *m.name_geomadr.add(i) < 0
                || !allowed.contains(&engine.name(5, i))
                || *m.geom_group.add(i) > 2
            {
                continue;
            }
            let kind = *m.geom_type.add(i);
            if !(2..=7).contains(&kind) {
                continue;
            }
            let mat = *m.geom_matid.add(i);
            let rgba = if mat >= 0 {
                m.mat_rgba.add(4 * mat as usize)
            } else {
                m.geom_rgba.add(4 * i)
            };
            if *rgba.add(3) <= 0. {
                continue;
            }
            let color = [*rgba, *rgba.add(1), *rgba.add(2)];
            let pos = slice::from_raw_parts(d.geom_xpos.add(i * 3), 3);
            let rot = slice::from_raw_parts(d.geom_xmat.add(i * 9), 9);
            let world = |p: Point| -> Point {
                std::array::from_fn(|j| {
                    pos[j] + rot[3 * j] * p[0] + rot[3 * j + 1] * p[1] + rot[3 * j + 2] * p[2]
                })
            };
            let size = slice::from_raw_parts(m.geom_size.add(i * 3), 3);
            visible += 1;
            if kind == 7 {
                let id = *m.geom_dataid.add(i) as usize;
                if id >= m.nmesh as usize {
                    return Err("Invalid camera mesh".into());
                }
                let start = *m.mesh_vertadr.add(id) as usize;
                let first = *m.mesh_faceadr.add(id) as usize;
                for f in first..first + *m.mesh_facenum.add(id) as usize {
                    let mut face = [[0.; 3]; 3];
                    for (j, p) in face.iter_mut().enumerate() {
                        let index = *m.mesh_face.add(f * 3 + j) as usize;
                        if index >= *m.mesh_vertnum.add(id) as usize {
                            return Err("Invalid camera vertex".into());
                        }
                        *p = world(std::array::from_fn(|k| {
                            f64::from(*m.mesh_vert.add(3 * (start + index) + k))
                        }));
                    }
                    scene.add(face, color)?;
                }
            } else if kind == 6 {
                for axis in 0..3 {
                    for sign in [-1., 1.] {
                        let corners = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(u, v)| {
                            let mut p = [0.; 3];
                            p[axis] = sign;
                            p[(axis + 1) % 3] = u;
                            p[(axis + 2) % 3] = v;
                            world(std::array::from_fn(|k| p[k] * size[k]))
                        });
                        for j in 1..3 {
                            scene.add([corners[0], corners[j], corners[j + 1]], color)?;
                        }
                    }
                }
            } else {
                // MuJoCo sphere, capsule, ellipsoid and cylinder profiles.
                let [rx, ry, rz] = if kind == 4 {
                    [size[0], size[1], size[2]]
                } else {
                    [size[0]; 3]
                };
                let mut rings = Vec::new();
                if kind == 5 {
                    rings.extend([(0., -size[1]), (1., -size[1]), (1., size[1]), (0., size[1])]);
                } else {
                    for j in -8..=8 {
                        let angle = f64::from(j) * TAU / 32.;
                        let offset = if kind == 3 { size[1] } else { 0. };
                        if j == 0 && kind == 3 {
                            rings.push((1., -offset));
                        }
                        rings.push((
                            angle.cos(),
                            rz * angle.sin() + if j < 0 { -offset } else { offset },
                        ));
                    }
                }
                for pair in rings.windows(2) {
                    for j in 0..32 {
                        let [[a, b], [c, d]] = [j, j + 1].map(|k| {
                            let angle = f64::from(k) * TAU / 32.;
                            [pair[0], pair[1]].map(|(r, z)| {
                                world([r * rx * angle.cos(), r * ry * angle.sin(), z])
                            })
                        });
                        scene.add([a, b, c], color)?;
                        scene.add([b, c, d], color)?;
                    }
                }
            }
        }
    }
    let (bytes, pitch, center) = scene.draw()?;
    Ok(
        json!({"view":view,"width":W,"height":H,"meters_per_pixel":pitch,
        "camera_space_center_m":center,"rendered_geoms":visible,
        "model_right":[1,0,0],"model_up":if overhead {[0.,1.,0.]} else {[0.,0.6,0.8]},
        "mime_type":"image/png","bytes":bytes.len(),"sha256":format!("{:x}",Sha256::digest(&bytes)),
        "png_base64":STANDARD.encode(bytes)}),
    )
}
