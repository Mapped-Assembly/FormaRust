"""Freeze the Actions contract. Regeneration is explicit and requires review."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
from typing import Any

import yaml

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BASELINE = HERE / "baseline.json"
Record = dict[str, Any]

# A workflow cannot express every fixture or negative control in its YAML.
# Keep those annotations next to the generator and require new jobs to opt in.
# Each row lists profile, inputs, and controls in addition to the step inventory.
SCOPES = {
    "blend-acceptance/export": ("Rust debug", "blends178", "export before installing CAD tools"),
    "blend-acceptance/verify": ("independent OCP", "acceptance-native", "revision and solid checks in fresh processes"),
    "blend-session/chromium": ("Rust + offline Chromium", "blends178", "cold and persistent browser sessions"),
    "cad-migration/audit": ("native and worker", "guided-assembly, pinned OpenCAD and OpenForma", "retired signatures and pins"),
    "cad-migration/independent-geometry": ("independent OCP", "cad175", "geometry comparison"),
    "cad-parity/parity": ("native + offline WASM", "cad175, Aegis", "culling, transforms and parity"),
    "cad-parity/reference": ("independent OCP", "cad175", "reference geometry"),
    "ci/validate": ("debug, release, wasm32, Python 3.11", "Aegis, guided fixtures, 5108, room-table", "153 pairs, both pilots, blocked and partial assembly, round trips"),
    "ci/inventory-kit": ("WASM + Studio", "inventory matrix", "Aegis fit and guarded checks"),
    "ci/portability": ("native + Node + offline Chromium", "inventory-kit", "scene, inventory and shift parity"),
    "construction/construction": ("release + MuJoCo", "held-out construction orders", "cold starts, policies, recovery and competition"),
    "demo/package": ("installed Linux", "pinned OpenIndustries", "offline install, identity, restart"),
    "distribution/installed": ("installed workspace", "OI, reference recording", "MCP, HTML, independent playback, offline restart"),
    "embodied-playback/playback": ("browser", "P5.6 recordings", "24 trial rescore"),
    "execution/physics": ("default, debug + MuJoCo, WASM, release", "grasp-gantry, projects126, P5.3, Aegis", "projects.json, physics.json, Cartesian wait, ignored ownership, collision, WebGL loss, forks and recovery"),
    "execution/offline-resume": ("isolated offline Chromium", "native-dwell-handoff", "no checkout or network during resume"),
    "goose-spike/native": ("Goose + Linux MuJoCo", "P5.6, P8, P9, trajectory", "budget, replanning and recovery"),
    "independent-workcell/kit": ("WASM + Studio", "workcell package", "revision binding"),
    "independent-workcell/native": ("release + MuJoCo", "workcell service", "platform engine linkage"),
    "independent-workcell/installed": ("clean native + offline", "common and native packages", "no Git checkout, boundary states"),
    "independent-workcell/parity": ("cross-platform", "Linux and Windows measurements", "compare checkpoints and results"),
    "live-goose-reasoning/live": ("live model + physics", "Goose scenarios", "real tool loop and measured evidence"),
    "locator-tooling/tooling": ("release + MuJoCo", "production locator and bridge", "jam, absent tools and proof load"),
    "locator-tooling/spacer-handoff": ("release + offline Studio", "spacer batch and locator comparison", "spent blanks after reopen"),
    "material-exchange/build": ("release + MuJoCo", "teams", "policy, LLM and production tests"),
    "material-exchange/exchange": ("native release", "teams and exchange-runtime", "13 scenarios including broken, blind and stalled"),
    "openforma-adapter/authoring": ("compat-tests + Python 3.12", "pinned OpenForma and OI, guided, 5108", "installed legacy HTTP and browser acceptance"),
    "production-sandboxes/production": ("release + MuJoCo", "production orders", "opaque orders in fresh processes"),
    "release-wheel/installed": ("native archive + WASM", "pinned OI workspace", "exact fixture bytes and platform ABI"),
    "release-wheel/projects": ("installed Linux + offline WASM", "standalone-linux-x86_64, projects126, production", "native and browser trials by project group, checkpoint and seed evidence"),
    "release-wheel/clean": ("installed archive", "workspace package and HTML kits", "Linux projects.json, MCP, offline restart, publication and replay clock"),
    "step-assemblies/nested": ("native + Workbench + OCP", "STEP assemblies", "clean importer before independent reader"),
    "sync-dev-after-release/sync": ("release automation", "main and dev refs", "fast-forward or request merge"),
    "workspace/installed": ("installed workspace", "pinned OI workspace", "offline edit, save and restart"),
}


def read(path: Path) -> Record:
    """Use string scalars so the YAML 1.1 loader does not rename 'on' to True."""
    return yaml.load(path.read_bytes(), Loader=yaml.BaseLoader)


def job_spec(slug: str, key: str, job: Record) -> Record:
    """Keep matrix and conditions intact, including conditional uploads."""
    scope = (("read-only", "push tree and PR merge parents", "live PR job, tree and event equivalence")
             if key == "overlap" else SCOPES[f"{slug}/{key}"])
    needs = job.get("needs", [])
    cases, artifacts = [], []
    for step in job["steps"]:
        if step.get("uses", "").startswith("actions/upload-artifact@"):
            artifacts.append({"if": step.get("if", "success()"), **step["with"]})
        elif "run" in step or "name" in step:
            name = step.get("name") or step["run"].splitlines()[0]
            cases.append(f"{name} [if {step['if']}]" if "if" in step else name)
    return {
        "name": job.get("name", key), "needs": [needs] if isinstance(needs, str) else needs,
        "if": job.get("if", "success()"), "os": job["runs-on"],
        "matrix": job.get("strategy", {}).get("matrix", {}),
        **({"concurrency": job["concurrency"]} if "concurrency" in job else {}),
        "profile": scope[0], "fixtures": scope[1], "controls": scope[2],
        "cases": cases, "artifacts": artifacts,
    }


def inventory(folder: Path) -> Record:
    """Fingerprint full definitions to catch hidden command and condition drift."""
    workflows = {}
    for path in sorted(folder.iterdir()):
        if path.suffix not in (".yml", ".yaml"):
            continue
        data = read(path)
        triggers = data["on"]
        if isinstance(triggers, list):
            triggers = dict.fromkeys(triggers, "")
        workflows[f".github/workflows/{path.name}"] = {
            "name": data["name"], "on": triggers,
            "concurrency": data.get("concurrency"),
            "jobs": {k: job_spec(path.stem, k, v) for k, v in data["jobs"].items()},
            "sha256": hashlib.sha256(path.read_text(encoding="utf-8").encode()).hexdigest(),
        }
    return {"schema": 1, "workflows": workflows}


def main() -> None:
    """Report stale definitions without automatically blessing the candidate."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="regenerate after reviewing workflow changes")
    args = parser.parse_args()
    current = inventory(ROOT / ".github/workflows")
    if args.write:
        BASELINE.write_text(json.dumps(current, indent=2) + "\n", encoding="utf-8")
    expected = json.loads(BASELINE.read_bytes())
    if current != expected:
        new, old = current["workflows"], expected["workflows"]
        diff = sorted(k for k in new.keys() | old.keys() if new.get(k) != old.get(k))
        parser.error(f"review coverage changes in {diff}, then run scripts/ci/inventory.py --write")
    print(f"Verified {len(current['workflows'])} workflow definitions.")


if __name__ == "__main__":
    main()
