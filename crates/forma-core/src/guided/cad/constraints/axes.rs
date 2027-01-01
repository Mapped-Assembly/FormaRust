//! Serial, orthogonal stages in the solved CAD frame. Each guide carries
//! everything above it. The zero pose is the STEP assembly.
use super::{scale, Assembly, Motion, EPS, IDENTITY};
use serde_json::{json, Value};
use std::fmt::Write;

pub(crate) struct Axis {
    name: &'static str,
    direction: &'static str,
    limit: f64,
    contact: f64,
    load: f64,
}

impl Axis {
    /// A centered rotary stage sweeps both sides of the axis. Apply the
    /// builder's length tolerance once to the full support width.
    pub(crate) fn rotary_fits(radius_mm: f64, support_width_mm: f64, tolerance_mm: f64) -> bool {
        2. * radius_mm <= support_width_mm + tolerance_mm
    }

    pub(crate) fn workbench(index: usize, limit: f64, contact: f64) -> Self {
        let (name, direction) = [("x", "1 0 0"), ("y", "0 1 0"), ("yaw", "0 0 1")][index];
        Self {
            name,
            direction,
            limit,
            contact,
            load: 0.,
        }
    }
    fn rotary(&self) -> bool {
        self.name == "yaw"
    }
    fn range(&self) -> f64 {
        if self.rotary() {
            self.limit.to_radians()
        } else {
            self.limit * 0.001
        }
    }
    pub fn open(&self, xml: &mut String) {
        let id = self.name;
        let kind = if self.rotary() { "hinge" } else { "slide" };
        let r = self.range();
        write!(xml,r#"<body name="stage_{id}"><joint name="joint_{id}" type="{kind}" axis="{}" range="-{r} {r}"/>"#,self.direction).unwrap();
    }
    pub fn carry(&mut self, mass: f64, iz: f64) {
        self.load += if self.rotary() { iz } else { mass };
    }
    pub fn drive(&self, xml: &mut String) -> Result<Value, String> {
        if !self.load.is_finite() || self.load <= 1e-12 {
            return Err("Invalid driven load".into());
        }
        let (kp, kv) = (1600. * self.load, 72. * self.load);
        let id = self.name;
        let r = self.range();
        write!(xml,r#"<position name="drive_{id}" joint="joint_{id}" kp="{kp}" kv="{kv}" ctrllimited="true" ctrlrange="-{r} {r}"/>"#).unwrap();
        let mut report = json!({"axis_id":id,"limit":self.limit,"kp":kp,"kv":kv,
            "unit":if self.rotary(){"degree"}else{"mm"},"minimum_contact_mm2":self.contact});
        report[if self.rotary() {
            "inertia_kg_m2"
        } else {
            "moving_mass_kg"
        }] = json!(self.load);
        Ok(report)
    }
}

impl Assembly {
    pub(super) fn axes(&self, motion: Motion) -> Result<Vec<Axis>, String> {
        let count = match motion {
            Motion::Xy => 2,
            Motion::Xyc => 3,
            _ => return Ok(vec![]),
        };
        if self.parts.len() <= count {
            return Err(
                "Need a bed, X and Y slides and one additional part per rotary axis".into(),
            );
        }
        let mut axes = vec![];
        for i in 1..self.parts.len() {
            let parent = &self.bodies[i - 1];
            let child = &self.bodies[i];
            let a = parent.pose.point(scale(parent.dims, 0.5));
            let b = child.pose.point(scale(child.dims, 0.5));
            if self.parts[i].supports.as_slice() != std::slice::from_ref(&self.parts[i - 1].id)
                || child.pose.axes != IDENTITY.axes
                || (a[0] - b[0]).abs() > EPS
                || (a[1] - b[1]).abs() > EPS
                || (b[2] - a[2] - (parent.dims[2] + child.dims[2]) * 0.5).abs() > EPS
            {
                return Err(format!(
                    "Mount {} centrally on the preceding part, bottom to top",
                    self.parts[i].id
                ));
            }
            if i > count {
                continue;
            }
            let (name, direction) = [("x", "1 0 0"), ("y", "0 1 0"), ("yaw", "0 0 1")][i - 1];
            let [w, h, _] = child.dims;
            let [pw, ph, _] = parent.dims;
            let limit = if i == 3 {
                let radius = child
                    .curved
                    .as_ref()
                    .map_or_else(|| 0.5 * w.hypot(h), |p| p.swept_radius());
                if !Axis::rotary_fits(radius, pw.min(ph), EPS) {
                    return Err("Rotary swept diameter exceeds supporting face".into());
                }
                100.
            } else {
                let travel = ((parent.dims[i - 1] - child.dims[i - 1]) * 0.45).floor();
                if w > pw || h > ph || !(2.0..=10000.0).contains(&travel) {
                    return Err(format!(
                        "Insufficient {name} guide travel or cross-axis overhang"
                    ));
                }
                travel
            };
            // The moving rectangle stays inside its supporting rectangle for the
            // whole stroke. Subtract *all* missing material on the parent face,
            // a conservative bound even for rotating or perforated interfaces.
            let area = |body: &super::Body, top: bool| {
                if let Some(p) = &body.curved {
                    return p.face_area(top);
                }
                let z = body.pose.origin_mm[2] + if top { body.dims[2] } else { 0. };
                body.cells
                    .iter()
                    .filter(|c| ((if top { c.hi } else { c.lo })[2] - z).abs() < EPS)
                    .map(|c| (c.hi[0] - c.lo[0]) * (c.hi[1] - c.lo[1]))
                    .sum::<f64>()
            };
            let contact = area(child, false) - (pw * ph - area(parent, true)).max(0.);
            if contact <= EPS {
                return Err(format!(
                    "Cannot guarantee material overlap throughout {name} travel"
                ));
            }
            axes.push(Axis {
                name,
                direction,
                limit,
                contact,
                load: 0.,
            });
        }
        Ok(axes)
    }
}
