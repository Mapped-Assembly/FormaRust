//! Compile two direct descendants of one paused physical transfer. The replay
//! contains measured native poses only. The live worker receives only its fork.
use super::{publish, read, read_kit, visible_geoms};
use crate::physics::{checkpoint, engine_version, live::restore, Engine};
use forma_core::{
    execution::{
        live::{fork_checkpoint, Cursor},
        DeliveryTrial,
    },
    html::{delivery_capabilities, embed, embedded_kit, MAX_RECORDING},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{error::Error, path::Path, slice};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const MAX_INPUT: usize = 8 * 1024 * 1024;

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

// Serialize the same compiled rigid-body geometry used by physicsScene().
// The recording is usable without creating a worker or instantiating WASM.
fn geometry(engine: &Engine) -> Result<Value> {
    // SAFETY: all arrays belong to the live compiled model. Each row uses
    // the MuJoCo ABI width and a model-bounded body or geometry index.
    unsafe {
        let m = &*engine.model;
        if m.nbody > 32 || m.ngeom > 256 {
            return Err(
                "model: delivery size limit exceeded. Use at most 32 bodies and 256 geometries."
                    .into(),
            );
        }
        let bodies: Vec<_> = (1..m.nbody as usize)
            .map(|i| json!({"index":i,"name":engine.name(1,i),"parent":*m.body_parentid.add(i)}))
            .collect();
        let mut geoms = Vec::new();
        for (i, color) in visible_geoms(engine, false, None)? {
            let kind = *m.geom_type.add(i);
            let body = *m.geom_bodyid.add(i);
            let mm = |p: *const f64| {
                slice::from_raw_parts(p.add(3 * i), 3)
                    .iter()
                    .map(|v| v * 1000.)
                    .collect::<Vec<_>>()
            };
            geoms.push(json!({"id":engine.name(5,i),"body":body,"type":kind,
                "position_mm":mm(m.geom_pos),"size_mm":mm(m.geom_size),
                "quaternion":slice::from_raw_parts(m.geom_quat.add(i*4),4),
                "color":color}));
        }
        Ok(json!({"bodies":bodies,"geoms":geoms,"units":"mm","up_axis":"Z"}))
    }
}

fn frame(engine: &Engine) -> Value {
    // SAFETY: xpos and xmat are the solver's world poses, three and nine
    // numbers per model body. Copy them while the engine is stationary.
    unsafe {
        let d = &*engine.data;
        let bodies:Vec<_>=(1..(*engine.model).nbody as usize).map(|i|{
            let mm=slice::from_raw_parts(d.xpos.add(3*i),3).iter().map(|v|v*1000.).collect::<Vec<_>>();
            json!({"index":i,"position_mm":mm,"rotation":slice::from_raw_parts(d.xmat.add(9*i),9)})
        }).collect();
        json!({"bodies":bodies,"time_s":d.time})
    }
}

fn capture(
    bytes: &[u8],
    parent: &[u8],
    gate: &str,
    goals: &Value,
    blocked: bool,
) -> Result<(Value, Vec<u8>)> {
    let (files, cursor) = Cursor::read_html(bytes)?;
    let data = serde_json::to_value(&cursor)?;
    let edge = data["lineage"]
        .as_array()
        .and_then(|a| a.last())
        .ok_or("run.lineage: missing fork. Run live fork from the paused transfer.")?;
    if fork_checkpoint(
        parent,
        edge["nonce"]
            .as_str()
            .ok_or("run.lineage.nonce: missing value. Recreate the fork.")?,
    )? != bytes
    {
        return Err(
            "run.lineage: incompatible fork. Supply an unadvanced direct fork of the parent."
                .into(),
        );
    }
    let (mut run, mut engine, _, _) = restore(&files, Some(&cursor))?;
    let mut trial = DeliveryTrial::new(
        &mut run,
        gate,
        serde_json::from_value(goals.clone())?,
        uuid::Uuid::new_v4().to_string(),
    )?;
    let mut samples = Vec::new();
    let mut sample = trial.advance(&mut run, &mut engine, 0)?;
    loop {
        samples.push(json!({"sample":sample,"frame":frame(&engine)}));
        if !sample["result"].is_null() {
            break;
        }
        sample = trial.advance(&mut run, &mut engine, 5)?;
    }
    let result = &sample["result"];
    if !result["peak_push_n"].as_f64().is_some_and(|v| v > 0.)
        || result["credit"] != u64::from(!blocked)
        || result["peak_gate_n"].as_f64().is_some_and(|v| v > 0.) != blocked
    {
        return Err("Expected a measured push in both trials, gate contact only when blocked and one recovered dispatch".into());
    }
    let final_save = run.save_live(files, checkpoint::live_integration(&engine)?, vec![])?;
    let recording = serde_json::to_vec(&samples)?;
    if recording.len() > MAX_RECORDING {
        return Err("recording: size limit exceeded. Shorten the transfer.".into());
    }
    let entry = json!({"source_sha256":hash(bytes),"run_id":edge["run_id"],"lineage":data["lineage"],
        "goals":goals,"final_tick":sample["tick"],"final_sha256":hash(&final_save),"result":result,
        "recording_sha256":hash(&recording),"recorded_samples":samples.len()});
    Ok((entry, recording))
}

pub(super) fn export(args: &[String]) -> Result<()> {
    let [source, left, right, program, kit, dest] = args else {
        return Err("Usage: forma-service live html --delivery PARENT BLOCKED RECOVERED PLAN.json KIT OUTPUT.html".into());
    };
    if !dest.ends_with(".html") || engine_version() != "4.1.0" {
        return Err(
            "destination or engine: unsupported target. Use .html and MuJoCo 4.1.0.".into(),
        );
    }
    let (runtime, kit) = read_kit(kit)?;
    let mut assets = embedded_kit(&runtime, &kit, "forma.delivery-kit/1")?;
    let parent = read(Path::new(source), MAX_INPUT)?;
    let (files, cursor) = Cursor::read_html(&parent)?;
    let (mut run, engine, config, _) = restore(&files, Some(&cursor))?;
    if run.status() != "waiting_for_action"
        || !cursor.remaining().is_empty()
        || !config["live_transfer"].is_object()
    {
        return Err(
            "parent.status: incompatible save. Use an idle physical transfer with no queued steps."
                .into(),
        );
    }
    let opening = run.live_inventory(r#""inspect""#)?;
    let initial = &opening["state"];
    let transfer = &config["live_transfer"];
    let id = transfer["id"].as_str().ok_or("Missing transfer ID")?;
    if initial["reservations"][id]["lot"] != transfer["lot"]
        || initial["transfer"]["driver_contact"] != true
        || initial["transfer"]["status"] != "pending_reconciliation"
        || initial["history"]["events"]
            .as_array()
            .is_none_or(|events| !events.is_empty())
    {
        return Err(
            "Start from a paused transfer with a measured push and one undelivered reservation"
                .into(),
        );
    }
    let model = serde_json::to_vec(&geometry(&engine)?)?;
    embed(&mut assets, "geometry", &model);
    let program = read(Path::new(program), 65536)?;
    let plan: Value = serde_json::from_slice(&program)
        .map_err(|_| "plan: invalid JSON. Supply a delivery plan with both branches.")?;
    let gate = plan["gate"]
        .as_str()
        .ok_or("plan.gate: missing body. Specify a controlled lift body.")?;
    let owner = config["live_transfer"]["owner"]
        .as_str()
        .ok_or("Missing owner")?;
    let controls = &config["instance_controls"]["instances"][owner];
    let drive = controls["axis"].as_str().ok_or("Missing drive")?;
    let lift = controls["additional_axes"]
        .as_object()
        .and_then(|map| map.iter().find(|(_, body)| *body == gate))
        .map(|(axis, _)| axis)
        .ok_or("plan.gate: unknown gate. Choose a controlled lift body.")?;
    let goals = |key: &str| {
        plan[key]
            .as_array()
            .filter(|a| a.len() == 3)
            .ok_or_else(|| format!("plan.{key}: invalid goals. Supply three position goals."))
    };
    let (low, high) = (goals("blocked")?, goals("recovered")?);
    if low.iter().zip(high).any(|(a, b)| {
        a[drive] != b[drive]
            || a[lift] != low[0][lift]
            || b[lift] != high[0][lift]
            || a.as_object().map(|m| m.len()) != Some(2)
            || b.as_object().map(|m| m.len()) != Some(2)
    }) || !matches!((low[0][lift].as_f64(),high[0][lift].as_f64()),(Some(a),Some(b)) if a<b)
    {
        return Err("plan.recovered: incompatible goals. Use the same pusher strokes and change only the gate lift.".into());
    }
    let mut branches = json!({});
    for (name, path) in [("blocked", left), ("recovered", right)] {
        let bytes = read(Path::new(path), MAX_INPUT)?;
        let (entry, record) = capture(&bytes, &parent, gate, &plan[name], name == "blocked")?;
        embed(&mut assets, &format!("fork-{name}"), &bytes);
        embed(&mut assets, &format!("record-{name}"), &record);
        branches[name] = entry;
    }
    if branches["blocked"]["run_id"] == branches["recovered"]["run_id"] {
        return Err("branches.run_id: duplicate run. Supply two distinct forks.".into());
    }
    let inputs: std::collections::BTreeMap<_, _> =
        files.iter().map(|(name, b)| (name, hash(b))).collect();
    let manifest = json!({"format":"forma.delivery-html/1","runtime":runtime,"engine":engine_version(),
        "parent_sha256":hash(&parent),"parent_run_id":run.snapshot()["target"]["run_id"],"parent_tick":cursor.tick(),
        "timestep_s":unsafe{(*engine.model).opt.timestep},"transfer":transfer,"gate":gate,"lift_axis":lift,
        "initial_inventory":initial,"bindings":config["bindings"],
        "source_files":inputs,"plan_sha256":hash(&program),"geometry_sha256":hash(&model),"branches":branches,
        "modes":["live","replay"],"capabilities":delivery_capabilities(),"recording_stride":5,"units":{"length":"mm","force":"N","speed":"m/s"}});
    embed(&mut assets, "manifest", manifest.to_string().as_bytes());
    let html = include_str!("delivery.html").replace("<!--payloads-->", &assets);
    publish(Path::new(dest), html.as_bytes())?;
    println!("{manifest}");
    Ok(())
}
