"""Operational wrapper around the unchanged P8 runner; no agent policy changes.

Freeze inputs before inference and deliver one FIFO notification per completed
trial. The caller supplies credentials through the environment.
"""
from __future__ import annotations

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys

from embodied_p8 import FAMILIES, prepare, save


def hashes(root: Path) -> dict[str, str]:
    return {
        str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
        for p in sorted(root.rglob("*")) if p.is_file()
    }


def main() -> None:
    binary, agent, output, fifo = map(Path, sys.argv[1:5])
    output.mkdir(parents=True, exist_ok=True)
    frozen = output / "frozen"
    frozen.mkdir(exist_ok=False)
    for seed in (8201, 8202):
        for family in (*FAMILIES, "team_stack"):
            prepare(frozen / f"{seed}-{family}", seed, family)
    manifest = {
        "commit": subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
        "model": "gpt-5.5", "mujoco": "3.3.7",
        "rustc": subprocess.check_output(["rustc", "+1.95.0", "--version"], text=True).strip(),
        "allocation_per_case_usd": 2,
        "nominal_total_usd": 20,
        "approval": "User approved $2 per trial plus explained request-boundary overshoot.",
        "fixture_files": hashes(frozen),
        "binaries": {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in (binary, agent)},
        "sources": {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in [
            Path("scripts/run-embodied-p8.py"), Path("scripts/embodied_p8.py"),
            Path("scripts/p8_baseline.py"), Path("spikes/goose/src/bin/live_reasoning.rs"),
            Path("Cargo.lock"), Path("spikes/goose/Cargo.lock"),
        ]},
        "command": ["scripts/run-embodied-p8.py", str(binary), str(output / "holdout"),
                    "--split", "holdout", "--agent", str(agent), "--usd-per-case", "2"],
    }
    save(output / "freeze.json", manifest)
    spec = importlib.util.spec_from_file_location("p8_runner", Path(__file__).with_name("run-embodied-p8.py"))
    assert spec and spec.loader
    runner = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(runner)
    original_live, original_save = runner.live, runner.save
    sent: set[tuple[int, str]] = set()

    def live(args, path, rubric):
        expected = hashes(frozen / path.name)
        actual = {k: v for k, v in hashes(path).items() if k in expected}
        if actual != expected:
            raise RuntimeError("Frozen input mismatch before paid inference")
        return original_live(args, path, rubric)

    def saved(path, data):
        original_save(path, data)
        if path.name != "summary.json":
            return
        for row in data["rows"]:
            key = (row["seed"], row["family"])
            if row["mode"] != "goose" or row["status"] == "pending" or key in sent:
                continue
            sent.add(key)
            # Blocking event delivery, not polling. Opening the FIFO acknowledges
            # this row and lets the canonical runner proceed to the next case.
            with fifo.open("w") as stream:
                stream.write(json.dumps(row) + "\n")
            if row["status"] == "error":
                raise RuntimeError("Systemic runner error; preserve evidence and inspect before continuing")

    runner.live, runner.save = live, saved
    os.environ["FORMA_REASONING_MODEL"] = "gpt-5.5"
    sys.argv = manifest["command"]
    runner.main()


if __name__ == "__main__":
    main()
