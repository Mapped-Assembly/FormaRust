//! Exact planar profiles shared by the STEP writer, mass integrator and display mesh.
//! Coordinates are relative to the centre of the uncut stock, in millimetres.
mod mesh;
use super::Point;
use serde_json::{json, Value};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy)]
pub(super) struct Contour {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub r: f64,
    pub bottom: f64,
}
pub(super) struct Segment {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub center: Option<[f64; 2]>,
}
impl Contour {
    // Walk CCW, alternating quarter circles with straight tangents. Disks have
    // four arcs and no zero-length lines or periodic seam edges.
    pub fn edges(self) -> Vec<Segment> {
        let Self { x, y, w, h, r, .. } = self;
        let (a, b) = (w * 0.5 - r, h * 0.5 - r);
        let corners = [[a, b], [-a, b], [-a, -b], [a, -b]];
        let dir = [[1., 0.], [0., 1.], [-1., 0.], [0., -1.]];
        let center = |i: usize| [x + corners[i][0], y + corners[i][1]];
        let point =
            |i: usize, j: usize| [center(i)[0] + dir[j][0] * r, center(i)[1] + dir[j][1] * r];
        let mut out = vec![];
        for i in 0..4 {
            let j = (i + 1) % 4;
            if r > 0. {
                out.push(Segment {
                    a: point(i, i),
                    b: point(i, j),
                    center: Some(center(i)),
                });
            }
            if point(i, j) != point(j, j) {
                out.push(Segment {
                    a: point(i, j),
                    b: point(j, j),
                    center: None,
                })
            }
        }
        out
    }
    pub fn area(self) -> f64 {
        self.w * self.h - (4. - PI) * self.r * self.r
    }
    // Integral of x² over a centred rounded rectangle. Remove the four
    // differences between corner squares and quarter disks.
    fn second(width: f64, height: f64, r: f64) -> f64 {
        let a = width * 0.5 - r;
        height * width.powi(3) / 12.
            - 4. * ((1. - PI / 4.) * a * a * r * r
                + a * r.powi(3) / 3.
                + r.powi(4) * (1. / 3. - PI / 16.))
    }
    fn core(self) -> [f64; 2] {
        [self.w / 2. - self.r, self.h / 2. - self.r]
    }
    pub(super) fn edge_gap(self, other: Self) -> f64 {
        let [a, b] = self.core();
        let [c, d] = other.core();
        // Signed distance to a rounded rectangle, evaluated at the farthest
        // core corner of the inner tool and dilated by its tip radius.
        let (u, v) = (other.x.abs() + c - a, other.y.abs() + d - b);
        self.r - other.r - (u.max(0.).hypot(v.max(0.)) + u.max(v).min(0.))
    }
    pub(super) fn gap(self, other: Self) -> f64 {
        let [a, b] = self.core();
        let [c, d] = other.core();
        let x = ((self.x - other.x).abs() - a - c).max(0.);
        let y = ((self.y - other.y).abs() - b - d).max(0.);
        x.hypot(y) - self.r - other.r
    }
}
#[derive(Clone)]
pub(super) struct Profile {
    pub stock: Contour,
    pub cuts: Vec<Contour>,
    pub volume: f64,
    pub z: f64,
    pub inertia: Point,
}
impl Profile {
    pub fn face_area(&self, top: bool) -> f64 {
        self.stock.area()
            - self
                .cuts
                .iter()
                .filter(|c| top || c.bottom == self.stock.bottom)
                .map(|c| c.area())
                .sum::<f64>()
    }
    pub fn swept_radius(&self) -> f64 {
        let [x, y] = self.stock.core();
        x.hypot(y) + self.stock.r
    }
    pub fn features(&self) -> Value {
        json!(self.cuts.iter().map(|c|{
            let mut v=json!({"kind":"through","width_mm":c.w,"height_mm":c.h,"offset_mm":[c.x,c.y],
                "radius_mm":c.r,"shape":if c.w==c.h{"circle"}else{"obround"}});
            if c.bottom>self.stock.bottom{v["kind"]=json!("pocket");v["depth_mm"]=json!(-self.stock.bottom-c.bottom);}
            v
        }).collect::<Vec<_>>())
    }
    pub(super) fn integrate(stock: Contour, cuts: Vec<Contour>) -> Result<Self, String> {
        let (mut volume, mut moment) = (0., 0.);
        let mut inertia = [0.; 3];
        for (i, c) in std::iter::once(&stock).chain(&cuts).enumerate() {
            if i > 0
                && (stock.edge_gap(*c) <= 1e-6 || cuts[..i - 1].iter().any(|p| p.gap(*c) <= 1e-6))
            {
                return Err("Cut crosses the outer boundary or another tool".into());
            }
            let h = -stock.bottom - c.bottom;
            let z = (c.bottom - stock.bottom) / 2.;
            let sign = if i == 0 { 1. } else { -1. };
            let vol = sign * c.area() * h;
            let dx = sign * h * Contour::second(c.w, c.h, c.r) + vol * c.x * c.x;
            let dy = sign * h * Contour::second(c.h, c.w, c.r) + vol * c.y * c.y;
            let dz = vol * (z * z + h * h / 12.);
            volume += vol;
            moment += vol * z;
            inertia[0] += dy + dz;
            inertia[1] += dx + dz;
            inertia[2] += dx + dy;
        }
        let z = moment / volume;
        inertia[0] -= volume * z * z;
        inertia[1] -= volume * z * z;
        if !volume.is_finite() || volume <= 0. || inertia.iter().any(|v| !v.is_finite() || *v <= 0.)
        {
            return Err("Invalid profile mass properties".into());
        }
        Ok(Self {
            stock,
            cuts,
            volume,
            z,
            inertia,
        })
    }
}

enum Pattern {
    None,
    Grid(usize, usize),
    Ring(usize),
}
pub(super) struct Request {
    disk: bool,
    pattern: Pattern,
    pocket: bool,
    slots: bool,
    dims: Point,
}
impl Request {
    pub fn parse(source: &str, dims: Point) -> Option<Self> {
        let stock = source.split(" mm").next()?;
        let disk = stock
            .split_whitespace()
            .any(|s| matches!(s, "circular" | "disk" | "disc"));
        if !disk && !stock.contains("rounded") {
            return None;
        }
        let words: Vec<_> = source.split_whitespace().collect();
        let ring = words.windows(3).find(|a| a[..2] == ["ring", "of"]);
        let grid = words
            .windows(4)
            .find(|a| matches!(a[1], "by" | "x" | "×") && a[3] == "grid");
        let pattern = if let Some(w) = ring {
            Pattern::Ring(w[2].parse().unwrap_or_default())
        } else if let Some(w) = grid {
            Pattern::Grid(
                w[0].parse().unwrap_or_default(),
                w[2].parse().unwrap_or_default(),
            )
        } else if source.contains("hole") || source.contains("pocket") || source.contains("slot") {
            Pattern::Grid(1, 1)
        } else {
            Pattern::None
        };
        Some(Self {
            disk,
            pattern,
            pocket: source.contains("pocket"),
            slots: source.contains("slot"),
            dims,
        })
    }
    pub fn schema(&self) -> Value {
        let [w, h, t] = self.dims;
        let span = w.min(h);
        let mut props = json!({});
        let choices = |values: &[f64]| json!({"type":"number","enum":values});
        if self.disk {
            props["diameter_mm"] = choices(&[w]);
        } else {
            props["corner_radius_mm"] = choices(&[span * 0.1, span * 0.15, span * 0.2]);
        }
        let size = match self.pattern {
            Pattern::Ring(n) => {
                let pitch = if self.pocket {
                    [0.35, 0.34]
                } else {
                    [0.46, 0.45]
                };
                props["pitch_radius_mm"] = choices(&pitch.map(|p| p * span));
                (span * 2. * pitch[1] * (PI / n.max(1) as f64).sin()).min(if self.pocket {
                    span * 0.26
                } else {
                    span * 0.063
                })
            }
            Pattern::Grid(nx, ny) => (w / nx.max(1) as f64).min(h / ny.max(1) as f64),
            Pattern::None => 0.,
        };
        if size > 0. {
            let scale = if self.slots {
                0.16
            } else if matches!(self.pattern, Pattern::Ring(_)) {
                0.70
            } else {
                0.20
            };
            props["tool_diameter_mm"] = choices(
                &[size * scale, size * scale * 0.8, size * scale * 1.15]
                    .map(|v| (v * 2.).round().max(1.) / 2.),
            );
            if self.slots {
                props["slot_length_mm"] = choices(&[size * 0.66, size * 0.55]);
            }
            if self.pocket {
                props["depth_mm"] = choices(&[t * 0.6, t * 0.5, t * 0.4]);
            }
        }
        let keys = props.as_object().unwrap().keys().collect::<Vec<_>>();
        json!({"type":"object","properties":props,"required":keys,"additionalProperties":false})
    }
    pub fn build(&self, value: &Value) -> Result<Profile, String> {
        let schema = self.schema();
        let fields = schema["properties"].as_object().unwrap();
        if value.as_object().map(|v| v.len()) != Some(fields.len())
            || fields.iter().any(|(k, s)| {
                !s["enum"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v.as_f64() == value[k].as_f64())
            })
        {
            return Err("Use exactly the offered profile dimensions".into());
        }
        let [w, h, t] = self.dims;
        if self.disk && w != h {
            return Err("Disk stock needs equal width and height".into());
        }
        let r = if self.disk {
            w / 2.
        } else {
            value["corner_radius_mm"].as_f64().unwrap()
        };
        let stock = Contour {
            x: 0.,
            y: 0.,
            w,
            h,
            r,
            bottom: -t / 2.,
        };
        let mut cuts = vec![];
        let d = value["tool_diameter_mm"].as_f64().unwrap_or_default();
        let length = value["slot_length_mm"].as_f64().unwrap_or(d);
        let depth = value["depth_mm"].as_f64().unwrap_or(t);
        let mut add = |x, y| {
            cuts.push(Contour {
                x,
                y,
                w: d,
                h: length,
                r: d / 2.,
                bottom: t / 2. - depth,
            })
        };
        match self.pattern {
            Pattern::None => (),
            Pattern::Grid(nx, ny) if matches!(nx.checked_mul(ny), Some(1..=16)) => {
                for j in 0..ny {
                    for i in 0..nx {
                        add(
                            w * ((i as f64 + 0.5) / nx as f64 - 0.5),
                            h * ((j as f64 + 0.5) / ny as f64 - 0.5),
                        )
                    }
                }
            }
            Pattern::Ring(n @ 3..=16) => {
                let pitch = value["pitch_radius_mm"].as_f64().unwrap();
                for i in 0..n {
                    let (s, c) = (TAU * i as f64 / n as f64).sin_cos();
                    add(c * pitch, s * pitch)
                }
            }
            _ => return Err("Use a grid with 1–16 cells or a ring of 3–16 holes".into()),
        }
        if !cuts.is_empty() && (d <= 0. || length < d || depth <= 0. || depth > t) {
            return Err("Invalid tool size".into());
        }
        Profile::integrate(stock, cuts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_profiles_share_real_edges_and_subtract_net_material() {
        let mut files = vec![];
        for (i, (s, dims)) in [
            (
                "rounded base 560 mm wide with a 4 by 2 grid of through slots",
                [560., 420., 24.],
            ),
            (
                "circular brass table 216 mm wide with a ring of 16 through holes",
                [216., 216., 24.],
            ),
            (
                "circular tray 182 mm wide with a ring of 12 round pockets",
                [182., 182., 16.],
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let req = Request::parse(s, dims).unwrap();
            let mut choice = json!({});
            for (k, v) in req.schema()["properties"].as_object().unwrap() {
                choice[k] = v["enum"][0].clone()
            }
            let profile = req.build(&choice).unwrap();
            let file =
                super::super::step::profile("body", i, &profile, [280., 210., i as f64 * 30.]);
            assert!(file.contains("CYLINDRICAL_SURFACE("));
            assert!(file.contains("CIRCLE("));
            assert_eq!(
                file.matches("ORIENTED_EDGE(").count(),
                2 * file.matches("=EDGE_CURVE(").count()
            );
            assert!(profile.volume < profile.stock.area() * dims[2]);
            if i == 2 {
                let r = profile.cuts[0].r;
                let depth = 8. - profile.cuts[0].bottom;
                assert!(
                    (profile.volume - PI * (91. * 91. * 16. - 12. * r * r * depth)).abs() < 1e-7
                );
                assert!(profile.z < 0.);
            }
            files.push(file);
        }
        let assembly = super::super::step::bundle(&files).unwrap();
        assert_eq!(assembly.matches("=MANIFOLD_SOLID_BREP(").count(), 3);
    }

    #[test]
    fn cutter_clearance_includes_the_round_stock_boundary() {
        let stock = Contour {
            x: 0.,
            y: 0.,
            w: 100.,
            h: 100.,
            r: 50.,
            bottom: -5.,
        };
        let tool = Contour {
            x: 32.,
            y: 32.,
            w: 10.,
            h: 10.,
            r: 5.,
            bottom: -5.,
        };
        assert!(Profile::integrate(stock, vec![tool]).is_err());
        let valid = Contour {
            x: 25.,
            y: 25.,
            ..tool
        };
        assert!(Profile::integrate(stock, vec![valid, valid]).is_err());
        assert!(stock.edge_gap(valid) > 1e-6);
    }
    #[test]
    fn disk_principal_moments_are_analytic() {
        let stock = Contour {
            x: 0.,
            y: 0.,
            w: 80.,
            h: 80.,
            r: 40.,
            bottom: -6.,
        };
        let p = Profile::integrate(stock, vec![]).unwrap();
        assert!((p.inertia[0] / p.volume - (40. * 40. / 4. + 12.)).abs() < 1e-9);
        assert!((p.inertia[2] / p.volume - 800.).abs() < 1e-9);
        assert_eq!(p.swept_radius(), 40.);
        assert!(Request::parse("circular plate", [80., 79., 12.])
            .unwrap()
            .build(&json!({"diameter_mm":80}))
            .is_err());
    }
}
