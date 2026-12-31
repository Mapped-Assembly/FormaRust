//! Continuous checks for already posed geometry, independent of any scene.
use super::{binding, ccd, motion::Body, ordered, unresolved, Stats, MAX_QUERIES};
use crate::{identifier, non_penetration::Triangle, Error};
use std::collections::{BTreeMap, BTreeSet};

/// One world-space shell over a normalized time interval. Triangle and corner
/// indices identify the same material points at both ends. The caller supplies
/// this correspondence and bounds any departure from vertex-linear motion.
#[derive(Debug, Clone, Copy)]
pub struct ShellSegment<'a> {
    /// Unique shell name, also used as the feature ID in a conflict witness.
    pub id: &'a str,
    /// Ordered world triangles at time zero in millimetres.
    pub start_mm: &'a [Triangle],
    /// Corresponding world triangles at time one in millimetres.
    pub end_mm: &'a [Triangle],
    /// Symmetric thickness on each side. Zero denotes a sheet without interior.
    pub radius_mm: f64,
    /// Maximum positional error per vertex over the entire segment, including
    /// any deviation from the chord due to rotation or skinning.
    pub error_mm: f64,
}

/// One required separation with no contact exceptions.
#[derive(Debug, Clone, Copy)]
pub struct ShellRule<'a> {
    /// Unique check name.
    pub id: &'a str,
    /// First shell ID.
    pub a: &'a str,
    /// Second shell ID.
    pub b: &'a str,
    /// Strictly positive free space required beyond both shell radii, in mm.
    pub required_gap_mm: f64,
}

/// For all-pairs demo acceptance, use [`verify_complete_shell_sweep`].
///
/// Prove every named pair clear for the entire interval, including both ends.
/// Returns work counts by rule ID only on complete success. All rules share the
/// scene sweep's deterministic BVH and triangle query budgets. No scene state,
/// asset bindings, solid containment or independently replayed poses are implied.
pub fn verify_shell_sweep(
    shells: &[ShellSegment<'_>],
    rules: &[ShellRule<'_>],
) -> Result<BTreeMap<String, Stats>, Error> {
    if rules.is_empty() {
        return Err(binding("rules", "Expected at least one shell rule"));
    }
    let mut bodies = BTreeMap::new();
    let mut vertices = 2_000_000usize;
    for s in ordered(shells, |s| s.id) {
        identifier(s.id, "shell.id")?;
        if bodies.contains_key(s.id) {
            return Err(binding(s.id, "Duplicate shell"));
        }
        if s.start_mm.is_empty() || s.start_mm.len() != s.end_mm.len() {
            return Err(binding(s.id, "Expected nonempty matching shell triangles"));
        }
        if s.start_mm.len() > 32768 {
            return Err(unresolved(s.id, "Shell exceeds the face budget"));
        }
        vertices = vertices
            .checked_sub(6 * s.start_mm.len())
            .ok_or_else(|| unresolved(s.id, "Shell vertex budget exhausted"))?;
        if !(0.0..=1e6).contains(&s.radius_mm) || !(0.0..=1e6).contains(&s.error_mm) {
            return Err(binding(s.id, "Invalid shell radius or error bound"));
        }
        let body = Body::linear(s)?;
        let speed = body.faces.iter().map(|f| f.speed).fold(0., f64::max);
        bodies.insert(s.id, (body, speed));
    }

    let mut work = ccd::Work::new(MAX_QUERIES);
    let mut used = BTreeSet::new();
    let mut pairs = BTreeSet::new();
    let mut results = BTreeMap::new();
    for rule in ordered(rules, |r| r.id) {
        identifier(rule.id, "rule.id")?;
        if results.contains_key(rule.id) {
            return Err(binding(rule.id, "Duplicate shell rule"));
        }
        if !rule.required_gap_mm.is_finite() || rule.required_gap_mm <= 0. {
            return Err(binding(rule.id, "Expected a positive finite shell gap"));
        }
        let mut ids = [rule.a, rule.b];
        ids.sort();
        if rule.a == rule.b || !pairs.insert(ids) {
            return Err(binding(rule.id, "Self-pair or duplicate shell pair"));
        }
        used.extend(ids);
        let (Some((a, va)), Some((b, vb))) = (bodies.get(rule.a), bodies.get(rule.b)) else {
            return Err(binding(rule.id, "Unknown shell"));
        };
        let mut stats = Stats {
            rules: 1,
            max_vertex_travel_mm: va.max(*vb),
            ..Stats::default()
        };
        if let Some(hit) = work
            .pair(*rule, None, a, b, &mut stats)
            .map_err(|why| unresolved(rule.id, why))?
        {
            let mut error = Error::new("NON_PENETRATION", rule.id, hit.reason);
            error.details = Some(Box::new(serde_json::json!({
                "fraction": hit.hi, "witness": hit.witness, "path_verified": false
            })));
            return Err(error);
        }
        results.insert(rule.id.to_owned(), stats);
    }
    if let Some(id) = bodies.keys().find(|id| !used.contains(**id)) {
        return Err(binding(id, "Shell has no protection rule"));
    }
    Ok(results)
}

/// Gate an interval in which every distinct physical shell must stay apart.
///
/// Supply the expected (shell ID, triangle count) inventory from the source
/// assembly independently of the posed collision meshes. Each unordered pair
/// must have one explicit rule at or above the positive clearance floor.
/// A larger per-pair gap is allowed. Missing coverage is a binding failure,
/// never evidence of clearance. See [`verify_shell_sweep`] for motion, budget
/// and containment limits. Counts cannot detect same-size mesh substitutions
/// or a body absent from the source inventory. Check those at the asset boundary.
///
/// Use [`verify_shell_sweep`] for selective rules, e.g. where another guard
/// already handles a contact. This gate has no implicit contact exemptions.
pub fn verify_complete_shell_sweep(
    inventory: &[(&str, usize)],
    shells: &[ShellSegment<'_>],
    rules: &[ShellRule<'_>],
    minimum_gap_mm: f64,
) -> Result<BTreeMap<String, Stats>, Error> {
    if !minimum_gap_mm.is_finite() || minimum_gap_mm <= 0. {
        return Err(binding(
            "minimum_gap_mm",
            "Expected a positive finite clearance floor",
        ));
    }
    if inventory.len() < 2 {
        return Err(binding(
            "inventory",
            "Expected at least two physical shells",
        ));
    }
    let mut expected = BTreeMap::new();
    for &(id, count) in inventory {
        if count == 0 || expected.insert(id, count).is_some() {
            return Err(binding(id, "Empty or duplicate inventory entry"));
        }
    }
    let mut seen = BTreeSet::new();
    for shell in ordered(shells, |s| s.id) {
        let Some(&count) = expected.get(shell.id) else {
            return Err(binding(shell.id, "Unexpected shell"));
        };
        if !seen.insert(shell.id) {
            return Err(binding(shell.id, "Duplicate shell"));
        }
        if shell.start_mm.len() != count || shell.end_mm.len() != count {
            return Err(binding(
                shell.id,
                "Triangle count differs from source inventory",
            ));
        }
    }
    if let Some(id) = expected.keys().find(|id| !seen.contains(**id)) {
        return Err(binding(id, "Missing shell"));
    }

    let mut covered = BTreeSet::new();
    for rule in ordered(rules, |r| r.id) {
        if !rule.required_gap_mm.is_finite() || rule.required_gap_mm < minimum_gap_mm {
            return Err(binding(rule.id, "Rule does not meet the clearance floor"));
        }
        let mut ids = [rule.a, rule.b];
        ids.sort();
        covered.insert(ids);
    }
    // Walk in stable order without allocating a quadratic list of expected
    // pairs. The underlying sweep also rejects duplicates and unknown IDs.
    let mut ids = expected.keys().copied();
    while let Some(a) = ids.next() {
        for b in ids.clone() {
            if !covered.contains(&[a, b]) {
                let mut error = binding("rules", "Missing shell pair");
                error.details = Some(Box::new(serde_json::json!({
                    "surface_ids": [a, b], "path_verified": false
                })));
                return Err(error);
            }
        }
    }
    verify_shell_sweep(shells, rules)
}
