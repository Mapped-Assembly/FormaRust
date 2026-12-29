//! Static narrow phase over declared physical features. Broad bounds only
//! discard work when they cannot improve the witness or violate the gap.
use super::{
    binding, proximity, solid, unresolved, Bound, Frame, Geometry, PairOrder, Rule, Surface,
    Triangle, Units,
};
use crate::{frames::transform_point, Error, Scene};
use serde::Serialize;
use serde_json::json;

/// Snapshot evidence in the native scene's Y-up basis.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FitReport {
    /// Phase used for contact permissions and pair activation.
    pub phase: String,
    /// Always false. A pose test cannot verify an intervening motion.
    pub path_verified: bool,
    /// Includes inactive bindings, in rule ID order.
    pub pairs: Vec<PairFit>,
}

/// Bound intent and evidence for one pair.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PairFit {
    /// Includes both stable selectors with their validated revisions.
    pub rule: Rule,
    /// Only an active rule receives a fit check.
    pub active: bool,
    /// Closest surface pair at this pose. Absent for inactive rules.
    pub closest: Option<Witness>,
}

/// Points on the supplied triangles before applying shell thickness.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Witness {
    /// First feature ID.
    pub a_feature: String,
    /// Second feature ID.
    pub b_feature: String,
    /// Triangle index in the first feature.
    pub a_triangle: usize,
    /// Triangle index in the second feature.
    pub b_triangle: usize,
    /// World point on the first triangle in mm.
    pub point_a_mm: [f64; 3],
    /// World point on the second triangle in mm.
    pub point_b_mm: [f64; 3],
    /// Boundary distance less the combined shell radii. Undefined for
    /// containment or intersecting solid interiors.
    pub gap_mm: Option<f64>,
    /// Effective gap for this feature pair in the current phase.
    pub required_gap_mm: f64,
    /// True only at a designated contact interface.
    pub contact_allowed: bool,
}

struct Face<'a> {
    feature: &'a str,
    index: usize,
    lo: [f64; 3],
    hi: [f64; 3],
}

impl<'a> Face<'a> {
    fn new(feature: &'a str, index: usize, [p, q, r]: Triangle) -> Result<Self, Error> {
        let edge = |a: [f64; 3], b: [f64; 3]| [0, 1, 2].map(|i| a[i] - b[i]);
        let [x, y, z] = edge(q, p);
        let [u, v, w] = edge(r, p);
        let normal = [y * w - z * v, z * u - x * w, x * v - y * u];
        let norm2 = |d: [f64; 3]| d.iter().map(|x| x * x).sum::<f64>();
        let longest = [edge(q, p), edge(r, p), edge(r, q)]
            .map(norm2)
            .into_iter()
            .fold(0., f64::max);
        // Reject ill-conditioned triangles, including collapsed attachments.
        if norm2(normal) <= longest * (1e-12_f64.max(longest * 1e-20)) {
            return Err(unresolved(
                feature,
                "Degenerate or ill-conditioned triangle",
            ));
        }
        Ok(Self {
            feature,
            index,
            lo: [0, 1, 2].map(|i| p[i].min(q[i]).min(r[i])),
            hi: [0, 1, 2].map(|i| p[i].max(q[i]).max(r[i])),
        })
    }

    fn beyond(&self, other: &Self, limit: f64) -> bool {
        (0..3).any(|i| self.lo[i] - other.hi[i] > limit || other.lo[i] - self.hi[i] > limit)
    }
}

pub(super) struct Mesh<'a> {
    triangles: Vec<Triangle>,
    faces: Vec<Face<'a>>,
    radius: f64,
}

impl<'a> Mesh<'a> {
    pub(super) fn resolve(
        s: &'a Surface,
        scene: &Scene,
        transforms: &mut usize,
    ) -> Result<Self, Error> {
        s.local_frame.validate(&s.id)?;
        let radius = match s.geometry {
            Geometry::Solid {} => 0.,
            Geometry::Shell { thickness_mm } if thickness_mm.is_finite() && thickness_mm > 0. => {
                if !(1e-6..=1e6).contains(&thickness_mm) {
                    return Err(unresolved(&s.id, "Unsupported shell thickness"));
                }
                thickness_mm / 2.
            }
            _ => {
                return Err(binding(
                    &s.id,
                    "Shell requires positive finite thickness in mm",
                ))
            }
        };
        let count: usize = s.features.iter().map(|f| f.triangles.len()).sum();
        if count > 32768 || (radius == 0. && count > 128) {
            return Err(unresolved(&s.id, "Surface exceeds the static face budget"));
        }
        let mut chain = vec![&s.local_frame];
        let mut frame = Some(s.instance_id.as_str());
        while let Some(id) = frame {
            let (pose, parent) = scene.frame_step(id)?;
            chain.push(pose);
            frame = parent;
        }
        let work = count.saturating_mul(3).saturating_mul(chain.len());
        *transforms = transforms
            .checked_sub(work)
            .ok_or_else(|| unresolved(&s.id, "Surface transform budget exhausted"))?;
        let order = s.feature_order();
        if radius == 0. {
            // Topology is defined before frame changes. Rotating coplanar
            // vertices individually can introduce tiny apparent concavities.
            let authored: Vec<_> = order
                .iter()
                .flat_map(|&i| s.features[i].triangles.iter().copied())
                .collect();
            solid::validate(&authored).map_err(|reason| unresolved(&s.id, reason))?;
        }
        let mut triangles = Vec::with_capacity(count);
        let mut faces = Vec::with_capacity(count);
        for id in order {
            let feature = &s.features[id];
            if feature.triangles.is_empty() {
                return Err(binding(&feature.id, "Empty feature"));
            }
            for (index, mut tri) in feature.triangles.iter().copied().enumerate() {
                for p in &mut tri {
                    let mm = match s.units {
                        Units::Metres => p.map(|v| v * 1000.),
                        Units::Millimetres => *p,
                    };
                    let in_basis = match s.frame {
                        Frame::InstanceYUp => mm.map(|x| x / 1000.),
                        Frame::CadZUp => crate::forma_point_to_oi(mm)?,
                    };
                    // Check each intermediate pose. Large cancelling offsets can
                    // erase a small physical displacement before the final frame.
                    let mut world = in_basis;
                    for pose in &chain {
                        if world
                            .iter()
                            .chain(&pose.translation_m)
                            .any(|v| v.abs() > 1000.)
                        {
                            return Err(unresolved(
                                &s.id,
                                "Frame exceeds supported coordinate range",
                            ));
                        }
                        world = transform_point(pose, world)?;
                    }
                    *p = world.map(|v| v * 1000.);
                    if p.iter()
                        .any(|x| *x != 0. && !(1e-80..=1e6).contains(&x.abs()))
                    {
                        return Err(unresolved(
                            &s.id,
                            "World coordinate outside supported range",
                        ));
                    }
                }
                faces.push(Face::new(&feature.id, index, tri)?);
                triangles.push(tri);
            }
        }
        Ok(Self {
            triangles,
            faces,
            radius,
        })
    }
}

pub(super) fn check<'a>(
    phase: &str,
    pairs: impl Iterator<Item = (&'a Rule, &'a Bound<'a>, &'a Bound<'a>)>,
) -> Result<FitReport, Error> {
    let mut report = FitReport {
        phase: phase.into(),
        path_verified: false,
        pairs: Vec::new(),
    };
    let mut budget = Budget {
        bounds: 12_000_000,
        queries: 250_000,
    };
    for (rule, a, b) in pairs {
        let active = rule.active_phases.iter().any(|p| p == phase);
        let closest = if active {
            Some(budget.evaluate(rule, phase, &a.mesh, &b.mesh)?)
        } else {
            None
        };
        report.pairs.push(PairFit {
            rule: rule.clone(),
            active,
            closest,
        });
    }
    Ok(report)
}

struct Budget {
    bounds: usize,
    queries: usize,
}

impl Budget {
    fn evaluate(&mut self, rule: &Rule, phase: &str, a: &Mesh, b: &Mesh) -> Result<Witness, Error> {
        let order = PairOrder::new(rule);
        let (a, b) = order.orient(a, b);
        let exhausted = || unresolved(&rule.id, "Static pair budget exhausted");
        let count = a
            .faces
            .len()
            .checked_mul(b.faces.len())
            .ok_or_else(exhausted)?;
        self.bounds = self.bounds.checked_sub(count).ok_or_else(exhausted)?;
        let solid_relation = if a.radius == 0. && b.radius == 0. {
            Some(solid::relation(&a.triangles, &b.triangles))
        } else {
            None
        };
        // For a disconnected shell, localize the diagnosis to a triangle
        // actually inside the solid. An unrelated outer patch may be closer.
        let inside = |mesh: &Mesh, other: &Mesh| {
            if other.radius != 0. || mesh.radius == 0. {
                return None;
            }
            mesh.triangles
                .iter()
                .position(|face| face.iter().any(|&p| solid::inside(&other.triangles, p)))
        };
        let (embedded_a, embedded_b) = (inside(a, b), inside(b, a));
        let interior = solid_relation == Some(solid::Relation::Overlapping)
            || embedded_a.is_some()
            || embedded_b.is_some();
        // Keep the residual so rounding the combined thickness cannot
        // turn a small overlap into a permitted contact.
        let [radii, residual] = super::two_sum(a.radius, b.radius);
        let mut best = None;
        let mut distance = f64::INFINITY;
        for (i, (fa, &ta)) in a.faces.iter().zip(&a.triangles).enumerate() {
            if embedded_a.is_some_and(|index| i != index) {
                continue;
            }
            for (j, (fb, &tb)) in b.faces.iter().zip(&b.triangles).enumerate() {
                if embedded_b.is_some_and(|index| j != index) {
                    continue;
                }
                // Even after finding a permitted touch, check every other
                // feature close enough to violate the full free gap.
                if fa.beyond(fb, distance.max(rule.required_gap_mm + radii) + 1e-9) {
                    continue;
                }
                self.queries = self.queries.checked_sub(1).ok_or_else(exhausted)?;
                let (p, q) = proximity::closest(ta, tb);
                let d = (0..3).map(|i| (p[i] - q[i]).powi(2)).sum::<f64>().sqrt();
                if !d.is_finite() {
                    return Err(unresolved(&rule.id, "Unresolved triangle distance"));
                }
                let (fa, fb) = order.orient(fa, fb);
                let contact = rule.contacts.iter().any(|c| {
                    c.phase == phase && c.a_feature == fa.feature && c.b_feature == fb.feature
                });
                let required = if contact { 0. } else { rule.required_gap_mm };
                let [difference, roundoff] = super::two_sum(d, -radii);
                let gap = difference + (roundoff - residual);
                let reason = if interior {
                    None
                } else if gap < 0. {
                    Some("shell_overlap")
                } else if !contact && gap <= 1e-9 {
                    Some("unapproved_touch")
                } else if gap < required {
                    Some("insufficient_gap")
                } else {
                    None
                };
                if d < distance || reason.is_some() {
                    let (p, q) = order.orient(p, q);
                    let witness = Witness {
                        a_feature: fa.feature.into(),
                        b_feature: fb.feature.into(),
                        a_triangle: fa.index,
                        b_triangle: fb.index,
                        point_a_mm: p,
                        point_b_mm: q,
                        gap_mm: (!interior).then_some(gap),
                        required_gap_mm: required,
                        contact_allowed: contact,
                    };
                    if let Some(reason) = reason {
                        return Err(conflict(rule, phase, &witness, reason));
                    }
                    distance = d;
                    best = Some(witness);
                }
            }
        }
        let witness = best.ok_or_else(|| unresolved(&rule.id, "No triangle witness"))?;
        if interior {
            return Err(conflict(rule, phase, &witness, "interior_overlap"));
        }
        if solid_relation == Some(solid::Relation::Touching) && distance > 1e-9 {
            return Err(unresolved(&rule.id, "Could not localize solid contact"));
        }
        Ok(witness)
    }
}

fn conflict(rule: &Rule, phase: &str, w: &Witness, reason: &str) -> Error {
    let mut error = Error::new(
        "NON_PENETRATION",
        &rule.id,
        &format!(
            "{} / {} conflicts with {} / {} ({reason})",
            rule.a.surface_id, w.a_feature, rule.b.surface_id, w.b_feature
        ),
    );
    let mut details = json!(w);
    details["rule_id"] = json!(rule.id);
    details["phase"] = json!(phase);
    details["a"] = json!(rule.a);
    details["b"] = json!(rule.b);
    details["reason"] = json!(reason);
    details["response"] = json!(rule.response);
    details["motion_model"] = json!(rule.motion_model);
    details["path_verified"] = json!(false);
    error.details = Some(Box::new(details));
    error
}
