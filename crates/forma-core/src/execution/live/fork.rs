//! Immutable, oldest-first edges between instance-bound checkpoint runs.
use super::*;

const MAX_DEPTH: usize = 32;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Fork {
    pub(crate) run_id: String,
    parent_run_id: String,
    parent_sha256: String,
    fork_tick: u64,
    fork_revision: u64,
    nonce: String,
}

fn lower_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

impl Fork {
    pub(crate) fn request_id(&self, revision: u64) -> String {
        format!("{}-history-{revision}", self.run_id)
    }

    // Bind each edge to the original files and the commands issued by its fork
    // point. Subsequent measurements and re-keying a pending move do not change it.
    fn identity(&self, world: &str, cursor: &Cursor) -> Result<String, Error> {
        let moves = &cursor.moves;
        let pauses = &cursor.pause_revisions[..cursor
            .pause_revisions
            .partition_point(|&r| r < self.fork_revision)];
        if pauses.last().is_some_and(|&r| r + 1 == self.fork_revision) {
            return Err(fail("Fork splits a pause and resume"));
        }
        let count = self
            .fork_revision
            .checked_sub(self.fork_tick)
            .and_then(|n| n.checked_sub(2 * pauses.len() as u64))
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n <= moves.len())
            .ok_or_else(|| fail("Invalid fork revision"))?;
        if !lower_hex(&self.nonce, 32)
            || !lower_hex(&self.parent_sha256, 64)
            || moves
                .iter()
                .enumerate()
                .any(|(i, m)| (i < count) != (m.request.expected_revision < self.fork_revision))
        {
            return Err(fail("Invalid fork boundary or digest"));
        }
        let commands: Vec<_> = moves[..count]
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let r = &m.request;
                let completed_id = cursor.completed_by(i, self).then_some(&r.request_id);
                (
                    completed_id,
                    &m.instance,
                    &r.epoch,
                    r.expected_revision,
                    &r.action_id,
                    &r.parameters,
                )
            })
            .collect();
        let data = serde_json::to_vec(&(
            "forma.live-fork/1",
            world,
            &self.parent_run_id,
            &self.parent_sha256,
            self.fork_tick,
            self.fork_revision,
            &self.nonce,
            commands,
        ))
        .map_err(|_| fail("Invalid fork inputs"))?;
        // Keep the original digest for histories without clock controls.
        let mut digest = Sha256::new();
        digest.update(data);
        for revision in pauses {
            digest.update(revision.to_le_bytes());
        }
        Ok(format!("fork-{:x}", digest.finalize()))
    }
}

impl Cursor {
    // Position profiles never step while idle. A terminal move ends at the
    // next dispatch revision (or the current revision for the final move).
    // This also distinguishes forks just before and just after a dispatch on
    // the same tick, without reconstructing ticks from floating-point time.
    fn completed_by(&self, index: usize, edge: &Fork) -> bool {
        let end = self
            .moves
            .get(index + 1)
            .map_or(self.revision, |next| next.request.expected_revision);
        // A timeout can authorize a measured retry. The expired request
        // belongs to the parent even if the retry is still in flight.
        matches!(self.moves[index].status.as_str(), "completed" | "timed_out")
            && end <= edge.fork_revision
    }

    pub(super) fn owner(&self, index: usize) -> Option<&Fork> {
        self.lineage
            .iter()
            .rev()
            .find(|edge| !self.completed_by(index, edge))
    }

    pub(super) fn original_target(&self) -> Value {
        let mut target = self.target.clone();
        if let Some(first) = self.lineage.first() {
            target["run_id"] = json!(first.parent_run_id);
        }
        target
    }

    pub(super) fn check_lineage(&self, files: &Files) -> Result<(), Error> {
        if self.target.is_null() && self.lineage.is_empty() {
            return Ok(());
        }
        let config: Value = serde_json::from_slice(&files["configuration.json"])
            .map_err(|_| fail("Invalid configuration"))?;
        let root = config["instance_controls"]["run_id"]
            .as_str()
            .ok_or_else(|| fail("Forks require an instance run"))?;
        let mut parent = root;
        let mut previous = (0, 0);
        let mut seen = std::collections::BTreeSet::from([root]);
        if self.lineage.len() > MAX_DEPTH {
            return Err(fail("Fork depth limit exceeded"));
        }
        if !self.lineage.is_empty() {
            let world = self
                .world_sha256
                .clone()
                .unwrap_or_else(|| inputs_digest(files));
            for edge in &self.lineage {
                if edge.parent_run_id != parent
                    || !seen.insert(&edge.run_id)
                    || edge.fork_tick < previous.0
                    || edge.fork_tick > self.tick
                    || edge.fork_revision < previous.1
                    || edge.fork_revision > self.revision
                    || edge.run_id != edge.identity(&world, self)?
                {
                    return Err(fail("Inconsistent checkpoint lineage"));
                }
                parent = &edge.run_id;
                previous = (edge.fork_tick, edge.fork_revision);
            }
        }
        for (i, m) in self.moves.iter().enumerate() {
            let r = &m.request;
            if let Some(owner) = self.owner(i) {
                if r.request_id != owner.request_id(r.expected_revision) {
                    return Err(fail("Request belongs to another run"));
                }
            } else if r
                .request_id
                .strip_prefix("fork-")
                .and_then(|id| id.split_once("-history-"))
                .is_some_and(|(hex, rev)| lower_hex(hex, 64) && rev.parse::<u64>().is_ok())
            {
                return Err(fail("Branch request without owning run"));
            }
        }
        if self.target["run_id"] != parent {
            return Err(fail("Checkpoint run differs from lineage"));
        }
        Ok(())
    }
}

/// Create a paused child from an immutable capture. Hosts supply a fresh
/// 128-bit nonce as lowercase hex and must restore and verify the result on
/// a disposable engine before publication, like any other live checkpoint.
pub fn fork_checkpoint(bytes: &[u8], nonce: &str) -> Result<Vec<u8>, Error> {
    let (files, mut cursor) = Cursor::read(bytes)?;
    let parent_run_id = cursor.target["run_id"]
        .as_str()
        .ok_or_else(|| fail("Forks require an instance run"))?
        .to_owned();
    let mut edge = Fork {
        run_id: String::new(),
        parent_run_id,
        parent_sha256: format!("{:x}", Sha256::digest(bytes)),
        fork_tick: cursor.tick,
        fork_revision: cursor.revision,
        nonce: nonce.into(),
    };
    let world = cursor
        .world_sha256
        .clone()
        .unwrap_or_else(|| inputs_digest(&files));
    edge.run_id = edge.identity(&world, &cursor)?;
    cursor.target["run_id"] = json!(edge.run_id);
    if let Some(m) = cursor.moves.last_mut().filter(|m| m.status == "accepted") {
        m.request.request_id = edge.request_id(m.request.expected_revision);
    }
    cursor.lineage.push(edge);
    cursor.encode(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn initial() -> (Files, Cursor) {
        let files = Files::from([(
            "configuration.json".into(),
            br#"{"instance_controls":{"run_id":"root"}}"#.to_vec(),
        )]);
        let cursor = serde_json::from_value(json!({
            "profile":"interactive-position/1", "engine":"4.1.0", "spec":32767,
            "target":{"run_id":"root"}, "tick":0, "revision":1, "timestep":0.002,
            "remainder":0, "elapsed":0, "controls":{}, "remaining":[], "integration":[0],
            "moves":[{"status":"accepted", "instance":"west", "time_s":0,
                "request":{"request_id":"history-0", "epoch":"boot", "expected_revision":0,
                    "action_id":"move", "parameters":{"x":1.0}}}]
        }))
        .unwrap();
        (files, cursor)
    }

    #[test]
    fn legacy_and_paused_histories_require_exact_clock_evidence() {
        let (_, mut cursor) = initial();
        cursor.check().unwrap();
        assert!(serde_json::to_value(&cursor)
            .unwrap()
            .get("pause_revisions")
            .is_none());
        cursor.revision = 5;
        assert!(cursor.check().is_err());
        cursor.pause_revisions = vec![1, 3];
        cursor.check().unwrap();
        for bad in [
            vec![1, 1],
            vec![1, 2],
            vec![1, 4],
            vec![3, 1],
            vec![u64::MAX, 1],
        ] {
            cursor.pause_revisions = bad;
            assert!(cursor.check().is_err());
        }
        cursor.pause_revisions = vec![1, 3];
        cursor.integration[0] = cursor.timestep;
        assert!(cursor.check().is_err());
        cursor.tick = 1;
        assert!(cursor.check().is_err());
    }

    #[test]
    fn zero_tick_fork_owns_pending_work_even_after_completion() {
        let (files, mut cursor) = initial();
        let world = inputs_digest(&files);
        let mut edge = Fork {
            run_id: String::new(),
            parent_run_id: "root".into(),
            parent_sha256: "a".repeat(64),
            fork_tick: 0,
            fork_revision: 1,
            nonce: "1".repeat(32),
        };
        edge.run_id = edge.identity(&world, &cursor).unwrap();
        cursor.target["run_id"] = json!(edge.run_id);
        cursor.moves[0].request.request_id = edge.request_id(0);
        cursor.lineage.push(edge);
        cursor.check_lineage(&files).unwrap();
        cursor.moves[0].status = "completed".into();
        cursor.tick = 1;
        cursor.revision = 2;
        cursor.check_lineage(&files).unwrap();
        let mut next = cursor.lineage[0].clone();
        next.parent_run_id = next.run_id.clone();
        next.fork_tick = 1;
        next.fork_revision = 2;
        next.run_id = next.identity(&world, &cursor).unwrap();
        cursor.target["run_id"] = json!(next.run_id);
        cursor.lineage.push(next);
        cursor.check_lineage(&files).unwrap();
        assert_eq!(cursor.owner(0).unwrap().run_id, cursor.lineage[0].run_id);
        cursor.moves[0].request.request_id = cursor.lineage[1].request_id(0);
        assert!(cursor.check_lineage(&files).is_err());
        cursor.lineage.clear();
        cursor.target["run_id"] = json!("root");
        assert!(cursor.check_lineage(&files).is_err());
    }

    #[test]
    fn fork_rekeys_only_the_pending_retry_after_timeout() {
        let (files, mut cursor) = initial();
        let mut retry: Move =
            serde_json::from_value(serde_json::to_value(&cursor.moves[0]).unwrap()).unwrap();
        cursor.moves[0].status = "timed_out".into();
        retry.request.expected_revision = 3;
        retry.request.request_id = "history-3".into();
        cursor.moves.push(retry);
        cursor.tick = 2;
        cursor.revision = 4;
        let mut edge = Fork {
            run_id: String::new(),
            parent_run_id: "root".into(),
            parent_sha256: "a".repeat(64),
            fork_tick: 2,
            fork_revision: 4,
            nonce: "1".repeat(32),
        };
        edge.run_id = edge.identity(&inputs_digest(&files), &cursor).unwrap();
        cursor.target["run_id"] = json!(edge.run_id);
        cursor.moves[1].request.request_id = edge.request_id(3);
        cursor.lineage.push(edge);
        cursor.check_lineage(&files).unwrap();
        assert!(cursor.owner(0).is_none());
        assert!(cursor.owner(1).is_some());
        cursor.moves[0].request.request_id = cursor.lineage[0].request_id(0);
        assert!(cursor.check_lineage(&files).is_err());
    }

    #[test]
    fn rejects_malformed_edges_before_replay() {
        let (files, cursor) = initial();
        let world = inputs_digest(&files);
        let mut edge = Fork {
            run_id: String::new(),
            parent_run_id: "root".into(),
            parent_sha256: "a".repeat(64),
            fork_tick: 0,
            fork_revision: 1,
            nonce: "bad".into(),
        };
        assert!(edge.identity(&world, &cursor).is_err());
        edge.nonce = "1".repeat(32);
        edge.fork_tick = 2;
        assert!(edge.identity(&world, &cursor).is_err());
        edge.fork_tick = 0;
        edge.fork_revision = u64::MAX;
        assert!(edge.identity(&world, &cursor).is_err());
    }
}
