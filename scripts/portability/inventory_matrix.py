"""Package the candidate browser build and replay all inventory and scheduling traces per OS."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
from pathlib import Path

from evidence import Record, digest

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
HOSTS = {
    "candidate-native": "Current forma-service inventory CLI",
    "candidate-node": "Current private scene WASM in headless Node",
    "candidate-studio": "Current offline Studio formaInventory API",
}
BROWSER = (
    "target/agent-studio.html",
    "bindings/browser/pkg/forma_wasm.js",
    "bindings/browser/pkg/forma_wasm_bg.wasm",
)
FIXTURES = {
    "fixtures/factory/mill.json": "029f936c1eec7e907597b09185d981f9f91c94be53cb1a76266b67fbae69d753",
    "fixtures/factory/inventory/contention.json": "38dc864a579eeb1df982a88b0abc69f39589223af2c874b90adcf378889d89b0",
    "fixtures/factory/warehouse.json": "55f0b4118d3d890f59c4870af9e35a02fc4635dda1d455e067668ae8593ebde0",
}
# The independent race may choose either winner. Ordered operations are invariant.
TRACES = {
    "shift-mill": "889f3cf57c65516096f3e5f5fd8d1a3e0bbd48487ccd92bae9eb6375fc21f808",
    "shift-warehouse": "9a8589b3537746f4ad936a89e336633d822cc251a10d88add0425af40d3d46c2",
    "contention": "edcb4ba5fc7d90a8e75be8a7c2ce2e5fca6cb27af7e356b6c40d869d8d4ab2e6",
    "warehouse": "f8beec6bfcc82bba8a3a372897d339b4c280e0aff6d244fb7892244386587a1f",
}


def metadata(path: Path) -> Record:
    """Identify a nonempty consumer payload."""
    size = path.stat().st_size
    if not size:
        raise ValueError(f"Empty inventory payload: {path}")
    return {"bytes": size, "sha256": digest(path)}


def package(dest: Path) -> None:
    """Stage the shared build with commit and content pins for both runners."""
    for name in BROWSER:
        (dest / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / name, dest / name)
    revision = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
    ).strip()
    manifest = {
        "candidate": revision,
        "files": {n: metadata(dest / n) for n in BROWSER},
    }
    (dest / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")


def stage(kit: Path, work: Path, revision: str) -> None:
    """Reject a stale or incomplete browser kit before executing its contents."""
    manifest = json.loads((kit / "manifest.json").read_bytes())
    if manifest.get("candidate") != revision:
        raise ValueError("Inventory kit revision mismatch")
    for name in BROWSER:
        path = work / name
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(kit / name, path)
        if metadata(path) != manifest["files"].get(name):
            raise ValueError(f"Inventory payload mismatch: {name}")
    for name, expected in FIXTURES.items():
        raw = (ROOT / name).read_bytes().replace(b"\r\n", b"\n")
        if hashlib.sha256(raw).hexdigest() != expected:
            raise ValueError(f"Inventory fixture mismatch: {name}")
        (work / name).parent.mkdir(parents=True, exist_ok=True)
        (work / name).write_bytes(raw)


def qualify(results: dict[str, Record]) -> Record:
    """Require all full comparisons, restart races and failed Studio writes."""
    if results.keys() != TRACES.keys():
        raise ValueError("Expected inventory and shift evidence for both workloads")
    cases = {}
    for name, golden in TRACES.items():
        result = results[name]
        valid = {
            "contention": {"east", "west"},
            "warehouse": {"north", "express"},
            "shift-mill": {"a", "b"},
            "shift-warehouse": {"a", "b"},
        }[name]
        if (
            result.get("hosts") != ["native", "node", "studio"]
            or set(result.get("winners", {})) != set(result["hosts"])
            or not set(result["winners"].values()) <= valid
            or result.get("abortedStudioWrite") is not True
            or not result.get("chromium")
        ):
            raise ValueError(f"Incomplete {name} host evidence")
        trace = result["trace"]
        encoded = json.dumps(
            trace, sort_keys=True, separators=(",", ":"), allow_nan=False
        ).encode()
        if hashlib.sha256(encoded).hexdigest() != golden:
            raise ValueError(f"Ordered {name} trace mismatch")
        cases[name] = {
            "steps": len(trace),
            "revision": trace[-1]["after"]["revision"],
            "trace_sha256": golden,
            "winners": result["winners"],
            "chromium": result["chromium"],
            "abortedStudioWrite": True,
            "report": f"{name}.json",
        }
    return cases


def replay(
    kit: Path,
    work: Path,
    revision: str,
    native: Path,
    env: dict[str, str],
    output: Path,
) -> Record:
    """Run the original experiments inside the isolated, npm-primed consumer."""
    stage(kit, work, revision)
    binary = "target/forma-default" + (".exe" if os.name == "nt" else "")
    shutil.copy2(native, work / binary)
    shutil.copyfile(HERE / "inventory-hosts.mjs", work / "inventory-hosts.mjs")
    results = {}
    for name in TRACES:
        args = (
            ["schedule.mjs", name.removeprefix("shift-")]
            if name.startswith("shift-")
            else [f"{name}.mjs"]
        )
        script = args[0]
        shutil.copyfile(HERE / script, work / script)
        raw = subprocess.check_output(
            ["node", "--experimental-vm-modules", *args],
            cwd=work,
            env=env,
            timeout=240,
        )
        (output / f"{name}.json").write_bytes(raw)
        results[name] = json.loads(raw)
    return {
        "candidate": revision,
        "results": results,
        "fixtures": FIXTURES,
        "payloads": {n: metadata(work / n) for n in (binary, *BROWSER)},
    }


def extend(report: Record, inventory: Record) -> None:
    """Keep release cells intact and expose current consumers in their own columns."""
    if inventory["candidate"] != report["candidate"]:
        raise ValueError("Inventory evidence does not match candidate")
    cases = qualify(inventory["results"])
    original = report["matrix"]
    rows = {
        key: {**row, **dict.fromkeys(HOSTS, "blocked")}
        for key, row in original["rows"].items()
    }
    rows["inventory-scheduling"].update(
        {
            "candidate-native": "verified",
            "candidate-node": "experimental",
            "candidate-studio": "verified",
        }
    )
    statuses = [v for row in rows.values() for v in row.values()]
    report["baseline_matrix"] = original
    report["matrix"] = {
        "rows": rows,
        "hosts": {**report["baseline"]["hosts"], **HOSTS},
        "verified": statuses.count("verified"),
        "declared": len(statuses),
    }
    report["inventory"] = {k: v for k, v in inventory.items() if k != "results"}
    report["inventory"]["cases"] = cases
    report["passed"]["inventory-scheduling"] = list(HOSTS)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dest", type=Path)
    package(parser.parse_args().dest)
