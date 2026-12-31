//! Compile one declarative workcell goal to the existing portable live checkpoint.
//! No viewer code, project-specific actions or alternate integrator in this path.
use super::{checkpoint, compatible_engine, live, live_html, Execution};
use crate::scene_package::read_file;
use forma_core::{
    capabilities::Host,
    execution::{
        instance::{AgentCommand, Position},
        live::{read_inputs, Cursor, MAX_TICKS},
    },
    factory::schedule::admits_continuous,
    html::export_live_html,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, error::Error, fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    schema_id: String,
    configuration_sha256: String,
    instance: String,
    position: Position,
    unit: String,
    requires: Vec<String>,
    acceptance: String,
    #[serde(default)]
    shifts: BTreeMap<String, Vec<[u32; 2]>>,
}

impl Project {
    /// The project can narrow the requested work, never grant machine authority.
    fn validate(&self, run: &mut Execution, config: &Value, package: &Value) -> Result<()> {
        if self.schema_id != "forma.workcell-project/1" {
            return Err("schema_id: expected forma.workcell-project/1".into());
        }
        let snapshot = run.snapshot();
        let target = &snapshot["target"];
        if target["configuration_sha256"] != self.configuration_sha256 {
            return Err("configuration_sha256: restore the pinned machine configuration".into());
        }
        if target["instance_id"] != self.instance {
            return Err("instance: use the selected instance from observation.json".into());
        }
        let transfer = config.get("live_transfer");
        let (predicate, mut required) = match transfer {
            Some(t) if t["owner"] == self.instance => (
                "confirmed_transfer",
                vec!["physics.interactive", "inventory"],
            ),
            Some(_) => return Err("instance: select the transfer owner".into()),
            None if config.get("live_batch").is_some() => {
                ("confirmed_batch", vec!["physics.interactive", "inventory"])
            }
            None if config.get("live_inventory").is_none()
                && config.get("live_factory").is_none()
                && snapshot.get("stock").is_none() =>
            {
                ("settled_motion", vec!["physics.interactive"])
            }
            None => return Err("acceptance: unsupported inventory or production profile".into()),
        };
        if self.acceptance != predicate {
            return Err(format!("acceptance: this workcell requires {predicate}").into());
        }
        if !self.shifts.is_empty() {
            required.push("factory");
        }
        let host = Host::Native(compatible_engine());
        for op in &self.requires {
            let probe = json!({"schema_id":"forma.capability-request/1","operation":op});
            let reply = host.negotiate(&probe.to_string(), None);
            if reply["ok"] != true {
                return Err(
                    format!("requires: {op} unavailable ({})", reply["error"]["code"]).into(),
                );
            }
        }
        if self.requires.len() != required.len()
            || !required
                .iter()
                .all(|op| self.requires.iter().any(|r| r == op))
        {
            return Err(format!("requires: declare exactly {required:?}").into());
        }
        let discovery = run.agent_command(AgentCommand::Discover)?;
        let machine = discovery["instances"]
            .as_array()
            .and_then(|items| items.iter().find(|m| m["instance_id"] == self.instance))
            .ok_or("instance: no authorized position action")?;
        if predicate == "confirmed_batch" {
            if !matches!(self.position, Position::Axes(_))
                || self.unit != "mm"
                || !self.shifts.is_empty()
            {
                return Err(
                    "position: batch requires a complete millimetre goal without shifts".into(),
                );
            }
        } else if machine["axes"].as_array().map(Vec::len) != Some(1)
            || !matches!(self.position, Position::Scalar(_))
            || machine["unit"] != self.unit
            || !matches!(self.unit.as_str(), "mm" | "degree")
        {
            return Err("unit: use a single axis in its declared mm or degree unit".into());
        }
        let action = &config["instance_controls"]["instances"][&self.instance]["action"];
        let completion = &package["actions"]
            .as_array()
            .and_then(|items| items.iter().find(|a| a["action_id"] == *action))
            .ok_or("instance: missing bound action")?["completion"];
        let dwell = completion["dwell_s"].as_f64().unwrap_or_default();
        let timeout = completion["timeout_s"].as_f64().unwrap_or_default();
        // Leave one tick for a timeout landing just beyond a floating point boundary.
        let budget = (timeout / run.timestep_s()).ceil() + 1.;
        if completion["source"] != "simulated"
            || completion["positions"] != true
            || !completion["tolerance"].as_f64().is_some_and(|t| t > 0.)
            || dwell <= 0.
            || timeout <= dwell
            || budget > MAX_TICKS as f64
        {
            return Err("acceptance: require simulated position feedback, positive tolerance, dwell and bounded timeout".into());
        }
        if !self.shifts.is_empty()
            && (self.shifts.len() != 1
                || !self
                    .shifts
                    .get(&self.instance)
                    .is_some_and(|windows| admits_continuous(windows, 0, budget as u32)))
        {
            return Err("shifts: cover the selected instance through timeout without gaps".into());
        }
        Ok(())
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Reuse the same operation identity as the standalone Resolve control. A
/// successful release back at source is not a delivery.
fn reconcile(run: &mut Execution, transfer: &Value) -> Result<Value> {
    let before = run.live_inventory(r#""inspect""#)?;
    let request = json!({"reconcile":{"operation":"html-confirm","owner":transfer["owner"],
        "transfer":transfer["id"],"expected_revision":before["state"]["revision"],"tick":run.live_tick()?}});
    let reply = run.live_inventory(&request.to_string())?;
    if reply["ok"] != true && reply["error"]["code"] != "UNCONFIRMED" {
        return Err(format!("inventory: {}", reply["error"]).into());
    }
    Ok(reply)
}

pub(super) fn execute(args: &[String]) -> Result<()> {
    let (source, output, kit) = match args {
        [source, output] => (source, output, None),
        [source, output, flag, kit] if flag == "--html" => (source, output, Some(kit)),
        _ => {
            return Err(
                "Usage: forma-service live project FOLDER NEW_OUTPUT [--html LIVE_KIT]".into(),
            )
        }
    };
    let root = Path::new(source);
    let dest = Path::new(output);
    if dest.try_exists()? {
        return Err("output: choose a new directory".into());
    }
    let definition = read_file(root, "project.json")?;
    let project: Project =
        serde_json::from_slice(&definition).map_err(|e| format!("project.json: {e}"))?;
    let files = read_inputs(|name| read_file(root, name))?;
    if compatible_engine() != Some("4.1.0") {
        return Err("requires: install the MuJoCo 4.1.0 adapter".into());
    }
    let (mut run, mut engine, config, _) = live::restore(&files, None)?;
    project.validate(
        &mut run,
        &config,
        &serde_json::from_slice(&files["machine-package.json"])?,
    )?;
    live::submit_goal(&mut run, project.instance.clone(), json!(project.position))
        .map_err(|e| format!("position: {e}"))?;
    let start = run.save_live(
        files.clone(),
        checkpoint::live_integration(&engine)?,
        vec![],
    )?;
    let html = if let Some(kit) = kit {
        live_html::visible_geoms(&engine)?;
        let (runtime, assets) = live_html::read_kit(kit)?;
        Some(export_live_html(&runtime, &assets, std::slice::from_ref(&start), false)?.0)
    } else {
        None
    };

    // The machine's own completion predicates stop the clock, including on timeout.
    run.advance_live(MAX_TICKS, &mut engine)?;
    if run.status() != "waiting_for_action" {
        return Err("Project did not reach a measured action boundary".into());
    }
    let decision = config
        .get("live_transfer")
        .map(|t| reconcile(&mut run, t))
        .transpose()?;
    let end = run.save_live(files, checkpoint::live_integration(&engine)?, vec![])?;
    let (_, cursor) = Cursor::read(&end)?;
    let state = serde_json::to_value(&cursor)?;
    let motion = &state["moves"]
        .as_array()
        .and_then(|moves| moves.last())
        .ok_or("Missing project receipt")?["status"];
    let (accepted, rejection) = if let Some(batch) = state["inventory"].get("batch") {
        let completed = batch["status"] == "completed";
        (completed, (!completed).then_some("UNCONFIRMED"))
    } else if let Some(reply) = &decision {
        (
            reply["ok"] == true && state["inventory"]["transfer"]["status"] == "delivered",
            reply["error"]["code"].as_str(),
        )
    } else {
        (motion == "completed", None)
    };
    let result = json!({"schema_id":"forma.workcell-result/1","project_sha256":digest(&definition),
        "start_sha256":digest(&start),"final_sha256":digest(&end),"tick":cursor.tick(),
        "target":state["target"],"acceptance":project.acceptance,"accepted":accepted,
        "motion":motion,"feedback":run.snapshot()["feedback"],
        "inventory":state["inventory"],"rejection":rejection});
    // Reserve a new directory only after all input, engine and export checks.
    fs::create_dir(dest).map_err(|e| format!("output: {e}"))?;
    live::publish(&dest.join("start.forma.zip"), &start)?;
    live::publish(&dest.join("final.forma.zip"), &end)?;
    if let Some(html) = html {
        live::publish(&dest.join("world.html"), html.as_bytes())?;
    }
    live::publish(
        &dest.join("result.json"),
        &serde_json::to_vec_pretty(&result)?,
    )?;
    println!("{result}");
    Ok(())
}
