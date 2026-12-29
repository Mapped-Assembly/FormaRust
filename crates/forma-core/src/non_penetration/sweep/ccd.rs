//! A sampled distance can propose a separating axis or demonstrate a block.
//! To grant clearance, check every vertex against that axis over the whole
//! interval. Unproven intervals are split in time order, never skipped.
use super::{
    motion::{sub, Body, Point, GUARD},
    ShellRule, Stats, Witness,
};
use crate::non_penetration::{proximity, solid, two_sum, Contact, PairOrder, Triangle};

type Candidate = (usize, usize);
type Result<T> = std::result::Result<T, &'static str>;

pub(super) struct Hit {
    pub lo: f64,
    pub hi: f64,
    pub witness: Witness,
    pub reason: &'static str,
}

pub(super) struct Work {
    visits: usize,
    pairs: usize,
    queries: usize,
}

impl Work {
    pub fn new(queries: usize) -> Self {
        Self {
            visits: 2_000_000,
            pairs: 250_000,
            queries,
        }
    }

    pub fn pair(
        &mut self,
        rule: ShellRule<'_>,
        permissions: Option<(&str, &[Contact])>,
        a: &Body,
        b: &Body,
        stats: &mut Stats,
    ) -> Result<Option<Hit>> {
        let order = PairOrder(rule.a > rule.b);
        let (a, b) = order.orient(a, b);
        stats.possible_pairs += a.faces.len() as u64 * b.faces.len() as u64;
        // A constant relative pose with exact geometry has the M1 proof.
        if a.fixed && b.fixed && a.error + b.error == 0. {
            return Ok(None);
        }
        let margin = rule.required_gap_mm + a.radius + b.radius;
        let (visits, pairs) = (self.visits, self.pairs);
        let candidates = a
            .bvh
            .candidates(&b.bvh, margin, &mut self.visits, &mut self.pairs);
        stats.node_visits += visits - self.visits;
        stats.candidates += pairs - self.pairs;
        let candidates = candidates.ok_or("Swept BVH budget or numeric envelope exceeded")?;
        let mut check = Check {
            order,
            rule,
            permissions,
            a,
            b,
            stats,
            remaining: &mut self.queries,
        };
        check.interval(0., 1., &candidates, 0)
    }
}

struct Check<'a> {
    order: PairOrder,
    rule: ShellRule<'a>,
    permissions: Option<(&'a str, &'a [Contact])>,
    a: &'a Body<'a>,
    b: &'a Body<'a>,
    stats: &'a mut Stats,
    remaining: &'a mut usize,
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn projection(a: Triangle, b: Triangle, axis: Point) -> f64 {
    let min_b = b
        .map(|p| dot(p, axis))
        .into_iter()
        .fold(f64::INFINITY, f64::min);
    let max_a = a
        .map(|p| dot(p, axis))
        .into_iter()
        .fold(f64::NEG_INFINITY, f64::max);
    min_b - max_a
}

struct Sample {
    a: Triangle,
    b: Triangle,
    p: Point,
    q: Point,
    distance: f64,
}

impl Check<'_> {
    fn sample(&mut self, (i, j): Candidate, u: f64) -> Result<Sample> {
        *self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or("Triangle query budget exhausted")?;
        self.stats.queries += 1;
        let a = self.a.at(i, u)?;
        let b = self.b.at(j, u)?;
        let (p, q) = proximity::closest(a, b);
        let d = sub(q, p);
        let distance = dot(d, d).sqrt();
        if !distance.is_finite() {
            return Err("Non-finite triangle distance");
        }
        Ok(Sample {
            a,
            b,
            p,
            q,
            distance,
        })
    }

    fn clearance(&self, (i, j): Candidate) -> (bool, f64) {
        let (a, b) = self
            .order
            .orient(self.a.faces[i].feature, self.b.faces[j].feature);
        let contact = self.permissions.is_some_and(|(phase, contacts)| {
            contacts
                .iter()
                .any(|c| c.phase == phase && c.a_feature == a && c.b_feature == b)
        });
        (
            contact,
            if contact {
                0.
            } else {
                self.rule.required_gap_mm
            },
        )
    }

    fn separated(&mut self, pair: Candidate, lo: f64, hi: f64) -> Result<bool> {
        let (i, j) = pair;
        let (contact, required) = self.clearance(pair);
        let radii = self.a.radius + self.b.radius;
        let errors = self.a.error + self.b.error;
        let limit = radii + required;
        let sample = self.sample(pair, (lo + hi) * 0.5)?;
        if sample.distance <= GUARD {
            return Ok(false);
        }
        let axis = sub(sample.q, sample.p).map(|x| x / sample.distance);
        let h = hi - lo;
        let padding = self.a.faces[i].sag(h) + self.b.faces[j].sag(h) + errors + GUARD;
        let mut ends = [0.; 2];
        for (k, u) in [lo, hi].into_iter().enumerate() {
            ends[k] = projection(self.a.at(i, u)?, self.b.at(j, u)?, axis);
        }
        // At each endpoint every B vertex projects beyond every A vertex.
        // Each corresponding difference varies linearly between the two
        // chords, with the two curvature errors subtracted by triangle inequality.
        if ends.iter().all(|d| *d > limit + padding) {
            // Independently bound the displacement of both triangles from
            // the midpoint. This veto uses no second derivatives or endpoints.
            let travel = (self.a.faces[i].speed + self.b.faces[j].speed) * h * 0.5;
            return Ok(projection(sample.a, sample.b, axis) > limit + travel + errors + GUARD);
        }

        // Guard-free equality is restricted to a monotone approach to or
        // departure from the origin plane. With one stationary face and
        // no rotated offsets this is exactly a single translation channel.
        // Two moving planes can round to a spurious touch even if their
        // separately rounded start and end distances agree.
        if errors == 0.
            && (required > 1e-9 || (contact && radii > 0.))
            && axis.iter().filter(|&&v| v != 0.).count() == 1
        {
            let Some(k) = axis.iter().position(|v| v.abs() == 1.) else {
                return Ok(false);
            };
            let (Some(a), Some(b)) = (self.a.plane_track(i, k), self.b.plane_track(j, k)) else {
                return Ok(false);
            };
            let movement = if a == [0.; 2] {
                b.map(|x| x * axis[k])
            } else if b == [0.; 2] {
                a.map(|x| -x * axis[k])
            } else {
                return Ok(false);
            };
            let [r, er] = two_sum(self.a.radius, self.b.radius);
            let [total, eg] = two_sum(r, required);
            let spare = movement.map(|x| x.mul_add(1000., -total));
            return Ok(er == 0.
                && eg == 0.
                && spare.iter().all(|&v| v >= 0.)
                && spare.iter().any(|&v| v > GUARD));
        }
        Ok(false)
    }

    fn conflict(
        &mut self,
        pair: Candidate,
        lo: f64,
        u: f64,
        relation: &mut Option<solid::Relation>,
    ) -> Result<Option<Hit>> {
        let (i, j) = pair;
        let sample = self.sample(pair, u)?;
        let (contact, required) = self.clearance(pair);
        let radii = self.a.radius + self.b.radius;
        let errors = self.a.error + self.b.error;
        let gap = sample.distance - radii;
        let reason = if gap + errors + GUARD < required {
            if gap < 0. {
                "shell_overlap"
            } else {
                "insufficient_gap"
            }
        } else if radii == 0. && required == 0. && errors == 0. && sample.distance <= 1e-9 {
            let triangles = |body: &Body| {
                (0..body.faces.len())
                    .map(|n| body.at(n, u))
                    .collect::<Result<Vec<_>>>()
            };
            // A zero boundary distance alone cannot distinguish legal
            // touching from crossing interiors of closed solids.
            if relation.is_none() {
                *relation = Some(solid::relation(&triangles(self.a)?, &triangles(self.b)?));
            }
            match relation.expect("classified solid pair") {
                solid::Relation::Overlapping => "interior_overlap",
                solid::Relation::Touching if !contact => "unapproved_touch",
                _ => return Ok(None),
            }
        } else {
            return Ok(None);
        };
        let (a, b) = self.order.orient(&self.a.faces[i], &self.b.faces[j]);
        let (point_a_mm, point_b_mm) = self.order.orient(sample.p, sample.q);
        Ok(Some(Hit {
            lo,
            hi: u,
            reason,
            witness: Witness {
                a_feature: a.feature.into(),
                b_feature: b.feature.into(),
                a_triangle: a.index,
                b_triangle: b.index,
                point_a_mm,
                point_b_mm,
                gap_mm: (reason != "interior_overlap").then_some(gap),
                required_gap_mm: required,
                contact_allowed: contact,
            },
        }))
    }

    fn interval(
        &mut self,
        lo: f64,
        hi: f64,
        pairs: &[Candidate],
        depth: u8,
    ) -> Result<Option<Hit>> {
        let mut uncertain = Vec::new();
        for &pair in pairs {
            if !self.separated(pair, lo, hi)? {
                uncertain.push(pair);
            }
        }
        if uncertain.is_empty() {
            return Ok(None);
        }
        let mid = (lo + hi) * 0.5;
        if hi - lo <= 1e-5 {
            // An upper bound needs an actual conflicting witness. When
            // rounding obscures the very first limit, look just beyond the
            // leaf within the requested tolerance. This can only block.
            for u in [mid, hi, (lo + 9.99e-6).min(1.)] {
                let mut relation = None;
                for &pair in &uncertain {
                    if let Some(hit) = self.conflict(pair, lo, u, &mut relation)? {
                        return Ok(Some(hit));
                    }
                }
            }
        }
        if depth >= 32 {
            return Err("Clearance unresolved at the numeric or geometry error bound");
        }
        if let Some(hit) = self.interval(lo, mid, &uncertain, depth + 1)? {
            return Ok(Some(hit));
        }
        self.interval(mid, hi, &uncertain, depth + 1)
    }
}
