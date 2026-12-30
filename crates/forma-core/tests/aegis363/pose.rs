//! Aegis 11 live pose (Zr, Hn=true). No renderer, masking, collision response or IK refit.
//! Bind points are in decimetres. Orientations are absolute in the pilot's local frame.

use std::f64::consts::{PI, TAU};

pub const PARENTS: [i32; 17] = [-1, 0, 1, 2, 3, 0, 5, 6, 2, 8, 9, 0, 11, 12, 2, 14, 15];
type V = [f64; 3];

fn add(a: V, b: V) -> V {
    std::array::from_fn(|k| a[k] + b[k])
}
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|k| a[k] - b[k])
}
fn mul(a: V, s: f64) -> V {
    a.map(|v| v * s)
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross([a, b, c]: V, [x, y, z]: V) -> V {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}
fn norm(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V) -> V {
    mul(a, norm(a).recip())
}

#[derive(Clone, Copy)]
struct Rotation(V, f64);

impl Rotation {
    fn yxz(pitch: f64, yaw: f64, roll: f64) -> Self {
        let (a, b) = (pitch * 0.5).sin_cos();
        let (c, d) = (yaw * 0.5).sin_cos();
        let (e, f) = (roll * 0.5).sin_cos();
        Self(
            [
                a * d * f + b * c * e,
                b * c * f - a * d * e,
                b * d * e - a * c * f,
            ],
            b * d * f + a * c * e,
        )
    }

    // Shortest arc between the two directions, including the antipodal branch.
    fn align(from: V, to: V) -> Self {
        let (a, b) = (unit(from), unit(to));
        let w = 1.0 + dot(a, b);
        if w < f64::EPSILON {
            let [x, y, z] = a;
            return Self(
                unit(if x.abs() > z.abs() {
                    [-y, x, 0.]
                } else {
                    [0., -z, y]
                }),
                0.,
            );
        }
        let v = cross(a, b);
        let s = (dot(v, v) + w * w).sqrt().recip();
        Self(mul(v, s), w * s)
    }

    fn compose(self, rhs: Self) -> Self {
        Self(
            add(
                add(mul(self.0, rhs.1), mul(rhs.0, self.1)),
                cross(self.0, rhs.0),
            ),
            self.1 * rhs.1 - dot(self.0, rhs.0),
        )
    }

    fn apply(self, v: V) -> V {
        let t = mul(cross(self.0, v), 2.);
        add(v, add(mul(t, self.1), cross(self.0, t)))
    }
}

#[derive(Clone, Copy)]
pub struct Frame {
    origin: V,
    rotation: Rotation,
    scale: f64,
}

impl Frame {
    /// Transform a bone-local point to the source scene with the pilot at the origin.
    pub fn point(&self, local: V) -> V {
        add(self.origin, mul(self.rotation.apply(local), self.scale))
    }

    /// Bind a fitted point once, so all subsequent poses use the same rigid plate.
    pub fn local(&self, world: V) -> V {
        let Rotation(v, w) = self.rotation;
        let inverse = Rotation(mul(v, -1.), w);
        mul(inverse.apply(sub(world, self.origin)), self.scale.recip())
    }
}

/// Live full-speed gait at a normalized phase. Pilot IDs are zero-based.
pub fn pose(j: &[V; 17], pilot: usize, gait: &str, phase: f64) -> [Frame; 17] {
    assert!(matches!(gait, "stand" | "squat" | "walk" | "run") && (0.0..=1.0).contains(&phase));
    let (base, scale) = [(8.192, 1.), (8.186, 1.055)][pilot];
    let run = gait == "run";
    let moving = run || gait == "walk";
    let stride = |sprint, walk| if run { sprint } else { walk };
    let squat = if gait == "squat" {
        (PI * phase).sin().powi(2)
    } else {
        0.
    };
    let c = TAU * phase;
    let height = j[5][1] - j[7][1];
    let drop = match gait {
        "run" => 0.085 + 0.07 * (2. * c - 0.7).sin(),
        "walk" => 0.061 + 0.028 * (2. * c - 0.3).cos(),
        _ => squat * 0.52 + 0.013,
    };
    let lean = 0.66 * squat + if moving { stride(0.27, 0.07) } else { 0.02 };
    let twist = if moving { 0.105 * c.cos() } else { 0. };
    let sway = if moving { c.sin() } else { 0. };
    let root = add(j[0], [0.21 * sway, -drop * height, -squat * 0.305 * height]);
    let mut rot = [Rotation([0.; 3], 1.); 17];
    rot[0] = Rotation::yxz(0.42 * lean, -twist, -0.026 * sway);
    rot[1] = Rotation::yxz(0.83 * lean, 0., 0.);
    rot[2] = Rotation::yxz(lean, twist, 0.);
    rot[3] = Rotation::yxz(0.49 * lean, 0.4 * twist, 0.);
    rot[4] = Rotation::yxz(0.17 * lean, 0.14 * twist, 0.);

    for side in 0..2 {
        let sign = if side == 0 { 1. } else { -1. };
        let b = (phase + side as f64 * 0.5) % 1.;
        let hip = 5 + 6 * side;
        let knee = hip + 1;
        let foot = hip + 2;
        let stance = stride(0.38, 0.6);
        let swing = PI * ((b - stance) / (1. - stance)).clamp(0., 1.);
        let (sine, cosine) = swing.sin_cos();
        let step = if b < stance {
            1. - 2. * b / stance
        } else {
            -cosine - stride(0.51, 0.18) * (2. * swing).sin() * sine
        };
        let lift = if moving {
            stride(0.36, 0.118) * sine.powf(1.6) * (1. + 0.63 * cosine) * height
        } else {
            0.
        };
        let ankle = (stride(0.78, 0.47) * sine * (0.76 + cosine))
            .clamp(-lift * 0.85, lift / [2.68, 2.15][pilot]);

        // Two-link leg IK with the original reach clamp and lateral knee bias.
        let start = add(root, rot[0].apply(sub(j[hip], j[0])));
        let goal = [
            sign * if moving {
                j[hip][0].abs() * 0.87
            } else {
                j[foot][0].abs()
            },
            j[foot][1] + lift,
            j[foot][2]
                + if moving {
                    step * stride(0.355, 0.297) * height
                } else {
                    0.
                },
        ];
        let thigh = sub(j[knee], j[hip]);
        let shin = sub(j[foot], j[knee]);
        let (a, d) = (norm(thigh), norm(shin));
        let reach = norm(sub(goal, start)).clamp((a - d).abs() + 0.001, a + d - 0.001);
        let axis = unit(sub(goal, start));
        let along = (a * a - d * d + reach * reach) / (2. * reach);
        let bias = [sign * (0.055 + 0.27 * squat), 0., 1.];
        let bend = unit(sub(bias, mul(axis, dot(axis, bias))));
        let upper = add(
            mul(axis, along),
            mul(bend, (a * a - along * along).max(0.).sqrt()),
        );
        rot[hip] = Rotation::align(thigh, upper);
        rot[knee] = Rotation::align(shin, sub(mul(axis, reach), upper));
        rot[foot] = Rotation::yxz(ankle, sign * if moving { -0.15 } else { 0.025 }, 0.);

        // Live stand/squat applies the source's outward forearm offset.
        let shoulder = hip + 3;
        let elbow = hip + 4;
        let wrist = hip + 5;
        let swing = if moving {
            -(TAU * b + 0.12).cos() * stride(0.91, 0.52)
        } else {
            0.
        };
        let p = swing - stride(0.46, 0.15) + squat * 1.46;
        let q = p + stride(1.59, 0.39) - squat * 0.16;
        let offset = if moving { 0. } else { 0.23 * (1. - squat) };
        rot[shoulder] = Rotation::align(
            sub(j[elbow], j[shoulder]),
            [sign * (0.385 - 0.19 * squat), -p.cos(), p.sin()],
        );
        rot[elbow] = Rotation::align(
            sub(j[wrist], j[elbow]),
            [-sign * (0.008 + 0.18 * squat - offset), -q.cos(), q.sin()],
        );
        rot[wrist] = rot[elbow].compose(Rotation::yxz(0.05, 0., sign * 0.03));
    }
    let mut frames = [Frame {
        origin: mul(add(root, [0., base + 0.001, 0.]), scale),
        rotation: rot[0],
        scale,
    }; 17];
    for k in 1..17 {
        let parent = PARENTS[k] as usize;
        frames[k].origin = frames[parent].point(sub(j[k], j[parent]));
        frames[k].rotation = rot[k];
    }
    frames
}

/// Score actual commands or verified samples using the same frozen M0 pins.
pub fn check_cycle(j: &[V; 17], pilot: usize, gait: &str, frames: &[[Frame; 17]]) {
    // Min/max wrist Z relative to its own shoulder, in dm. Per gait, +X then -X.
    let target = [
        [
            [-2.264081731, 2.789306004, -2.264607989, 2.788814379],
            [-1.751260684, 3.531508822, -1.751317588, 3.531492660],
        ],
        [
            [-2.011495500, 2.343196447, -2.011945006, 2.342768806],
            [-1.723048477, 2.959057723, -1.723094999, 2.959039487],
        ],
    ][pilot];
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-8, "pilot {pilot}: {a} vs {b}");
    let (period, flexion, expected) = match gait {
        "walk" => (1.16, 0.535043075, target[0]),
        "run" => (0.74, 1.591591746, target[1]),
        _ => panic!("unknown gait"),
    };
    let ticks = 45.0_f64 * period;
    assert_eq!(frames.len(), (2. * ticks).ceil() as usize);
    let mut range = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    for (i, frames) in frames.iter().enumerate() {
        let phase = (i as f64 / ticks).fract();
        let other = pose(j, pilot, gait, (phase + 0.5).fract());
        for (side, limits) in range.iter_mut().enumerate() {
            let k = 8 + 6 * side;
            let [a, b, c] = [k, k + 1, k + 2].map(|x| frames[x].origin);
            near(dot(unit(sub(b, a)), unit(sub(c, b))).acos(), flexion);
            let z = c[2] - a[2];
            let opposite = 14 - 6 * side;
            near(z, other[opposite + 2].origin[2] - other[opposite].origin[2]);
            limits[0] = limits[0].min(z);
            limits[1] = limits[1].max(z);
        }
    }
    for (actual, goal) in range.into_iter().flatten().zip(expected) {
        near(actual, goal);
    }
}

pub fn check_squat(pilot: usize, stand: &[Frame; 17], bottom: &[Frame; 17], end: &[Frame; 17]) {
    let drop = stand[0].origin[1] - bottom[0].origin[1];
    assert!((drop - [4.58364088, 4.0618881628][pilot]).abs() < 1e-8);
    for (a, b) in stand.iter().zip(end) {
        assert!(norm(sub(a.origin, b.origin)) < 1e-8);
        assert!(a
            .rotation_xyzw()
            .iter()
            .zip(b.rotation_xyzw())
            .all(|(x, y)| (x - y).abs() < 1e-8));
    }
}

pub fn check_motion_targets(j: &[V; 17], pilot: usize) {
    for (gait, period) in [("walk", 1.16), ("run", 0.74)] {
        let ticks = 45.0_f64 * period;
        let frames: Vec<_> = (0..(2. * ticks).ceil() as usize)
            .map(|i| pose(j, pilot, gait, (i as f64 / ticks).fract()))
            .collect();
        check_cycle(j, pilot, gait, &frames);
    }
    check_squat(
        pilot,
        &pose(j, pilot, "stand", 0.08),
        &pose(j, pilot, "squat", 0.5),
        &pose(j, pilot, "squat", 0.),
    );
}

impl Frame {
    pub fn rotation_xyzw(self) -> [f64; 4] {
        let Rotation([x, y, z], w) = self.rotation;
        [x, y, z, w]
    }

    /// World angle of the shortest arc. Round the dot product down for the bound.
    pub fn angle_bound(self, other: Self) -> f64 {
        let a = self.rotation;
        let b = other.rotation;
        2. * ((dot(a.0, b.0) + a.1 * b.1).abs() - 1e-12)
            .clamp(0., 1.)
            .acos()
    }
}

impl Rotation {
    fn slerp(self, other: Self, t: f64) -> Self {
        let d = dot(self.0, other.0) + self.1 * other.1;
        let angle = d.abs().min(1.).acos();
        // For very small angles use the continuous limit of sin(x)/x.
        let sinc = |x: f64| if x.abs() < 1e-8 { 1. } else { x.sin() / x };
        let weight = |v: f64| v * sinc(v * angle) / sinc(angle);
        let (a, b) = (weight(1. - t), weight(t) * if d < 0. { -1. } else { 1. });
        let v = add(mul(self.0, a), mul(other.0, b));
        let w = self.1 * a + other.1 * b;
        let length = (dot(v, v) + w * w).sqrt();
        Self(mul(v, length.recip()), w / length)
    }
}

/// Interpolate absolute rotations, then rebuild the chain at its bind lengths.
pub fn interpolate(j: &[V; 17], a: &[Frame; 17], b: &[Frame; 17], t: f64) -> [Frame; 17] {
    let mut out = *a;
    out[0].origin = add(mul(a[0].origin, 1. - t), mul(b[0].origin, t));
    for k in 0..17 {
        out[k].rotation = a[k].rotation.slerp(b[k].rotation, t);
        if k > 0 {
            let p = PARENTS[k] as usize;
            out[k].origin = out[p].point(sub(j[k], j[p]));
        }
    }
    out
}
