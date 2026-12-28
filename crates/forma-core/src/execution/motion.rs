//! Configuration-pinned measured motion envelopes. No commanded pose or
//! predicted trajectory can stand in for a measured sample.
use super::{fail, Axis, Error, Feedback};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    enforce_axis_bounds: bool,
    projections: Vec<Projection>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Projection {
    body: String,
    reference: String,
    direction: [f64; 3],
    minimum_mm: f64,
    maximum_mm: f64,
}

#[derive(Clone)]
struct Bound {
    body: String,
    reference: String,
    components: Vec<(String, String, f64)>,
    minimum: f64,
    maximum: f64,
}

#[derive(Clone, Default)]
pub(super) struct Motion {
    axes: bool,
    bounds: Vec<Bound>,
}

impl Motion {
    pub(super) fn compile(config: &Value) -> Result<Self, Error> {
        let Some(value) = config.get("motion_limits") else {
            return Ok(Self::default());
        };
        let spec: Spec =
            serde_json::from_value(value.clone()).map_err(|_| fail("Malformed motion limits"))?;
        let mut bounds = Vec::new();
        for p in spec.projections {
            let norm = p.direction.iter().map(|v| v * v).sum::<f64>();
            if p.body.is_empty()
                || p.reference.is_empty()
                || p.body == p.reference
                || !norm.is_finite()
                || (norm - 1.).abs() > 1e-9
                || !p.minimum_mm.is_finite()
                || !p.maximum_mm.is_finite()
                || p.minimum_mm > p.maximum_mm
            {
                return Err(fail("Invalid motion projection"));
            }
            let components = ['x', 'y', 'z']
                .into_iter()
                .zip(p.direction)
                .filter(|(_, scale)| *scale != 0.)
                .map(|(k, scale)| {
                    (
                        format!("body:{}:{k}_mm", p.body),
                        format!("body:{}:{k}_mm", p.reference),
                        scale,
                    )
                })
                .collect();
            bounds.push(Bound {
                body: p.body,
                reference: p.reference,
                components,
                minimum: p.minimum_mm,
                maximum: p.maximum_mm,
            });
        }
        Ok(Self {
            axes: spec.enforce_axis_bounds,
            bounds,
        })
    }

    pub(super) fn check(&self, axes: &[Axis], f: &Feedback) -> Result<(), Error> {
        if self.axes {
            for axis in axes {
                let measured = f.positions[&axis.axis_id];
                if measured < axis.minimum || measured > axis.maximum {
                    return Err(fail(&format!(
                        "Motion axis {} at {:.6} outside [{}, {}]",
                        axis.axis_id, measured, axis.minimum, axis.maximum
                    )));
                }
            }
        }
        for bound in &self.bounds {
            let mut measured = 0.;
            for (body, reference, scale) in &bound.components {
                let get = |key: &String| {
                    f.observations
                        .get(key)
                        .ok_or_else(|| fail("Motion projection observation missing"))
                };
                measured += (get(body)? - get(reference)?) * scale;
            }
            if !measured.is_finite() || measured < bound.minimum || measured > bound.maximum {
                return Err(fail(&format!(
                    "Motion projection {} relative to {} at {:.6} mm outside [{}, {}]",
                    bound.body, bound.reference, measured, bound.minimum, bound.maximum
                )));
            }
        }
        Ok(())
    }
}
