//! Stage a scene on disposable state. Only a complete proof for the actual
//! segment being committed can replace the authoritative pose.
use super::{unresolved, Decision, Scene, SweepReport, SweepRequest, MAX_QUERIES};
use crate::Error;
use serde::Serialize;

/// Evidence for both the original command and the segment actually granted.
#[derive(Debug, Clone, Serialize)]
pub struct MotionReport {
    /// Original request, including its limiting pair and witness if obstructed.
    pub sweep: SweepReport,
    /// Independent sweep of the shortened command, when attempted.
    pub recheck: Option<SweepReport>,
    /// Fraction of the original command granted. Zero leaves the scene unchanged.
    pub accepted_fraction: f64,
    /// Revision after applying this decision, or the original revision on a stop.
    pub resulting_revision: u64,
}

impl Scene {
    /// Preview exactly what advance_motion would publish without changing the scene.
    pub fn preview_motion(&self, request: &SweepRequest) -> Result<MotionReport, Error> {
        self.stage_motion(request, true).map(|(report, _)| report)
    }

    /// Commit a verified pose or a separately reverified safe prefix. To retry,
    /// target the same endpoint from the returned revision and current skin pins.
    pub fn advance_motion(&mut self, request: &SweepRequest) -> Result<MotionReport, Error> {
        let (report, next) = self.stage_motion(request, true)?;
        if let Some(scene) = next {
            *self = scene;
        }
        Ok(report)
    }

    /// A fixed-step integrator may only publish a whole tick. A kinematic
    /// command can instead be regenerated at a conservative intermediate pose.
    pub(crate) fn stage_motion(
        &self,
        request: &SweepRequest,
        allow_prefix: bool,
    ) -> Result<(MotionReport, Option<Self>), Error> {
        let mut report = MotionReport {
            sweep: self.verify_sweep(request)?,
            recheck: None,
            accepted_fraction: 0.,
            resulting_revision: self.revision,
        };
        let fraction = report.sweep.safe_fraction;
        let mut next = match report.sweep.decision {
            Decision::Verified => self.sample_sweep(request, 1.)?,
            // A retry normalizes a shorter remaining path back to [0,1].
            // Suppress tiny blocked advances in both fraction and world units.
            // A fully verified retreat is never subject to this threshold.
            Decision::Blocked
                if allow_prefix
                    && fraction > 2e-5
                    && fraction * report.sweep.stats.max_vertex_travel_mm > 0.001 =>
            {
                let endpoint = self.sample_sweep(request, fraction)?;
                let mut shorter = request.clone();
                for frame in &mut shorter.frames {
                    frame.end = endpoint.frame_step(&frame.id)?.0.clone();
                }
                let policy = endpoint.non_penetration.as_ref().expect("verified binding");
                for skin in &mut shorter.deformations {
                    let surface = policy
                        .surfaces
                        .iter()
                        .find(|s| s.id == skin.surface_id)
                        .expect("verified skin");
                    skin.features.clone_from(&surface.features);
                    skin.end_revision = surface.revision();
                }
                // Rebuilding the endpoint changes both floating-point arithmetic
                // and the motion bounds. Prove the rebuilt command from scratch.
                shorter.max_queries = request
                    .max_queries
                    .min(MAX_QUERIES)
                    .saturating_sub(report.sweep.stats.queries);
                let check = self.verify_sweep(&shorter)?;
                let verified = check.path_verified;
                report.recheck = Some(check);
                if !verified {
                    return Ok((report, None));
                }
                self.sample_sweep(&shorter, 1.)?
            }
            Decision::Blocked | Decision::Unresolved => return Ok((report, None)),
        };
        next.revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| unresolved("scene_revision", "Motion revision exhausted"))?;
        next.validate_world_frames()?;
        report.accepted_fraction = fraction;
        report.resulting_revision = next.revision;
        Ok((report, Some(next)))
    }
}
