//! Bounded model-independent inverse kinematics. Hosts supply scratch FK, never live state.
use crate::Error;

fn fail(message: &str) -> Error {
    Error::new("IK", "manipulation", message)
}

/// A scalar joint in engine units (radians or meters).
#[derive(Clone, Copy, Debug)]
pub struct Joint {
    /// Starting measured position.
    pub initial: f64,
    /// Authorized lower bound.
    pub minimum: f64,
    /// Authorized upper bound.
    pub maximum: f64,
}

/// A Cartesian goal in model-world meters, optionally with a tool-local Z direction.
#[derive(Clone, Copy, Debug)]
pub struct Goal {
    /// Position in model coordinates.
    pub position: [f64; 3],
    /// Desired tool Z direction in model coordinates, if constrained.
    pub tool_z: Option<[f64; 3]>,
}

/// Scratch forward-kinematics sample.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    /// TCP position in meters.
    pub position: [f64; 3],
    /// TCP local Z direction in world coordinates.
    pub tool_z: [f64; 3],
}

/// A converged numerical solution; not a collision-free path certificate.
#[derive(Clone, Debug)]
pub struct Solution {
    /// Joint values in input order.
    pub joints: Vec<f64>,
    /// Position residual in meters.
    pub error_m: f64,
    /// Direction residual as Euclidean unit-vector distance.
    pub direction_error: f64,
}

fn norm(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// Resolve an authorized scene-space query through a host-owned scratch FK adapter.
/// Axis names, units, limits and tool identity are supplied exclusively by the pinned contract.
pub fn solve_scoped(
    config: &serde_json::Value,
    request: &crate::observation::ObservationRequest,
    feedback: &crate::execution::Feedback,
    position_scene_m: [f64; 3],
    tool_z_scene: Option<[f64; 3]>,
    mut fk: impl FnMut(&std::collections::BTreeMap<String, f64>) -> Result<Pose, Error>,
) -> Result<serde_json::Value, Error> {
    let contract = &config["cartesian"];
    let site = request
        .scope
        .tcp_site
        .as_ref()
        .ok_or_else(|| fail("No authorized TCP"))?;
    if contract["site"].as_str() != Some(site.as_str()) {
        return Err(fail("Cartesian TCP not authorized"));
    }
    let ids = contract["axes"]
        .as_array()
        .ok_or_else(|| fail("Missing Cartesian axes"))?;
    let mut axes = Vec::new();
    let mut joints = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for id in ids {
        let id = id.as_str().ok_or_else(|| fail("Invalid Cartesian axis"))?;
        if !seen.insert(id)
            || !request.scope.axes.contains(id)
            || request.scope.gripper_axes.contains(id)
        {
            return Err(fail("Unauthorized or duplicate Cartesian axis"));
        }
        let axis = config["definition"]["axes"]
            .as_array()
            .and_then(|a| a.iter().find(|a| a["axis_id"] == id))
            .ok_or_else(|| fail("Missing axis limits"))?;
        let factor = match axis["unit"].as_str() {
            Some("degree") => std::f64::consts::PI / 180.0,
            Some("mm") => 0.001,
            _ => return Err(fail("Unsupported IK axis unit")),
        };
        joints.push(Joint {
            initial: *feedback
                .positions
                .get(id)
                .ok_or_else(|| fail("Missing measured joint"))?
                * factor,
            minimum: axis["minimum"]
                .as_f64()
                .ok_or_else(|| fail("Missing lower limit"))?
                * factor,
            maximum: axis["maximum"]
                .as_f64()
                .ok_or_else(|| fail("Missing upper limit"))?
                * factor,
        });
        axes.push((id.to_string(), factor));
    }
    request.frame.validate()?;
    let inverse = |v: [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|i| (0..3).map(|j| request.frame.rotation[j][i] * v[j]).sum())
    };
    let goal = Goal {
        position: inverse(std::array::from_fn(|i| {
            position_scene_m[i] - request.frame.translation_m[i]
        })),
        tool_z: tool_z_scene.map(inverse),
    };
    let solution = solve(&joints, goal, |q| {
        fk(&axes
            .iter()
            .zip(q)
            .map(|((id, _), v)| (id.clone(), *v))
            .collect())
    })?;
    let targets: std::collections::BTreeMap<_, _> = axes
        .iter()
        .zip(&solution.joints)
        .map(|((id, factor), value)| (id.clone(), value / factor))
        .collect();
    Ok(
        serde_json::json!({"reachable":true,"targets":targets,"position_error_m":solution.error_m,
        "direction_error":solution.direction_error,"executed":false,"path_verified":false}),
    )
}

fn residual(goal: Goal, pose: Pose) -> [f64; 6] {
    std::array::from_fn(|i| {
        if i < 3 {
            goal.position[i] - pose.position[i]
        } else {
            goal.tool_z
                .map_or(0.0, |z| 0.08 * (z[i - 3] - pose.tool_z[i - 3]))
        }
    })
}

/// Solve with damped least squares, finite-difference Jacobian and bounded line search.
/// Failure means no solution found by this local search, not proof of unreachability.
pub fn solve(
    joints: &[Joint],
    goal: Goal,
    mut fk: impl FnMut(&[f64]) -> Result<Pose, Error>,
) -> Result<Solution, Error> {
    if joints.is_empty()
        || joints.len() > 32
        || !goal.position.iter().all(|v| v.is_finite())
        || goal
            .tool_z
            .is_some_and(|z| !z.iter().all(|v| v.is_finite()) || (norm(z) - 1.0).abs() > 1e-6)
        || joints.iter().any(|j| {
            ![j.initial, j.minimum, j.maximum]
                .iter()
                .all(|v| v.is_finite())
                || j.minimum >= j.maximum
        })
    {
        return Err(fail("Invalid IK goal or joint limits"));
    }
    let n = joints.len();
    let mut q: Vec<f64> = joints
        .iter()
        .map(|j| j.initial.clamp(j.minimum, j.maximum))
        .collect();
    for _ in 0..240 {
        let pose = fk(&q)?;
        let r = residual(goal, pose);
        if !r.iter().all(|v| v.is_finite()) {
            return Err(fail("Nonfinite kinematics"));
        }
        let error_m = norm([r[0], r[1], r[2]]);
        let direction_error = norm([r[3], r[4], r[5]]) / 0.08;
        if error_m <= 0.0005 && direction_error <= 0.015 {
            return Ok(Solution {
                joints: q,
                error_m,
                direction_error,
            });
        }
        let mut jac = vec![[0.0; 6]; n];
        for (i, j) in joints.iter().enumerate() {
            let h = ((j.maximum - j.minimum) * 1e-4).clamp(1e-7, 1e-4);
            let mut probe = q.clone();
            probe[i] = (q[i] + h).min(j.maximum);
            if probe[i] == q[i] {
                probe[i] = (q[i] - h).max(j.minimum);
            }
            let delta = probe[i] - q[i];
            if delta == 0.0 {
                continue;
            }
            let rr = residual(goal, fk(&probe)?);
            for k in 0..6 {
                jac[i][k] = (r[k] - rr[k]) / delta;
            }
        }
        // Solve (J J^T + lambda^2 I) y = r, then dq = J^T y.
        let mut a = [[0.0; 7]; 6];
        for i in 0..6 {
            for j in 0..6 {
                a[i][j] =
                    jac.iter().map(|c| c[i] * c[j]).sum::<f64>() + if i == j { 1e-6 } else { 0.0 };
            }
            a[i][6] = r[i];
        }
        for i in 0..6 {
            let pivot = (i..6)
                .max_by(|&x, &y| a[x][i].abs().total_cmp(&a[y][i].abs()))
                .unwrap();
            a.swap(i, pivot);
            let divisor = a[i][i];
            if !divisor.is_finite() || divisor.abs() < 1e-15 {
                return Err(fail("Singular IK system"));
            }
            for value in &mut a[i][i..] {
                *value /= divisor;
            }
            let row = a[i];
            for (j, other) in a.iter_mut().enumerate() {
                if j != i {
                    let factor = other[i];
                    for k in i..7 {
                        other[k] -= factor * row[k];
                    }
                }
            }
        }
        let dq: Vec<f64> = jac
            .iter()
            .map(|c| (0..6).map(|k| c[k] * a[k][6]).sum())
            .collect();
        // Scale the entire DLS direction to respect step bounds. Clipping each
        // joint independently can rotate a descent direction into an ascent
        // direction, especially near a singular or nearly straight arm.
        let step_scale = joints
            .iter()
            .zip(&dq)
            .filter(|(_, delta)| delta.abs() > 0.0)
            .map(|(joint, delta)| (joint.maximum - joint.minimum) * 0.15 / delta.abs())
            .fold(1.0_f64, f64::min);
        let cost = r.iter().map(|v| v * v).sum::<f64>();
        let mut accepted = false;
        for scale in [1.0, 0.5, 0.25, 0.125, 0.0625] {
            let candidate: Vec<f64> = q
                .iter()
                .zip(joints)
                .zip(&dq)
                .map(|((&x, j), &d)| (x + scale * step_scale * d).clamp(j.minimum, j.maximum))
                .collect();
            let next = residual(goal, fk(&candidate)?)
                .iter()
                .map(|v| v * v)
                .sum::<f64>();
            if next < cost - 1e-15 {
                q = candidate;
                accepted = true;
                break;
            }
        }
        if !accepted {
            break;
        }
    }
    Err(fail("No IK solution found within bounded local search"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solves_two_link_arm_and_rejects_unreachable_goal() {
        let joints = [Joint {
            initial: 0.3,
            minimum: -2.0,
            maximum: 2.0,
        }; 2];
        let fk = |q: &[f64]| {
            Ok(Pose {
                position: [
                    0.1 * q[0].cos() + 0.1 * (q[0] + q[1]).cos(),
                    0.1 * q[0].sin() + 0.1 * (q[0] + q[1]).sin(),
                    0.0,
                ],
                tool_z: [0.0, 0.0, 1.0],
            })
        };
        let result = solve(
            &joints,
            Goal {
                position: [0.12, 0.10, 0.0],
                tool_z: None,
            },
            fk,
        )
        .unwrap();
        assert!(result.error_m <= 0.0005);
        assert!(solve(
            &joints,
            Goal {
                position: [1.0, 0.0, 0.0],
                tool_z: None
            },
            fk
        )
        .is_err());
    }
}
