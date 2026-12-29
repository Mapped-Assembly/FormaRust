//! Evaluate local vertex morphs before composing unwrapped pose channels.
//! All curvature bounds below are with respect to normalized segment time.
use super::{
    bvh::{Bounds, Bvh},
    Plan, ShellSegment,
};
use crate::{
    frames::transform_point,
    non_penetration::{unresolved, Frame, Geometry, Surface, Triangle, Units},
    Error, Scene, Transform,
};

pub(super) type Point = [f64; 3];

// Numerical guard for bounded f64 frame composition. Large rotations and
// deep hierarchies outside the supported envelope are refused at compilation.
pub(super) const GUARD: f64 = 1e-6;

fn mix(a: Point, b: Point, u: f64) -> Point {
    if u == 0. {
        a
    } else if u == 1. {
        b
    } else {
        [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * u)
    }
}

fn pose(a: &Transform, b: &Transform, u: f64) -> Transform {
    Transform {
        translation_m: mix(a.translation_m, b.translation_m, u),
        rotation_xyz_deg: mix(a.rotation_xyz_deg, b.rotation_xyz_deg, u),
    }
}

fn morph(a: Triangle, b: Triangle, u: f64) -> Triangle {
    [0, 1, 2].map(|i| mix(a[i], b[i], u))
}

impl Plan<'_> {
    /// Materialize independently of the BVH and repin only moving skins.
    pub(super) fn sample(&self, u: f64) -> Result<Scene, Error> {
        let mut scene = self.scene.clone();
        for item in &mut scene.instances {
            if let Some(end) = self.targets.get(item.id.as_str()) {
                item.transform = pose(&item.transform, end, u);
            }
        }
        for item in &mut scene.regions {
            if let Some(end) = self.targets.get(item.id.as_str()) {
                item.transform = pose(&item.transform, end, u);
            }
        }
        let policy = scene.non_penetration.as_mut().expect("bound policy");
        for s in &mut policy.surfaces {
            if let Some(target) = self.skins.get(s.id.as_str()) {
                for (a, b) in s.features.iter_mut().zip(&target.features) {
                    for (face, end) in a.triangles.iter_mut().zip(&b.triangles) {
                        *face = morph(*face, *end, u);
                        for vertex in face {
                            crate::finite(vertex, &s.id)?;
                        }
                    }
                }
                let pin = s.revision();
                for r in &mut policy.rules {
                    for endpoint in [&mut r.a, &mut r.b] {
                        if endpoint.surface_id == s.id {
                            endpoint.revision.clone_from(&pin)
                        }
                    }
                }
            }
        }
        Ok(scene)
    }
}

fn norm(a: Point) -> f64 {
    a.into_iter().map(|v| v * v).sum::<f64>().sqrt()
}
pub(super) fn sub(a: Point, b: Point) -> Point {
    [0, 1, 2].map(|i| a[i] - b[i])
}
fn cross([x, y, z]: Point, [a, b, c]: Point) -> Point {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}
fn dot(a: Point, b: Point) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

// The oriented area projected on the initial normal is a quadratic in u.
// A positive Bernstein hull bounded away from zero rules out collapse,
// including a fold through zero between two individually valid endpoints.
fn regular(a: Triangle, b: Triangle) -> bool {
    let [e, f] = [sub(a[1], a[0]), sub(a[2], a[0])];
    let [g, h] = [sub(b[1], b[0]), sub(b[2], b[0])];
    let n = cross(e, f);
    let longest = [e, f, g, h, sub(e, f), sub(g, h)]
        .map(norm)
        .into_iter()
        .fold(0., f64::max);
    let threshold = norm(n) * longest * (2e-6_f64.max(longest * 2e-10));
    [
        dot(n, n),
        0.5 * (dot(n, cross(e, h)) + dot(n, cross(g, f))),
        dot(n, cross(g, h)),
    ]
    .iter()
    .all(|v| v.is_finite() && *v > threshold)
}

struct Channel<'a> {
    start: &'a Transform,
    end: &'a Transform,
    omega: f64,
}

pub(super) struct Face<'a> {
    pub feature: &'a str,
    pub index: usize,
    start: Triangle,
    end: Triangle,
    pub acceleration: f64,
    pub speed: f64,
}

impl Face<'_> {
    /// For a curve with bounded second derivative M, linear interpolation
    /// misses it by at most M h²/8 on an interval of length h.
    pub fn sag(&self, h: f64) -> f64 {
        self.acceleration * h * h / 8.
    }
}

pub(super) struct Body<'a> {
    chain: Vec<Channel<'a>>,
    pub faces: Vec<Face<'a>>,
    pub bvh: Bvh,
    pub radius: f64,
    pub error: f64,
    pub fixed: bool,
    direct_translation: bool,
}

impl<'a> Body<'a> {
    /// The input is already in world millimetres. Vertex paths are chords,
    /// so the speed is the endpoint displacement and curvature is zero.
    pub(super) fn linear(s: &ShellSegment<'a>) -> Result<Self, Error> {
        let mut faces = Vec::with_capacity(s.start_mm.len());
        let mut bounds = Vec::with_capacity(s.start_mm.len());
        for (index, (&start, &end)) in s.start_mm.iter().zip(s.end_mm).enumerate() {
            if start
                .into_iter()
                .chain(end)
                .any(|p| !(0.0..=1e6).contains(&norm(p)))
            {
                return Err(unresolved(
                    s.id,
                    "Non-finite or out-of-range shell coordinates",
                ));
            }
            if !regular(start, end) {
                return Err(unresolved(
                    s.id,
                    &format!("Cannot exclude collapse of shell triangle {index}"),
                ));
            }
            let speed = (0..3)
                .map(|i| norm(sub(end[i], start[i])))
                .fold(0., f64::max)
                * 1.000000001;
            let mid = morph(start, end, 0.5);
            let chord = Bounds::swept(start, end, s.error_mm + GUARD);
            let ball = Bounds::swept(mid, mid, speed * 0.5 + s.error_mm + GUARD);
            bounds.push(chord.union(ball));
            faces.push(Face {
                feature: s.id,
                index,
                start,
                end,
                acceleration: 0.,
                speed,
            });
        }
        Ok(Self {
            chain: Vec::new(),
            faces,
            bvh: Bvh::build(bounds),
            radius: s.radius_mm,
            error: s.error_mm,
            // Even identical endpoints lack the scene path's prior M1 proof.
            fixed: false,
            direct_translation: false,
        })
    }

    pub(super) fn build(plan: &Plan<'a>, s: &'a Surface) -> Result<Self, Error> {
        let mut chain = vec![Channel {
            start: &s.local_frame,
            end: &s.local_frame,
            omega: 0.,
        }];
        let mut current = Some(s.instance_id.as_str());
        while let Some(id) = current {
            let (start, parent) = plan.scene.frame_step(id)?;
            let end = plan.targets.get(id).copied().unwrap_or(start);
            let omega = sub(end.rotation_xyz_deg, start.rotation_xyz_deg)
                .into_iter()
                .map(|v| v.abs().to_radians())
                .sum::<f64>();
            chain.push(Channel { start, end, omega });
            current = parent;
        }
        if chain.len() > 64
            || chain
                .iter()
                .map(|c| {
                    [c.start, c.end]
                        .map(|t| t.rotation_xyz_deg.into_iter().map(f64::abs).sum::<f64>())
                        .into_iter()
                        .fold(0., f64::max)
                })
                .sum::<f64>()
                > 3600.
        {
            return Err(unresolved(
                &s.id,
                "Sweep frame depth or rotation outside supported bounds",
            ));
        }
        let skin = plan.skins.get(s.id.as_str());
        let fixed = skin.is_none() && chain.iter().all(|c| c.start == c.end);
        let direct_translation = skin.is_none()
            && chain.len() == 2
            && s.local_frame == Transform::default()
            && chain[1].start.rotation_xyz_deg == [0.; 3]
            && chain[1].end.rotation_xyz_deg == [0.; 3];
        let radius = match s.geometry {
            Geometry::Solid {} => 0.,
            Geometry::Shell { thickness_mm } => thickness_mm / 2.,
        };
        let error = plan.errors.get(s.id.as_str()).copied().unwrap_or(0.);
        let mut faces = Vec::new();
        let mut bounds = Vec::new();
        let local = |p: Point| {
            let mm = match s.units {
                Units::Metres => p.map(|x| x * 1000.),
                Units::Millimetres => p,
            };
            match s.frame {
                Frame::CadZUp => [mm[0], mm[2], -mm[1]],
                Frame::InstanceYUp => mm,
            }
        };
        for f in s.feature_order() {
            let feature = &s.features[f];
            for (index, &tri) in feature.triangles.iter().enumerate() {
                let start = tri.map(local);
                let end = skin.map_or(start, |d| d.features[f].triangles[index].map(local));
                if skin.is_some() && !regular(start, end) {
                    return Err(unresolved(
                        &feature.id,
                        "Cannot exclude a degenerate skin triangle during motion",
                    ));
                }
                let mut r = start.into_iter().chain(end).map(norm).fold(0., f64::max);
                let mut speed = (0..3)
                    .map(|i| norm(sub(end[i], start[i])))
                    .fold(0., f64::max);
                let mut acceleration = 0.;
                // For y=R x+t, ||R'|| <= sum |theta_i'| and
                // ||R''|| <= (sum |theta_i'|)^2 by the product rule.
                for c in &chain {
                    acceleration += 2. * c.omega * speed + c.omega * c.omega * r;
                    speed +=
                        c.omega * r + 1000. * norm(sub(c.end.translation_m, c.start.translation_m));
                    r += 1000. * norm(c.start.translation_m).max(norm(c.end.translation_m));
                }
                if !r.is_finite() || r > 1e6 || !acceleration.is_finite() {
                    return Err(unresolved(
                        &s.id,
                        "Sweep exceeds supported coordinate envelope",
                    ));
                }
                let face = Face {
                    feature: &feature.id,
                    index,
                    start,
                    end,
                    acceleration: acceleration * 1.000000001,
                    speed: speed * 1.000000001,
                };
                let a = world(&chain, start, 0.)?;
                let b = world(&chain, end, 1.)?;
                // Prune only when both enclosures allow it. The second
                // comes from the velocity bound and uses no chord estimate.
                let mid = world(&chain, morph(start, end, 0.5), 0.5)?;
                let chord = Bounds::swept(a, b, face.sag(1.) + error + GUARD);
                let ball = Bounds::swept(mid, mid, face.speed * 0.5 + error + GUARD);
                bounds.push(chord.union(ball));
                faces.push(face);
            }
        }
        Ok(Self {
            chain,
            faces,
            bvh: Bvh::build(bounds),
            radius,
            error,
            fixed,
            direct_translation,
        })
    }

    // A face in the zero coordinate plane driven directly by one
    // translation channel. Preserve its original metric endpoint values.
    pub(super) fn plane_track(&self, index: usize, axis: usize) -> Option<[f64; 2]> {
        if !self.direct_translation || self.faces[index].start.iter().any(|v| v[axis] != 0.) {
            return None;
        }
        let channel = &self.chain[1];
        Some([
            channel.start.translation_m[axis],
            channel.end.translation_m[axis],
        ])
    }

    pub(super) fn at(&self, index: usize, u: f64) -> Result<Triangle, &'static str> {
        let face = &self.faces[index];
        world(&self.chain, morph(face.start, face.end, u), u)
            .map_err(|_| "Non-finite world geometry")
    }
}

fn world(chain: &[Channel<'_>], mut tri: Triangle, u: f64) -> Result<Triangle, Error> {
    if chain.is_empty() {
        return Ok(tri);
    }
    for p in &mut tri {
        *p = p.map(|v| v / 1000.);
    }
    for c in chain {
        let transform = pose(c.start, c.end, u);
        for p in &mut tri {
            *p = transform_point(&transform, *p)?;
        }
    }
    for p in &mut tri {
        *p = p.map(|v| v * 1000.);
    }
    Ok(tri)
}
