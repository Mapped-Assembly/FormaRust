//! Material inheritance through a fillet and two Boolean cuts, including reload.
use forma_core::workbench::Design;
use serde_json::{json, Value};
use xmltree::Element;

fn load(nodes: &Value) -> Design {
    let mut design = Design::default();
    design
        .edit(0, &json!({"op":"load","nodes":nodes}).to_string(), false)
        .unwrap();
    design
}

fn find_crank(node: &Element) -> Option<&Element> {
    if node.name == "body" && node.attributes.get("name").is_some_and(|s| s == "part_15") {
        return Some(node);
    }
    node.children
        .iter()
        .filter_map(|child| child.as_element())
        .find_map(find_crank)
}

fn crank(xml: &str) -> (f64, [f64; 6]) {
    let root = Element::parse(xml.as_bytes()).unwrap();
    let body = find_crank(&root).expect("missing crank in joint model");
    let attrs = &body.get_child("inertial").unwrap().attributes;
    let inertia = attrs["fullinertia"]
        .split_whitespace()
        .map(|s| s.parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    (attrs["mass"].parse().unwrap(), inertia.try_into().unwrap())
}

fn fixture(assignments: &[(u32, &str)]) -> Value {
    let mut doc: Value = serde_json::from_str(include_str!(
        "../../../fixtures/assembly180/four-bar.forma.json"
    ))
    .unwrap();
    for &(id, name) in assignments {
        let node = doc["nodes"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|node| node["id"] == id)
            .unwrap();
        node["material"] = json!(name);
    }
    doc["nodes"].take()
}

fn export(nodes: &Value) -> Value {
    let design = load(nodes);
    let files: Value = serde_json::from_str(&design.machine("inspection").unwrap()).unwrap();
    let report: Value = serde_json::from_str(files["cad.json"].as_str().unwrap()).unwrap();
    let part = report["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["node"] == 15)
        .unwrap();
    let model: Value = serde_json::from_str(&design.joint_model().unwrap()).unwrap();
    let saved: Value = serde_json::from_str(files["design.forma.json"].as_str().unwrap()).unwrap();
    json!({"nodes":saved["nodes"],"part":part,"model":model})
}

#[test]
fn inspection_and_joints_share_the_same_stock_after_reload() {
    let mut trace = Vec::new();
    let mut check = |assignments: &[(u32, &str)], expected: &str, density: f64| {
        let nodes = fixture(assignments);
        let result = export(&nodes);
        let part = &result["part"];
        assert_eq!(part["material"], expected);
        assert_eq!(part["density_kg_m3"], density);
        let (mass, inertia) = crank(result["model"]["xml"].as_str().unwrap());
        assert!((mass - part["mass_kg"].as_f64().unwrap()).abs() < 1e-10);
        assert!((mass - density * part["volume_mm3"].as_f64().unwrap() * 1e-9).abs() < 1e-10);
        assert!(inertia[..3].iter().all(|v| *v > 0.));
        for (before, after) in nodes
            .as_array()
            .unwrap()
            .iter()
            .zip(result["nodes"].as_array().unwrap())
        {
            assert_eq!(before["material"], after["material"]);
        }
        assert_eq!(export(&result["nodes"]), result);
        trace.push(result);
        (mass, inertia)
    };
    let aluminum = check(&[], "aluminum", 2700.);
    let steel = check(&[(15, "steel")], "steel", 7850.);
    assert_eq!(check(&[(10, "steel")], "steel", 7850.), steel);
    assert_eq!(
        check(&[(10, "steel"), (15, "aluminum")], "aluminum", 2700.),
        aluminum
    );
    // A nearer assignment on the fillet wins. Neither drill contributes stock.
    assert_eq!(
        check(
            &[(10, "brass"), (11, "steel"), (12, "nylon"), (14, "brass")],
            "steel",
            7850.
        ),
        steel
    );
    for (a, s) in aluminum.1.into_iter().zip(steel.1) {
        assert!((s - a * 7850. / 2700.).abs() < 1e-15);
    }
    if let Some(path) = std::env::var_os("FOUR_BAR_MATERIAL_TRACE") {
        std::fs::write(path, serde_json::to_vec(&trace).unwrap()).unwrap();
    }
}

#[test]
fn unsupported_inherited_material_cannot_silently_become_aluminum() {
    let design = load(&fixture(&[(10, "unknown-alloy")]));
    for result in [design.machine("inspection"), design.joint_model()] {
        assert!(result.unwrap_err().contains("unknown-alloy"));
    }
}
