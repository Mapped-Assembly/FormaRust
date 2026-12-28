//! Read-only XY planning in metres for a translating rigid footprint.
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
};

/// XY coordinates in metres.
pub type Point = [f64; 2];
type Cell = [i32; 2];

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
/// Closed axis-aligned rectangle.
pub struct Rect {
    /// Lower bounds.
    pub min: Point,
    /// Upper bounds.
    pub max: Point,
}

impl Rect {
    fn valid(self) -> bool {
        (0..2).all(|i| {
            self.min[i].abs() <= 1e6 && self.max[i].abs() <= 1e6 && self.min[i] <= self.max[i]
        })
    }
    fn expand(self, r: f64) -> Self {
        Self {
            min: self.min.map(|v| v - r),
            max: self.max.map(|v| v + r),
        }
    }
    fn contains(self, p: Point) -> bool {
        (0..2).all(|i| p[i] >= self.min[i] && p[i] <= self.max[i])
    }
    // Intersect the entire closed segment with both slabs, including tangency.
    fn intersects(self, a: Point, b: Point) -> bool {
        let (mut enter, mut exit) = (0_f64, 1_f64);
        for i in 0..2 {
            let d = b[i] - a[i];
            if d == 0. {
                if a[i] < self.min[i] || a[i] > self.max[i] {
                    return false;
                }
            } else {
                let u = (self.min[i] - a[i]) / d;
                let v = (self.max[i] - a[i]) / d;
                enter = enter.max(u.min(v));
                exit = exit.min(u.max(v));
            }
        }
        enter <= exit
    }
}

#[derive(Debug, Serialize)]
/// Rigid footprint and obstacles at one instant.
pub struct Snapshot {
    /// Measured body origin.
    pub start: Point,
    /// Conservative horizontal footprint radius.
    pub radius: f64,
    /// Projected obstacles overlapping the carrier height.
    pub obstacles: Vec<Rect>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
/// Search parameters in world coordinates.
pub struct Request {
    /// Outer boundary of the traversable rectangle.
    pub bounds: Rect,
    /// Destination of the body origin.
    pub goal: Point,
    /// Extra horizontal margin in metres.
    pub clearance: f64,
    /// Grid spacing in metres.
    pub resolution: f64,
    /// Node expansion limit, at most 100,000.
    pub max_expansions: usize,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
/// Read-only geometric result.
pub enum Plan {
    /// A path within the snapshot.
    Found {
        /// Exact endpoints and checked intermediate positions.
        waypoints: Vec<Point>,
    },
    /// Invalid geometry, bounds or search limits.
    InvalidInput,
    /// Insufficient clearance at the start.
    BlockedStart,
    /// Insufficient clearance at the destination.
    BlockedGoal,
    /// Search stopped before determining reachability.
    BudgetExhausted,
    /// No route on this lattice at this resolution.
    NoGridPath,
}

/// Deterministic eight-neighbour A*. The lattice is anchored at the measured
/// start. Check the final off-grid connection just like any other edge.
pub fn plan(world: &Snapshot, q: &Request) -> Plan {
    let Snapshot {
        start,
        radius,
        obstacles,
    } = world;
    if !q.bounds.valid()
        || !(1e-6..=1e6).contains(&q.resolution)
        || !(0.0..=1e6).contains(&q.clearance)
        || !(*radius > 0. && *radius <= 1e6)
        || !(1..=100_000).contains(&q.max_expansions)
        || obstacles.len() > 10_000
        || !obstacles.iter().all(|o| o.valid())
        || !q.bounds.contains(*start)
        || !q.bounds.contains(q.goal)
    {
        return Plan::InvalidInput;
    }
    let margin = radius + q.clearance;
    let bounds = q.bounds.expand(-margin);
    let walls: Vec<_> = obstacles.iter().map(|o| o.expand(margin)).collect();
    let clear = |a, b| !walls.iter().any(|o| o.intersects(a, b));
    if !bounds.contains(*start) || !clear(*start, *start) {
        return Plan::BlockedStart;
    }
    if !bounds.contains(q.goal) || !clear(q.goal, q.goal) {
        return Plan::BlockedGoal;
    }
    if clear(*start, q.goal) {
        let mut waypoints = vec![*start, q.goal];
        waypoints.dedup();
        return Plan::Found { waypoints };
    }
    let point = |[x, y]: Cell| {
        [
            start[0] + f64::from(x) * q.resolution,
            start[1] + f64::from(y) * q.resolution,
        ]
    };
    let distance = |p: Point| (p[0] - q.goal[0]).abs().max((p[1] - q.goal[1]).abs()) / q.resolution;
    let origin = [0, 0];
    let mut queue = BinaryHeap::from([Reverse((0_u64, 0_u64, origin))]);
    let mut best = BTreeMap::from([(origin, (0, origin))]);
    // Cap total obstacle work even for dense snapshots.
    let budget = q.max_expansions.min(5_000_000 / walls.len().max(1));
    let mut expanded = 0;
    while let Some(Reverse((_, cost, cell))) = queue.pop() {
        if cost != best[&cell].0 {
            continue;
        }
        if expanded >= budget {
            return Plan::BudgetExhausted;
        }
        expanded += 1;
        let p = point(cell);
        if distance(p) <= 1.000000001 && clear(p, q.goal) {
            let mut waypoints = vec![q.goal];
            let mut cursor = cell;
            while cursor != origin {
                waypoints.push(point(cursor));
                cursor = best[&cursor].1;
            }
            waypoints.push(*start);
            waypoints.reverse();
            waypoints.dedup();
            return Plan::Found { waypoints };
        }
        for dx in -1..=1 {
            for dy in -1..=1 {
                let next = [cell[0] + dx, cell[1] + dy];
                let g = cost + if dx == 0 || dy == 0 { 10 } else { 14 };
                if best.get(&next).is_some_and(|&(old, _)| old <= g) {
                    continue;
                }
                let b = point(next);
                if !bounds.contains(b) || !clear(p, b) {
                    continue;
                }
                best.insert(next, (g, cell));
                let h = (distance(b).floor() as u64).saturating_sub(1) * 10;
                queue.push(Reverse((g + h, g, next)));
            }
        }
    }
    Plan::NoGridPath
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thin_barrier_and_failure_modes() {
        let mut world = Snapshot {
            start: [0., 0.],
            radius: 0.1,
            obstacles: vec![Rect {
                min: [0.45, -2.],
                max: [0.46, 2.],
            }],
        };
        let mut q = Request {
            bounds: Rect {
                min: [-2.; 2],
                max: [2.; 2],
            },
            goal: [1.3, 0.],
            resolution: 1.,
            clearance: 0.,
            max_expansions: 100,
        };
        assert_eq!(plan(&world, &q), Plan::NoGridPath);
        q.max_expansions = 1;
        assert_eq!(plan(&world, &q), Plan::BudgetExhausted);
        q.max_expansions = 100;
        world.radius = 0.5;
        assert_eq!(plan(&world, &q), Plan::BlockedStart);
        world.radius = 0.1;
        q.goal = [0.55, 0.];
        assert_eq!(plan(&world, &q), Plan::BlockedGoal);
        q.resolution = f64::NAN;
        assert_eq!(plan(&world, &q), Plan::InvalidInput);
    }
    #[test]
    fn diagonal_corner_contact_is_blocked() {
        assert!(Rect {
            min: [1., 0.],
            max: [2., 1.]
        }
        .intersects([0., 0.], [2., 2.]));
    }
}
