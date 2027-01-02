//! Acceptance 01 uses synthetic bounding solids and independent pin mutations.
use forma_core::{assembly_graph::compile, Error, Scene};
use serde_json::{json, Value};

fn fixture() -> Value {
    serde_json::from_str(include_str!("winch/assembly.json")).unwrap()
}
fn run(doc: &Value) -> Result<Value, Error> {
    let scene: Scene = serde_json::from_value(doc["scene"].clone()).unwrap();
    compile(&scene, &doc["study"].to_string())
}
#[test]
fn projections_share_identities() {
    let g = run(&fixture()).unwrap();
    assert_eq!(g["bom"].as_object().unwrap().len(), 23);
    assert_eq!(g["netlist"].as_object().unwrap().len(), 12);
    assert_eq!(
        g["mechanical"]["rotor"],
        json!(["motor.rotor", "gear.rotor"])
    );
    assert_eq!(
        g["thermal"]["cooling"],
        json!(["motor.cooling", "sink.cooling"])
    );
    assert_eq!(g["pins"]["load.rope"]["port"]["unit"], "m/s");
    assert_eq!(g["harness"]["feedback"]["ends"], g["netlist"]["feedback"]);
    assert_eq!(g["bom"]["supply"]["length_m"], 1.8);
    assert_eq!(g["bom"]["load"]["travel_m"], json!([0., 2., 0.]));
    assert!((g["harness"]["supply"]["route_m"].as_f64().unwrap() - 0.6).abs() < 1e-10);
}
#[test]
fn physical_unplug_only_removes_conducting_edge() {
    let mut d = fixture();
    let baseline = run(&d).unwrap();
    d["scene"]["instances"][2]["transform"]["translation_m"][0] = json!(-0.48);
    let open = run(&d).unwrap();
    assert_eq!(open["schematic"]["contact"]["engaged"], false);
    assert!(open["netlist"].get("contact").is_none());
    assert_eq!(
        open["netlist"]["sensor_supply"],
        baseline["netlist"]["sensor_supply"]
    );
    d["scene"]["instances"][2]["transform"]["translation_m"][0] = json!(-0.5);
    assert_eq!(run(&d).unwrap(), baseline);
}
#[test]
fn stable_under_reordering_and_unit_roundtrip() {
    let mut d = fixture();
    let g = run(&d).unwrap();
    let s = &mut d["study"];
    s["length_unit"] = json!("m");
    for p in s["parts"].as_array_mut().unwrap() {
        p["travel"] = g["bom"][p["id"].as_str().unwrap()]["travel_m"].clone();
        for pin in p["ports"].as_array_mut().unwrap() {
            for x in pin["offset"].as_array_mut().unwrap() {
                *x = json!(x.as_f64().unwrap() * 0.001)
            }
        }
    }
    for l in s["links"].as_array_mut().unwrap() {
        if l.get("wire").is_some() {
            l["wire"] = g["harness"][l["id"].as_str().unwrap()]["wire"].clone();
        }
    }
    for k in ["parts", "links"] {
        s[k].as_array_mut().unwrap().reverse();
    }
    assert_eq!(run(&d).unwrap(), g);
}
#[test]
fn reject_incoherent_edits() {
    for (ptr, val, path) in [
        ("/study/revision", json!(0), "revision"),
        (
            "/study/parts/0/digest",
            json!("old"),
            "parts.battery.digest",
        ),
        (
            "/study/parts/0/ports/0/unit",
            json!("A"),
            "battery.supply.unit",
        ),
        ("/study/links/0/to", json!("fuse.stale"), "links.supply.to"),
        (
            "/study/links/0/to",
            json!("battery.ground"),
            "links.supply.to",
        ),
        (
            "/study/parts/1/ports/0/domain",
            json!("return"),
            "links.supply.to",
        ),
        (
            "/study/links/0/wire/length",
            json!(619),
            "links.supply.wire.length",
        ),
        (
            "/study/links/0/wire/limits",
            json!([24, 10]),
            "links.supply.wire",
        ),
        ("/study/links/7/to", json!("gear.rotor"), "links.reducer.to"),
        ("/study/parts/5/ports/0/axis", json!("Y"), "links.rotor.to"),
        (
            "/scene/instances/5/transform/translation_m/1",
            json!(0.002),
            "links.rotor",
        ),
        ("/study/parts/7/travel/1", json!(2300), "parts.load"),
        (
            "/study/links/0/wire/via/0",
            json!([200, -500, 0]),
            "links.supply.wire",
        ),
        (
            "/study/links/0/wire/via/0",
            json!([0, 600, 0]),
            "links.supply.wire",
        ),
    ] {
        let mut d = fixture();
        *d.pointer_mut(ptr).unwrap() = val;
        assert_eq!(run(&d).unwrap_err().path, path, "{ptr}");
    }
}

#[test]
fn require_full_inventory_and_aligned_travel() {
    let mut d = fixture();
    d["study"]["parts"].as_array_mut().unwrap().pop();
    assert_eq!(run(&d).unwrap_err().path, "parts.aux");
    let mut d = fixture();
    d["study"]["parts"][7]["travel"][0] = json!(1);
    assert_eq!(run(&d).unwrap_err().path, "parts.load.travel");
    let mut d = fixture();
    d["scene"]["instances"][7]["transform"]["translation_m"][0] = json!(0.21);
    assert_eq!(run(&d).unwrap_err().path, "links.rope");
}

#[test]
fn open_return_and_missing_terminal_are_distinct() {
    let mut d = fixture();
    let ground = &mut d["study"]["links"][3];
    ground.as_object_mut().unwrap().remove("wire");
    ground["plug"] = json!(true);
    let graph = run(&d).unwrap();
    assert_eq!(graph["schematic"]["ground"]["engaged"], false);
    assert!(graph["netlist"].get("ground").is_none());
    d["study"]["links"].as_array_mut().unwrap().remove(3);
    assert_eq!(run(&d).unwrap_err().path, "battery.ground");
}
