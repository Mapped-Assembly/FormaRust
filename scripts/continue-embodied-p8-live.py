"""Continue only pending P8 rows after a host-side metrics failure.

Uses the original runner's live/reference/replay functions and frozen inputs.
Never retries an attempted row or changes agent/runtime behavior.
"""
from __future__ import annotations

import gzip
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import sys
import time
from types import SimpleNamespace

from embodied_p8 import EVAL, save, score


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def main():
    binary, agent, root, fifo = map(Path, sys.argv[1:5])
    freeze = json.loads((root / "freeze.json").read_text())
    for name, expected in {**freeze["sources"], **freeze["binaries"]}.items():
        assert sha(Path(name).read_bytes()) == expected, name
    for name, expected in freeze["fixture_files"].items():
        assert sha((root / "frozen" / name).read_bytes()) == expected, name
    output = root / "holdout"
    summary_path = output / "summary.json"
    snapshot = root / "interrupted-summary.json"
    if not snapshot.exists():
        snapshot.write_bytes(summary_path.read_bytes())
    summary = json.loads(summary_path.read_text())
    spec = importlib.util.spec_from_file_location("p8_runner", Path(__file__).with_name("run-embodied-p8.py"))
    assert spec and spec.loader
    runner = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(runner)
    args = SimpleNamespace(binary=binary, agent=agent, usd_per_case=2)
    assert os.environ.get("OPENAI_API_KEY")
    os.environ["FORMA_REASONING_MODEL"] = "gpt-5.5"
    save(root / "continuation.json", {
        "reason": "Canonical runner dereferenced null final_state after a replayed physical guard fault.",
        "policy": "Only pending rows; same frozen binaries, sources, inputs and allocation.",
        "pending_live_cases": [f"{r['seed']}-{r['family']}" for r in summary["rows"]
                               if r["mode"] == "goose" and r["status"] == "pending"],
        "script_sha256": sha(Path(__file__).read_bytes()),
    })
    for row in summary["rows"]:
        if row["status"] != "pending":
            continue
        started = time.monotonic()
        folder = output / f"{row['seed']}-{row['family']}"
        scripted = row["mode"] == "reference"
        if scripted:
            rubric = runner.prepare(folder, row["seed"], row["family"])
        else:
            assert not (folder / "goose.stdout").exists(), "Attempted row cannot be retried"
            rubric = json.loads((folder / "rubric.json").read_text())
        for name, expected in freeze["fixture_files"].items():
            if name.startswith(folder.name + "/"):
                assert sha((output / name).read_bytes()) == expected, name
        row["configuration_sha256"] = rubric["configuration_sha256"]
        # Persist an attempted marker before dispatch; a process interruption
        # must never make a paid case look pending and rerunnable.
        row["status"] = "running"
        save(summary_path, summary)
        fixture = folder / "fixture"
        try:
            session = runner.reference(binary, fixture, rubric) if scripted else runner.live(args, folder, rubric)
            raw = json.dumps(session, allow_nan=False).encode()
            (folder / (row["mode"] + ".json.gz")).write_bytes(gzip.compress(raw, compresslevel=1, mtime=0))
            row["session_sha256"] = sha(raw)
            row["replay"] = runner.REPLAY(binary, fixture, session)
            row["evaluation"] = score(session, rubric)
            final = session.get("final_state")
            row["simulated_s"] = final["observation"]["time_s"] if final else None
            row["last_recorded_simulated_s"] = EVAL["samples"](session)[-1]["time_s"]
            row["final_state_available"] = final is not None
            row["inference_budget"] = session["trace"].get("inference_budget")
            if scripted:
                runner.check_negatives(session, rubric)
            row.update(status="scored", passed=row["replay"]["passed"] and row["evaluation"]["passed"])
        except Exception as exc:
            row.update(status="error", error=str(exc))
        row["elapsed_s"] = time.monotonic() - started
        save(summary_path, summary)
        print(folder.name, row["mode"], row["passed"], row.get("error", ""), flush=True)
        if not scripted:
            with fifo.open("w") as stream:
                stream.write(json.dumps(row) + "\n")
        if row["status"] == "error" or (scripted and not row["passed"]):
            raise RuntimeError("Unexpected runner error; preserved attempt and stopped")
    summary["results"] = {
        mode: {"successes": sum(r["passed"] for r in summary["rows"] if r["mode"] == mode), "trials": 10}
        for mode in ("reference", "goose")
    }
    save(summary_path, summary)


if __name__ == "__main__":
    main()
