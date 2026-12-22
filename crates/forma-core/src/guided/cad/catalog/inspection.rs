//! Nominal catalog screening and a loaded fixture for the eight-hole interface.
//! These are explicit trial assumptions, not process capabilities or fit standards.
use super::{Profile, Solid};
use serde_json::{json, Value};

const WEB: f64 = 0.5;
const SURFACE: f64 = 0.05;
const PIN_GAP: f64 = 0.10;
const RADIUS_ERROR: f64 = 0.015;
const LOCATION_ERROR: f64 = 0.03;

type Point = [f64; 2];

fn distance([x, y]: Point, [a, b]: Point, [c, d]: Point) -> f64 {
    let (u, v) = (c - a, d - b);
    let t = (((x - a) * u + (y - b) * v) / (u * u + v * v)).clamp(0., 1.);
    (x - a - t * u).hypot(y - b - t * v)
}

// Minimum distance between disjoint, non-neighboring edges of the simple
// meridian. Conservative: this also limits narrow grooves and short lands.
fn section_gap(path: &[Point]) -> f64 {
    let mut gap = f64::INFINITY;
    let n = path.len();
    for i in 0..n {
        let (a, b) = (path[i], path[(i + 1) % n]);
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (c, d) = (path[j], path[(j + 1) % n]);
            let side = |p: Point, q: Point, r: Point| {
                (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
            };
            if side(a, b, c) * side(a, b, d) < 0. && side(c, d, a) * side(c, d, b) < 0. {
                return 0.;
            }
            for value in [
                distance(a, c, d),
                distance(b, c, d),
                distance(c, a, b),
                distance(d, a, b),
            ] {
                gap = gap.min(value);
            }
        }
    }
    gap
}

impl Solid {
    pub(super) fn screen(&self, flange: bool) -> Result<(Value, Option<Pin>), String> {
        let (gap, pin) = match self {
            Self::Lathe(p) => (section_gap(&p.path), None),
            Self::Mill(p) => {
                let mut gap = -2. * p.stock.bottom;
                for (i, cut) in p.cuts.iter().enumerate() {
                    gap = gap.min(p.stock.edge_gap(*cut));
                    if cut.bottom > p.stock.bottom {
                        gap = gap.min(cut.bottom - p.stock.bottom);
                    }
                    for other in &p.cuts[..i] {
                        gap = gap.min(cut.gap(*other));
                    }
                }
                (gap, if flange { Some(Pin::fit(p)?) } else { None })
            }
        };
        let lower = gap - 2. * SURFACE;
        if !lower.is_finite() || lower + 1e-9 < WEB {
            return Err(format!("Minimum section spacing {gap:.4} mm. Need at least 0.60 mm to retain {WEB:.2} mm after two surface allowances."));
        }
        Ok((
            json!({"minimum_spacing_mm":gap,"allowance_per_surface_mm":SURFACE,
            "lower_bound_mm":lower,"required_mm":WEB}),
            pin,
        ))
    }
}

pub(super) struct Pin {
    pitch: f64,
    radius: f64,
    thickness: f64,
    margin: f64,
}

impl Pin {
    fn fit(p: &Profile) -> Result<Self, String> {
        let pitch = p.stock.w * 0.38;
        let radius = p.stock.w * 0.045 - PIN_GAP;
        if p.cuts.len() != 9 || radius <= 0. || pitch < 25. {
            return Err("Eight-hole test fixture requires a pitch radius of at least 25 mm".into());
        }
        let mut margin = f64::INFINITY;
        // Check all eight locations against a separately defined fixture, so
        // wrong pitch, duplicate holes, a plugged hole or a loose fit fail.
        for i in 0..8 {
            let angle = i as f64 * std::f64::consts::FRAC_PI_4;
            let x = pitch * angle.cos();
            let y = pitch * angle.sin();
            let hole = p
                .cuts
                .iter()
                .find(|c| (c.x - x).hypot(c.y - y) < 1e-7)
                .ok_or("Hole pattern does not match the 45-degree fixture")?;
            if hole.bottom != p.stock.bottom
                || hole.h != hole.w
                || (hole.r - radius - PIN_GAP).abs() > 1e-7
            {
                return Err("Fixture requires matching circular through holes".into());
            }
            margin = margin.min(
                hole.r
                    - radius
                    - (hole.x - x).hypot(hole.y - y)
                    - 2. * RADIUS_ERROR
                    - LOCATION_ERROR,
            );
        }
        if margin <= 0. {
            return Err("No worst-case pin clearance".into());
        }
        Ok(Self {
            pitch,
            radius,
            thickness: -2. * p.stock.bottom,
            margin,
        })
    }

    pub(super) fn build(&self) -> (String, String, String, Value) {
        // Two tangent stops approximate the sides of the +X hole over the
        // small torsional backlash. A spherical pin section keeps contact
        // independent of the display mesh and its convex hull.
        let x = self.pitch * 0.001;
        let r = self.radius * 0.001;
        let z = self.thickness * 0.0005;
        let y = r + PIN_GAP * 0.001 + 0.0005;
        let walls = format!(
            r#"<geom name="stop_pos" group="3" type="box" size="{r} 0.0005 {z}" pos="{x} {y} 0" condim="1" solref="0.003 1"/><geom name="stop_neg" group="3" type="box" size="{r} 0.0005 {z}" pos="{x} -{y} 0" condim="1" solref="0.003 1"/>"#
        );
        let asset = format!(
            r#"<mesh name="pin_mesh" scale="{r} {r} {z}" vertex="1 0 -1 .707107 .707107 -1 0 1 -1 -.707107 .707107 -1 -1 0 -1 -.707107 -.707107 -1 0 -1 -1 .707107 -.707107 -1 1 0 1.4 .707107 .707107 1.4 0 1 1.4 -.707107 .707107 1.4 -1 0 1.4 -.707107 -.707107 1.4 0 -1 1.4 .707107 -.707107 1.4"/>"#
        );
        // A 140 g hub and a 60 g pin carriage. The offset matters to the
        // contact solver, since a hinge with its mass exactly on the axis
        // has zero translational inverse mass at the center of mass.
        let center = 0.3 * x;
        let shift = 0.042 * x * x;
        let (iy, iz) = (0.0006 + shift, 0.001 + shift);
        let follower = format!(
            r#"<body name="follower"><joint name="passive" type="hinge" axis="0 0 1" stiffness="0.04" damping="0.01"/><inertial pos="{center} 0 0" mass="0.2" diaginertia="0.0006 {iy} {iz}"/><geom name="load_pin" group="3" type="sphere" size="{r}" pos="{x} 0 0" condim="1" solref="0.003 1"/><geom name="pin_display" type="mesh" mesh="pin_mesh" pos="{x} 0 0" contype="0" conaffinity="0" rgba="1 .4 .05 1"/></body>"#
        );
        (
            asset,
            walls,
            follower,
            json!({"holes":8,"pitch_radius_mm":self.pitch,"pin_radius_mm":self.radius,
        "radial_gap_mm":PIN_GAP,"radius_allowance_mm":RADIUS_ERROR,"position_allowance_mm":LOCATION_ERROR,
        "worst_case_clearance_mm":self.margin,"spring_nm_rad":0.04,"loaded_hole":"+X",
        "contact_model":"torsional tangent stops"}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::{recipes, Recipe};
    use super::*;
    fn design(name: &str) -> Recipe {
        recipes().into_iter().find(|r| r.name == name).unwrap()
    }

    #[test]
    fn rejects_thin_web_and_checks_worst_case_boundary() {
        let flange = design("mounting flange");
        // Two times (pitch radius - hole radius - required web).
        let limit = 2. * (50.16 - 5.94 - 0.60);
        for (bore, pass) in [(88.42, false), (limit + 0.001, false), (limit, true)] {
            let s = flange.solid(flange.size, bore).unwrap();
            assert_eq!(s.screen(true).is_ok(), pass, "bore {bore}");
        }
        let mut tray = design("socket tray");
        // A blind pocket leaving a nominal floor of only 0.48 mm.
        tray.cuts[0][4] = 98;
        assert!(tray.solid(tray.size, 0.).unwrap().screen(false).is_err());
        let mut tray = design("socket tray");
        // Move the outer holes to leave a 0.2 mm edge margin.
        tray.cuts[4][0] = 47;
        assert!(tray.solid(tray.size, 0.).unwrap().screen(false).is_err());
        let sleeve = design("finned sleeve");
        assert!(sleeve
            .solid([84., 84., 5.], 28.)
            .unwrap()
            .screen(false)
            .is_err());
    }

    #[test]
    fn pin_fit_checks_every_location_and_through_depth() {
        let flange = design("mounting flange");
        let Solid::Mill(p) = flange.solid(flange.size, flange.bore).unwrap() else {
            unreachable!()
        };
        let pin = Pin::fit(&p).unwrap();
        assert!((pin.margin - 0.04).abs() < 1e-9);
        for i in 1..9 {
            let mut off = p.clone();
            off.cuts[i].x += 0.1;
            assert!(Pin::fit(&off).is_err());
            let mut blind = p.clone();
            blind.cuts[i].bottom += 1.;
            assert!(Pin::fit(&blind).is_err());
        }
    }
}
