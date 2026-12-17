//! New deliveries replace only retired free-body slots, never the world.
use super::{
    err,
    ffi::{mjData, mj_forward},
    Engine, Error, Feedback,
};
use forma_core::{
    execution::stream::{rolling::RollingWorld, Stream, SupplyWorld},
    lifecycle::Opening,
};
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, Write},
    path::Path,
    ptr,
};

impl SupplyWorld for Engine {
    fn current(&self) -> Feedback {
        self.feedback()
    }
    fn supply(&mut self, slots: &[Opening]) -> Result<Feedback, Error> {
        self.place(self.data, slots)
    }
}

impl RollingWorld for Engine {
    fn preview_motion(
        &self,
        controls: &std::collections::BTreeMap<String, f64>,
    ) -> Result<Feedback, Error> {
        let preview = self.preview_copy()?;
        Ok(self.step_data(preview.scratch.0, controls))
    }
    fn preview_supply(&self, slots: &[Opening]) -> Result<Feedback, Error> {
        let preview = self.preview_copy()?;
        self.place(preview.scratch.0, slots)
    }
}

impl Engine {
    fn place(&self, data: *mut mjData, slots: &[Opening]) -> Result<Feedback, Error> {
        // SAFETY: both callers supply exclusive data for this same live model.
        // Resolve all free joints before writing any slot. A free joint owns
        // seven pose coordinates and six independent velocity coordinates.
        unsafe {
            let m = &*self.model;
            let mut addresses = Vec::new();
            for slot in slots {
                let body = (1..m.nbody as usize)
                    .find(|&i| self.name(1, i) == slot.entity.id)
                    .ok_or_else(|| err("Unknown stock body"))?;
                let j = *m.body_jntadr.add(body);
                if *m.body_jntnum.add(body) != 1
                    || j < 0
                    || j as usize >= m.njnt as usize
                    || *m.jnt_type.add(j as usize) != 0
                {
                    return Err(err("Stock requires a free joint"));
                }
                let q = *m.jnt_qposadr.add(j as usize);
                let v = *m.jnt_dofadr.add(j as usize);
                if q < 0
                    || v < 0
                    || q as usize + 7 > m.nq as usize
                    || v as usize + 6 > m.nv as usize
                {
                    return Err(err("Invalid free joint layout"));
                }
                addresses.push((q as usize, v as usize));
            }
            let d = &mut *data;
            for (q, v) in addresses {
                ptr::copy_nonoverlapping(m.qpos0.add(q), d.qpos.add(q), 7);
                for field in [d.qvel, d.qacc_warmstart] {
                    ptr::write_bytes(field.add(v), 0, 6);
                }
            }
            mj_forward(self.model, data);
        }
        Ok(self.feedback_for(data))
    }
}

/// Serve one ordered JSON request per line. EOF ends a session at a boundary.
pub fn stream(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let [package, task] = args else {
        return Err("Usage: forma-service stream PACKAGE.json TASK.json".into());
    };
    let package = Path::new(package);
    let root = package.parent().unwrap_or(Path::new("."));
    let read = |path: &Path| -> Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::from_slice(&std::fs::read(path)?)?)
    };
    let config = read(&root.join("configuration.json"))?;
    let world = Engine::new(root, &config)?;
    let dt = unsafe { (*world.model).opt.timestep };
    let mut session = Stream::new(read(package)?, read(Path::new(task))?, config, dt, world)?;
    let mut out = io::stdout().lock();
    writeln!(out, "{}", session.ready())?;
    out.flush()?;
    for line in io::stdin().lock().lines() {
        let line = line?;
        let result = match serde_json::from_str(&line) {
            Ok(request) => session.deliver(request),
            Err(e) => Err(err(e)),
        };
        let response = result.unwrap_or_else(|e| {
            let status = if session.blocked() {
                "reconciliation_required"
            } else {
                "rejected"
            };
            json!({"status":status,"error":e.to_string()})
        });
        writeln!(out, "{response}")?;
        out.flush()?;
        if session.blocked() {
            return Err("Supply stopped for reconciliation".into());
        }
    }
    Ok(())
}
