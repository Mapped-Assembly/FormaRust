//! Exercise the same public design, regeneration and STEP path as Studio.
use forma_core::workbench::Design;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Explicit picks after interchanging two input roofs. These
/// references must not use the saved-key matcher under test in Studio.
fn reordered_reference(
    name: &str,
    nodes: &[Value],
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let (other, vertices, edges): (usize, &[usize], &[usize]) = match name {
        "uneven-tree" | "curved-tree" | "oblique-tree" | "oblique-double-exit" => {
            (3, &[0, 3, 2, 1], &[4, 5, 2, 3, 0, 1, 8, 7, 6])
        }
        "oblique-loop" => (3, &[0, 2, 1], &[0, 2, 1, 4, 5, 3]),
        "mixed-forks" => (3, &[0, 1], &[0, 1, 2, 3, 4, 5]),
        "repeat-four" | "repeat-inward" => (5, &[0, 1], &[1, 2, 0, 5, 3, 4, 6]),
        "repeat-chain" | "repeat-oblique" => {
            (5, &[0, 1, 2, 3], &[1, 0, 3, 2, 4, 5, 6, 7, 8, 9, 10])
        }
        _ => return Ok(()),
    };
    let mut changed = nodes.to_vec();
    changed.swap(1, other);
    for i in [1, other] {
        changed[i + 1]["feature"]["right"] = changed[i]["id"].clone();
    }
    let fillet = &mut changed.last_mut().unwrap()["feature"];
    fillet.as_object_mut().unwrap().remove("edge_ref");
    for (group, order) in [("vertices", vertices), ("edges", edges)] {
        let radii = &mut fillet["network_radii"][group];
        *radii = Value::Array(order.iter().map(|&i| radii[i].clone()).collect());
    }
    let mut design = Design::default();
    let state: Value = serde_json::from_str(&design.edit(
        0,
        &json!({"op":"load","nodes":changed}).to_string(),
        false,
    )?)?;
    let dir = out.join("reordered");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join(format!("{name}.step")), design.step()?)?;
    fs::write(
        dir.join(format!("{name}.json")),
        json!({"version":1,"nodes":state["nodes"]}).to_string(),
    )?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/blends178");
    let out = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Pass an output directory")?,
    );
    fs::create_dir_all(&out)?;
    let mut errors = vec![];
    for name in [
        "rim-flush",
        "rim-stepped",
        "seam-hidden",
        "seam-exposed",
        "branch-straight",
        "branch-bent",
        "grid-repeat",
        "inside-upright",
        "inside-shifted",
        "dense-11p5deg",
        "dense-12p5deg",
        "dense-13p5deg",
        "dense-14p5deg",
        "dense-12deg",
        "dense-14deg",
        "dense-union",
        "dense-inward",
        "long-four",
        "long-seven",
        "long-inward",
        "shifted-chain",
        "tilted-chain",
        "mirrored-chain",
        "chain-1deg",
        "chain-3deg",
        "chain-4deg",
        "chain-6deg",
        "chain-7deg",
        "chain-9deg",
        "chain-13deg",
        "chain-14deg",
        "chain-15deg",
        "chain-8deg",
        "chain-10deg",
        "chain-11deg",
        "chain-12deg",
        "chain-7p5deg",
        "chain-8p5deg",
        "chain-11p5deg",
        "chain-12p5deg",
        "tilted-center",
        "repeat-four",
        "repeat-inward",
        "repeat-chain",
        "repeat-oblique",
        "repeat-offset",
        "curved-loop",
        "curved-valley",
        "curved-tree",
        "curved-five",
        "curved-six",
        "mixed-forks",
        "mixed-valleys",
        "double-four",
        "five-spoke",
        "six-spoke",
        "fork",
        "linked-forks",
        "fork-chain",
        "fork-ladder",
        "oblique-loop",
        "oblique-tree",
        "oblique-double-exit",
        "bowed-bridge",
        "return-fold",
        "warped-fold",
        "multispan-fold",
        "smooth-fold",
        "rational-fork",
        "cubic-fork",
        "skew-notch",
        "skew-plinth",
        "notch",
        "plinth",
        "cross-valley",
        "cross-crest",
        "duo",
        "terrace",
        "three-roofs",
        "tapered-l",
        "pyramid",
        "loop",
        "offset-loop",
        "offset-valley",
        "twin-loops",
        "split",
        "reentrant",
        "asymmetric",
        "angled-tee",
        "equal-tee",
        "equal-cross",
        "network",
        "mixed",
        "crown",
        "trough",
        "tee",
        "cross",
        "passage",
        "boss",
        "variable",
        "bore",
        "junction",
        "corner",
        "rail",
        "oblique",
        "ring-chain",
        "rail-chain",
        "ridge",
        "valley",
        "fold-contact",
        "fold",
        "saddle-fork",
        "loft-all",
        "mixed-l",
        "mixed-members",
        "independent-notch",
        "pinch",
        "quartic",
        "section-return",
        "river",
        "weave",
        "twin-forks",
        "twin-valleys",
        "obtuse-loop",
        "uneven-tree",
        "pentagon-valley",
        "fold-stations",
    ] {
        let export = || -> Result<(), Box<dyn std::error::Error>> {
            let mut design = Design::default();
            let doc: Value =
                serde_json::from_str(&fs::read_to_string(root.join(format!("{name}.json")))?)?;
            let state: Value = serde_json::from_str(&design.edit(
                0,
                &json!({"op":"load","nodes":doc["nodes"]}).to_string(),
                false,
            )?)?;
            let body = &state["scene"]["bodies"][0];
            let nodes = state["nodes"].as_array().unwrap();
            println!(
                "{} {} {} {}",
                name,
                nodes.last().unwrap()["feature"]["edge_ref"],
                body["volume"],
                body["mesh"].as_array().unwrap().len()
            );
            fs::write(out.join(format!("{name}.step")), design.step()?)?;
            fs::write(
                out.join(format!("{name}.json")),
                json!({"version":1,"nodes":nodes}).to_string(),
            )?;
            reordered_reference(name, nodes, &out)
        };
        if let Err(e) = export() {
            errors.push(format!("{name}: {e}"));
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n").into());
    }
    Ok(())
}
