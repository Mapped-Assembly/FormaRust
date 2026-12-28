//! Load only XML regenerated from the pinned assembly and STEP sources.
use super::{engine_version, ffi, Engine, Vfs};
use forma_core::workbench::compile_machine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{self, Read};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn load(machine: &Value) -> Result<Engine> {
    let mut vfs = Vfs::new();
    vfs.add(
        "model.xml",
        machine["model_xml"]
            .as_str()
            .ok_or("Missing XML")?
            .as_bytes(),
    )?;
    Ok(Engine::from_vfs(&vfs)?)
}

pub fn cli(args: &[String]) -> Result<()> {
    let mut input = String::new();
    io::stdin()
        .take(32 * 1024 * 1024 + 1)
        .read_to_string(&mut input)?;
    if input.len() > 32 * 1024 * 1024 {
        return Err("Package too large".into());
    }
    match args {
        [op] if op == "build" => {
            if input.len() > 8 * 1024 * 1024 {
                return Err("Source exceeds 8 MiB".into());
            }
            let machine = compile_machine(&input)?;
            load(&machine)?;
            let package = json!({"format":"forma.cad-machine/1","engine":engine_version(),"source":input,"machine":machine});
            println!("{}", json!({"sha256":hash(&package),"package":package}));
        }
        [op, pin] if op == "run" => {
            let envelope: Value = serde_json::from_str(&input)?;
            let package = &envelope["package"];
            if envelope["sha256"] != *pin || hash(package) != *pin {
                return Err("Package digest mismatch".into());
            }
            let source = package["source"].as_str().ok_or("Missing source")?;
            let machine = compile_machine(source)?;
            if package["format"] != "forma.cad-machine/1"
                || package["engine"] != engine_version()
                || package["machine"] != machine
            {
                return Err("Package disagrees with regenerated machine".into());
            }
            println!("{}", simulate(&machine, pin)?);
        }
        _ => return Err("Expected cad-machine build or cad-machine run SHA256".into()),
    }
    Ok(())
}

fn hash(value: &Value) -> String {
    format!("{:x}", Sha256::digest(value.to_string()))
}

fn simulate(machine: &Value, pin: &str) -> Result<Value> {
    let engine = load(machine)?;
    let controls = machine["controls"].as_array().ok_or("Missing controls")?;
    let bodies = machine["bodies"].as_array().ok_or("Missing bodies")?;
    let n = controls.len() as i64;
    let mut contacts = std::collections::BTreeMap::new();
    let mut samples = Vec::new();
    let mut compiled = Vec::new();
    // SAFETY: Engine owns both allocations. Generated models have one scalar
    // actuator per joint and one geometry per non-world body in preorder.
    unsafe {
        let m = &*engine.model;
        if m.nu != n
            || m.nq != n
            || m.nv != n
            || m.njnt != n
            || m.nbody != bodies.len() as i64 + 1
            || m.ngeom != m.nbody - 1
        {
            return Err("Unexpected compiled machine dimensions".into());
        }
        for (i, body) in bodies.iter().enumerate() {
            let mass = *m.body_mass.add(i + 1);
            let inertia = std::slice::from_raw_parts(m.body_inertia.add((i + 1) * 3), 3);
            let expected = body["stock"]["mass_kg"].as_f64().ok_or("Missing mass")?;
            if !mass.is_finite()
                || (expected - mass).abs() > 1e-10
                || inertia.iter().any(|x| !x.is_finite() || *x <= 0.)
            {
                return Err("Invalid compiled mass or inertia".into());
            }
            compiled.push(
                json!({"component":body["component"],"mass_kg":mass,"principal_kg_m2":inertia}),
            );
        }
        for (i, c) in controls.iter().enumerate() {
            *(*engine.data).ctrl.add(i) = c["target_si"].as_f64().ok_or("Missing target")?;
        }
        for tick in 0..=10000 {
            if tick > 0 {
                ffi::mj_step(engine.model, engine.data);
            }
            if tick % 500 == 0 {
                ffi::mj_forward(engine.model, engine.data);
            }
            let d = &*engine.data;
            if d.warning.iter().any(|x| x.number != 0)
                || !d.time.is_finite()
                || (d.time - tick as f64 * 0.0001).abs() > 1e-8
            {
                return Err("Unstable simulation".into());
            }
            for idx in 0..d.ncon as usize {
                let contact = &*d.contact.add(idx);
                let mut pair = contact.geom;
                pair.sort();
                let [a, b] = pair;
                if a < 0 || i64::from(b) >= m.ngeom {
                    return Err("Invalid geom contact".into());
                }
                contacts.entry(pair).or_insert_with(||json!({"a":bodies[a as usize]["occurrence"],
                    "b":bodies[b as usize]["occurrence"],"first_tick":tick,"distance_mm":contact.dist*1000.}));
            }
            if tick % 500 == 0 {
                let q = std::slice::from_raw_parts(d.qpos, controls.len());
                let xyz = std::slice::from_raw_parts(d.xpos.add(3), 3 * bodies.len());
                let rotations = std::slice::from_raw_parts(d.xmat.add(9), 9 * bodies.len());
                if q.iter().chain(xyz).chain(rotations).any(|v| !v.is_finite()) {
                    return Err("Nonfinite motion".into());
                }
                samples.push(json!({"tick":tick,"q_si":q,"world_m":xyz.as_chunks::<3>().0,"rotation_rows":rotations.as_chunks::<9>().0}));
            }
        }
    }
    Ok(
        json!({"sha256":pin,"engine":engine_version(),"timestep_s":0.0001,"bodies":compiled,
        "controls":controls,"contacts":contacts.into_values().collect::<Vec<_>>(),"samples":samples}),
    )
}
