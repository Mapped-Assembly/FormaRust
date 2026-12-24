//! Native oracle for the portable surface acceptance runner.
use forma_core::workbench::Design;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

fn parse(raw: String) -> Result<Value, serde_json::Error> {
    serde_json::from_str(&raw)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Expected suite directory")?,
    );
    let suite: Vec<Value> = serde_json::from_slice(&fs::read(out.join("suite.json"))?)?;
    for case in suite {
        let key = case["key"].as_str().unwrap();
        let file = |ext: &str| out.join(format!("{key}.{ext}"));
        let mut nodes = case["nodes"].clone();
        let id = case["owner"].as_u64().unwrap() as u32;
        let mut doc = Design::default();
        let load = |nodes: &Value| json!({"op":"load","nodes":nodes}).to_string();
        let stock = parse(doc.edit(0, &load(&nodes), false)?)?;
        let mut samples = vec![];
        for q in case["probes"].as_array().unwrap() {
            let (u, v) = (q[0].as_f64().unwrap(), q[1].as_f64().unwrap());
            samples.push(json!([
                parse(doc.finish_sample(id, "grain", u, v)?)?,
                parse(doc.finish_channels(id, "grain", u, v, 0.1)?)?
            ]));
        }
        for q in case["blocked"].as_array().unwrap() {
            assert!(doc
                .finish_sample(id, "grain", q[0].as_f64().unwrap(), q[1].as_f64().unwrap())
                .unwrap_err()
                .contains("clipped"));
        }
        let tile = doc.finish_tile(
            id,
            "grain",
            case["size"].as_u64().unwrap() as u32,
            case["span"].as_f64().unwrap(),
        )?;
        fs::write(
            file("bin"),
            tile.into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>(),
        )?;
        let mut result = json!({"samples":samples});
        let mut invalid = nodes.clone();
        invalid.as_array_mut().unwrap().last_mut().unwrap()["finish"]["layers"][0]["target"] =
            json!("missing");
        assert!(doc.edit(1, &load(&invalid), false).is_err());
        let mut retained = stock["nodes"].clone();
        if case["detail"].is_object() {
            result["bare"] = stock["scene"]["bodies"][0].clone();
            let detail = case["detail"].clone();
            nodes.as_array_mut().unwrap().push(detail);
            let mut fork = nodes.clone();
            let mut twin = case["detail"].clone();
            twin["id"] = json!(4);
            fork.as_array_mut().unwrap().push(twin);
            assert!(doc
                .edit(1, &load(&fork), false)
                .unwrap_err()
                .contains("Unresolved finish"));
            let state = parse(doc.edit(1, &load(&nodes), false)?)?;
            retained = state["nodes"].clone();
            if let Some(expected) = case["floor_radius"].as_f64() {
                let q = case["probes"][3][1].as_f64().unwrap();
                let point = parse(doc.finish_sample(id, "grain", 0., q)?)?;
                assert!((point["point_mm"][0].as_f64().unwrap() - expected).abs() < 1e-8);
            }
            result["part"] = state["scene"]["bodies"][0].clone();
            let files = parse(doc.machine("inspection")?)?;
            result["mass"] = serde_json::from_str::<Value>(files["cad.json"].as_str().unwrap())?
                ["mass_kg"]
                .clone();
            fs::write(file("xml"), files["collision-3.xml"].as_str().unwrap())?;
            let measured = result["part"]["analytic_volume"].as_f64().unwrap();
            assert!((case["volume"].as_f64().unwrap() - measured).abs() < 1e-6);
            nodes[2]["feature"]["pattern"]["offset_mm"] = json!(500);
            assert!(doc
                .edit(2, &load(&nodes), false)
                .unwrap_err()
                .contains("trim"));
        } else {
            result["bare"] = stock["scene"]["surfaces"][0].clone();
            result["part"] = result["bare"].clone();
            nodes[0]["finish"]["layers"][0]["origin_uv"] = case["blocked"][0].clone();
            assert!(doc
                .edit(1, &load(&nodes), false)
                .unwrap_err()
                .contains("origin"));
        }
        let glb = doc.finish_glb(
            id,
            "grain",
            case["size"].as_u64().unwrap() as u32,
            3 * 1024 * 1024,
        )?;
        fs::write(file("glb"), &glb)?;
        let mut saved = Design::default();
        saved.edit(0, &load(&retained), false)?;
        assert!(
            saved.finish_glb(
                id,
                "grain",
                case["size"].as_u64().unwrap() as u32,
                3 * 1024 * 1024
            )? == glb
        );
        let step = doc.step()?;
        let reopened = parse(Design::import_step(&step)?)?;
        let mut copy = Design::default();
        copy.edit(0, &load(&reopened["nodes"]), false)?;
        fs::write(file("step"), step)?;
        fs::write(file("json"), serde_json::to_vec(&result)?)?;
        println!("{key} OK");
    }
    Ok(())
}
