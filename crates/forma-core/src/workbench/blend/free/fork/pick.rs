//! Match the saved counterclockwise roof rings to the current partition.
//! Reordering inputs may change the first corner of a polygon, the order of
//! the junctions and the numbering of both exterior and shared arms.
use super::*;

impl Pair {
    pub(in crate::workbench::blend) fn rebind_linked(
        &self,
        body: Id,
        saved: &str,
        law: Option<&NetworkRadii>,
    ) -> R<Option<NetworkRadii>> {
        let stale = || format!("Edge {saved} changed or split. Reselect the edge");
        let link = self.linked.as_ref().ok_or_else(stale)?;
        let (vertices, edges) = link.permutation(body, self.sign, saved).ok_or_else(stale)?;
        let Some(law) = law else { return Ok(None) };
        if law.vertices.len() != vertices.len() || law.edges.len() != edges.len() {
            return Err(stale());
        }
        Ok(Some(NetworkRadii {
            vertices: vertices.iter().map(|&i| law.vertices[i]).collect(),
            edges: edges.iter().map(|&i| law.edges[i - 1]).collect(),
        }))
    }
}

impl Linked {
    fn permutation(&self, body: Id, sign: f64, saved: &str) -> Option<(Vec<usize>, Vec<usize>)> {
        // Rectangular layouts have fixed corners.
        if !matches!(self.axis, VORONOI | REGIONS | MULTI | CURVED | REPEATED) {
            return None;
        }
        let prefix = format!("{body}/free/linked/{sign}/{}/", self.axis);
        let (rings, slots) = saved.strip_prefix(&prefix)?.split_once('/')?;
        let rings: Vec<Vec<Id>> = serde_json::from_str(rings).ok()?;
        let slots: Vec<Vec<usize>> = serde_json::from_str(slots).ok()?;
        if rings.len() != self.parts.len() || slots.len() != rings.len() {
            return None;
        }
        let mut vertices = Vec::new();
        let mut edges = vec![0; self.edge_count];
        for (ring, arms) in self.owner_ids().iter().zip(&self.arms) {
            let mut found = None;
            for (j, old) in rings.iter().enumerate() {
                if old.len() != ring.len() {
                    continue;
                }
                for shift in 0..old.len() {
                    if ring
                        .iter()
                        .enumerate()
                        .all(|(k, id)| *id == old[(k + shift) % old.len()])
                    {
                        if found.is_some() {
                            return None;
                        }
                        found = Some((j, shift));
                    }
                }
            }
            let (j, shift) = found?;
            if vertices.contains(&j) || slots[j].len() != arms.len() {
                return None;
            }
            vertices.push(j);
            for (k, &arm) in arms.iter().enumerate() {
                let old = slots[j][(k + shift) % arms.len()];
                if arm == 0 || old == 0 {
                    if arm != old {
                        return None;
                    }
                    continue;
                }
                // Both halves of a shared bridge must name the same slot.
                let slot = &mut edges[arm - 1];
                if *slot != 0 && *slot != old {
                    return None;
                }
                *slot = old;
            }
        }
        // Layout 7 sorts sites sharing an owner set along their widest
        // coordinate. Changing the starting corner may rotate a ring, but
        // never let that override the order of two distinct roots. Require
        // both a unique oriented match above and monotone ranks here.
        if self.axis == REPEATED {
            let mut previous = BTreeMap::new();
            for &j in &vertices {
                let owners: BTreeSet<_> = rings[j].iter().copied().collect();
                if previous.insert(owners, j).is_some_and(|last| last >= j) {
                    return None;
                }
            }
        }
        let mut sorted = edges.clone();
        sorted.sort_unstable();
        sorted
            .into_iter()
            .eq(1..=self.edge_count)
            .then_some((vertices, edges))
    }
}
