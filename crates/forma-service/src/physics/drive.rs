//! Native reduced hoist. Only converged MuJoCo trial data can become authoritative.
use super::{engine_version, err, mj_copyData, mj_makeData, mj_step, Engine, Scratch, Vfs};
use forma_core::drive::protection::{Bench, Controller, Settings};
use forma_core::{
    assembly_graph,
    drive::{Drive, State},
    Error, Scene,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    scene: Scene,
    study: Value,
    drive: Drive,
    duration_ms: u32,
    steps_per_ms: u32,
    movement: Option<Movement>,
    #[serde(default)]
    settings: Settings,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    actions: Vec<(u32, Action)>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Movement {
    after_ms: u32,
    instance: String,
    translation_m: [f64; 3],
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Release,
    Replace,
    Rearm,
    Speed(f64),
    Move(MovementTarget),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MovementTarget {
    instance: String,
    translation_m: [f64; 3],
}

fn sensor(graph: &Value) -> Result<bool, Error> {
    let mut ok = true;
    for (from, to, domain) in [
        ("encoder_v1", "control_v1", "signal"),
        ("aux_v1", "encoder_v1", "positive"),
        ("encoder_v1", "aux_v1", "return"),
        ("control_v1", "drive_v1", "signal"),
        ("aux_v1", "control_v1", "positive"),
        ("control_v1", "aux_v1", "return"),
        ("motor_v1", "encoder_v1", "shaft"),
    ] {
        let mut found = false;
        let map = if domain == "shaft" {
            "mechanical"
        } else {
            "schematic"
        };
        for edge in graph[map]
            .as_object()
            .ok_or_else(|| err("missing sensor graph"))?
            .values()
        {
            let pair = if domain == "shaft" {
                edge
            } else {
                &edge["ends"]
            };
            let model = |i: usize| {
                &graph["bom"][pair[i].as_str().unwrap().split('.').next().unwrap()]["model"]
            };
            if model(0) == from
                && model(1) == to
                && graph["pins"][pair[0].as_str().unwrap()]["port"]["domain"] == domain
            {
                if found {
                    return Err(err("ambiguous sensor connection"));
                }
                found = true;
                if domain != "shaft" && edge["engaged"] != true {
                    if from == "control_v1" || to == "control_v1" && from != "encoder_v1" {
                        return Err(err("controller disconnected"));
                    }
                    ok = false;
                }
            }
        }
        if !found {
            return Err(err("missing sensor binding"));
        }
    }
    Ok(ok)
}

// Bind by component model and directed port pair, never fixture or link names.
fn connected(graph: &Value) -> Result<bool, Error> {
    let mut models = std::collections::BTreeSet::new();
    for part in graph["bom"]
        .as_object()
        .ok_or_else(|| err("missing BOM"))?
        .values()
    {
        let key = part["model"]
            .as_str()
            .ok_or_else(|| err("missing component model"))?;
        if key != "wire" && !models.insert(key) {
            return Err(err("multiple components with same role unsupported"));
        }
    }
    let mut live = true;
    for (source, target, domain) in [
        ("battery_v1", "fuse_v1", "positive"),
        ("fuse_v1", "plug_v1", "positive"),
        ("plug_v1", "drive_v1", "positive"),
        ("drive_v1", "battery_v1", "return"),
        ("drive_v1", "motor_v1", "positive"),
        ("motor_v1", "drive_v1", "return"),
        ("motor_v1", "gear_v1", "shaft"),
        ("gear_v1", "drum_v1", "shaft"),
        ("drum_v1", "load_v1", "linear"),
        ("motor_v1", "sink_v1", "thermal"),
    ] {
        let map = match domain {
            "shaft" | "linear" => "mechanical",
            "thermal" => "thermal",
            _ => "schematic",
        };
        let mut found = false;
        for item in graph[map]
            .as_object()
            .ok_or_else(|| err("missing compiled topology"))?
            .values()
        {
            let ends = if map == "schematic" {
                &item["ends"]
            } else {
                item
            };
            let a = ends[0].as_str().ok_or_else(|| err("missing output"))?;
            let b = ends[1].as_str().ok_or_else(|| err("missing input"))?;
            if graph["pins"][a]["port"]["domain"] != domain {
                continue;
            }
            let model = |key: &str| &graph["bom"][key.split('.').next().unwrap()]["model"];
            if model(a) == source && model(b) == target {
                if found {
                    return Err(err("ambiguous power path"));
                }
                if domain == "linear" && graph["pins"][a]["port"]["axis"] != "Y" {
                    return Err(err("lift must use scene Y"));
                }
                if map == "schematic"
                    && graph["pins"][a]["port"]["limits"][0].as_f64().unwrap_or(0.) < 24.
                {
                    return Err(err("power path below source voltage"));
                }
                found = true;
                if map == "schematic" {
                    live &= item["engaged"] == true;
                }
            }
        }
        if !found {
            return Err(err(format!("missing {source} to {target} {domain}")));
        }
    }
    Ok(live)
}

fn run(mut req: Request) -> Result<Value, Error> {
    if !(1..=5000).contains(&req.duration_ms) || !matches!(req.steps_per_ms, 10 | 20) {
        return Err(err("unsupported duration or step"));
    }
    let study = req.study.to_string();
    let graph = assembly_graph::compile(&req.scene, &study)?;
    let mut live = connected(&graph)?;
    let mut sensing = sensor(&graph)?;
    let mut control = Controller::new(req.settings)?;
    let mut locked = req.locked;
    let mut events = Vec::new();
    let mut actions = std::collections::BTreeMap::new();
    for (t, a) in req.actions {
        if t >= req.duration_ms || actions.insert(t, a).is_some() {
            return Err(err("invalid intervention schedule"));
        }
    }
    let stroke = graph["bom"]
        .as_object()
        .unwrap()
        .values()
        .find(|v| v["model"] == "load_v1")
        .and_then(|v| v["travel_m"][1].as_f64())
        .filter(|x| *x > 0.)
        .ok_or_else(|| err("missing upward travel"))?;
    let d = req.drive;
    let (gear, reflected) = d.transmission()?;
    let dt = 0.001 / f64::from(req.steps_per_ms);
    // One independent DOF in the taut limit. The actuator maps Nm to N.
    let xml = format!(
        r#"<mujoco>
 <option gravity="0 -9.81 0" timestep="{dt}" integrator="RK4"/>
 <worldbody><body><joint name="lift" type="slide" axis="0 1 0" armature="{reflected}"/>
 <geom type="box" size=".05 .05 .05" mass="{}"/></body></worldbody>
 <equality><joint joint1="lift" active="false" solref=".001 1" solimp=".9999 .9999 .001"/></equality>
 <actuator><motor joint="lift" gear="{gear}"/></actuator></mujoco>"#,
        d.mass
    );
    let mut vfs = Vfs::new();
    vfs.add("model.xml", xml.as_bytes())?;
    let mut engine = Engine::from_vfs(&vfs)?;
    // SAFETY: engine owns the model for the full lifetime of both data buffers.
    let data = unsafe { mj_makeData(engine.model) };
    if data.is_null() {
        return Err(err("no trial buffer"));
    }
    let mut scratch = Scratch(data);
    let mut state = State::default();
    let mut samples = serde_json::Map::new();
    let mut ticks = 0u32;
    let mut movement = req.movement;
    let mut updated = None;
    if movement
        .as_ref()
        .is_some_and(|m| m.after_ms >= req.duration_ms)
    {
        return Err(err("movement outside run"));
    }
    for ms in 0..req.duration_ms {
        if ms % 5 == 0 {
            let before = control.report();
            control.sample(ms, sensing.then(|| Drive::encoder(state, gear)));
            if before["stale"] == false && control.report()["stale"] == true {
                events.push(json!({"tick":ticks,"cause":"encoder_timeout"}))
            }
        }
        if let Some(action) = actions.remove(&ms) {
            let cause = match action {
                Action::Release => {
                    locked = false;
                    "release"
                }
                Action::Replace => {
                    control.replace()?;
                    "replacement"
                }
                Action::Rearm => {
                    control.rearm()?;
                    "rearm"
                }
                Action::Speed(v) => {
                    control.set_speed(v)?;
                    "setpoint"
                }
                Action::Move(m) => {
                    if movement.is_some() {
                        return Err(err("conflicting movement"));
                    }
                    movement = Some(Movement {
                        after_ms: ms,
                        instance: m.instance,
                        translation_m: m.translation_m,
                    });
                    "connector_move"
                }
            };
            events.push(json!({"tick":ticks,"cause":cause}));
        }
        if movement.as_ref().is_some_and(|m| m.after_ms == ms) {
            let m = movement.take().unwrap();
            if !matches!(
                graph["bom"][&m.instance]["model"].as_str(),
                Some("plug_v1" | "control_v1")
            ) {
                return Err(err("only a connector can be repositioned"));
            }
            let inst = req
                .scene
                .instances
                .iter_mut()
                .find(|i| i.id == m.instance)
                .ok_or_else(|| err("unknown connector"))?;
            inst.transform.translation_m = m.translation_m;
            req.scene.revision = req
                .scene
                .revision
                .checked_add(1)
                .ok_or_else(|| err("revision overflow"))?;
            req.study["revision"] = json!(req.scene.revision);
            let next = assembly_graph::compile(&req.scene, &req.study.to_string())?;
            live = connected(&next)?;
            sensing = sensor(&next)?;
            events
                .push(json!({"tick":ticks,"cause":"connectivity","power":live,"encoder":sensing}));
            updated = Some(next);
        }
        for _ in 0..req.steps_per_ms {
            state = d.controlled(state, dt, control.output(live), locked, |torque| {
                // SAFETY: fixed internal MJCF has exactly one control and one scalar joint.
                // No caller XML or external state is loaded. Buffers are disjoint.
                unsafe {
                    if mj_copyData(scratch.0, engine.model, engine.data).is_null() {
                        return Err(err("trial copy failed"));
                    }
                    *(*scratch.0).eq_active = locked;
                    *(*scratch.0).ctrl = torque;
                    mj_step(engine.model, scratch.0);
                    let elapsed = (*scratch.0).time - (*engine.data).time;
                    if !elapsed.is_finite() || (elapsed - dt).abs() > 1e-12 {
                        return Err(err("rejected mechanical step"));
                    }
                    Ok((*(*scratch.0).qpos, *(*scratch.0).qvel))
                }
            })?;
            Drive::check_stroke(state, stroke)?;
            std::mem::swap(&mut engine.data, &mut scratch.0);
            ticks += 1;
            if let Some(cause) = control.accept(state, dt) {
                events.push(json!({"tick":ticks,"cause":cause,"control":control.report()}))
            }
        }
        let mut row = d.observe(state, live)?;
        row["control"] = control.report();
        row["supply_connected"] = json!(live);
        // SAFETY: one scalar joint in the accepted internal model.
        row["constraint_n"] = json!(unsafe { *(*engine.data).qfrc_constraint });
        row["tick"] = json!(ticks);
        row["revision"] = json!(req.scene.revision);
        samples.insert((ms + 1).to_string(), row);
    }
    Ok(
        json!({"engine":engine_version(),"events":events,"initial_graph":graph,"updated_graph":updated,"mjcf":xml,"accepted_ticks":ticks,"samples":samples}),
    )
}

pub fn cli() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let value: Value = serde_json::from_str(&input)?;
    if let Some(bench) = value.get("thermal_bench") {
        if value.as_object().unwrap().len() != 1 {
            return Err(err("unexpected thermal bench field").into());
        }
        println!("{}", serde_json::from_value::<Bench>(bench.clone())?.run()?);
    } else {
        println!("{}", run(serde_json::from_value(value)?)?);
    }
    Ok(())
}
