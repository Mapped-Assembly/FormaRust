//! Native driver for the fixed #81 experiment. Fault injection affects only
//! servo commands. The same engine and its passive plastic state survive retries.
use super::{engine_version, Engine, Error, Feedback, Physics};
use forma_core::locator::forming;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io, slice};

const MODEL: &[u8] = include_bytes!("../../../../fixtures/production/locator/forming.xml");

struct Driver<'a> {
    engine: Engine,
    case: &'a str,
    trace: Option<Vec<Value>>,
    gate_closed: bool,
}

impl Physics for Driver<'_> {
    fn step(&mut self, commands: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        let mut controls = commands.clone();
        if self.case == "no-press" {
            controls.insert("punch".into(), 0.);
        }
        if self.case == "stuck" {
            self.gate_closed |= controls["gate"] >= 20.;
            if self.gate_closed {
                controls.insert("gate".into(), 20.);
            }
        }
        let frame = self.engine.step(&controls)?;
        if let Some(rows) = &mut self.trace {
            let mut mm = vec![0.; self.engine.bindings.len()];
            for binding in &self.engine.bindings {
                mm[binding.a] = controls[&binding.id];
            }
            // SAFETY: The engine owns both live arrays for this immutable model.
            // Copy into JSON before the next tick. This model has two plastic webs.
            unsafe {
                let m = &*self.engine.model;
                let d = &*self.engine.data;
                if m.nplastic != 2 {
                    return Err(super::err("Expected two plastic coordinates"));
                }
                rows.push(json!([
                    mm,
                    slice::from_raw_parts(d.qpos, m.nq as usize),
                    slice::from_raw_parts(d.plastic, m.nplastic as usize)
                ]));
            }
        }
        Ok(frame)
    }
}

pub fn cli(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let usage = "spacer-cell clean|jam|late-jam|blocked|stuck|no-press|no-stop|restored [--trace]";
    let (case, trace) = match args {
        [case] => (case.as_str(), false),
        [case, flag] if flag == "--trace" => (case.as_str(), true),
        _ => return Err(usage.into()),
    };
    if !matches!(
        case,
        "clean" | "jam" | "late-jam" | "blocked" | "stuck" | "no-press" | "no-stop" | "restored"
    ) {
        return Err(usage.into());
    }
    let mut axes = Vec::new();
    let mut bindings = json!({});
    for (name, max) in [
        ("index", 91),
        ("ram", 216),
        ("gate", 20),
        ("seat", 7),
        ("stop", 10),
        ("punch", 15),
        ("probe", 16),
    ] {
        axes.push(json!({"axis_id":name,"unit":"mm","minimum":0,"maximum":max,"neutral":0}));
        bindings[name] = json!({"joint":name,"actuator":name,"control":"position"});
    }
    let config = json!({"model":"forming.xml","artifacts":[],"definition":{"axes":axes},"bindings":bindings});
    let engine = Engine::from_inputs(
        &BTreeMap::from([("forming.xml".into(), MODEL.to_vec())]),
        &config,
    )?;
    let initial = engine.feedback();
    let mut driver = Driver {
        engine,
        case,
        trace: trace.then(Vec::new),
        gate_closed: false,
    };
    let mut report = forming::run(&mut driver, initial, case)?;
    report["mujoco"] = json!(engine_version());
    report["model_sha256"] = json!(format!("{:x}", Sha256::digest(MODEL)));
    report["order_sha256"] = json!(format!("{:x}", Sha256::digest(forming::ORDER)));
    if let Some(rows) = driver.trace {
        report["trace"] = Value::Array(rows);
    }
    serde_json::to_writer(io::BufWriter::new(io::stdout().lock()), &report)?;
    Ok(())
}
