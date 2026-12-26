//! Exercise the same public design, regeneration and STEP path as Studio.
use forma_core::workbench::Design;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};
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
        "chain-3deg",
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
            Ok(())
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
