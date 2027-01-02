"""Compare native measured drive observations to independent #433 M0 references."""
import json
import subprocess
import sys
from pathlib import Path
from statistics import mean
from typing import Any

import protection
from reference import targets
from score import score

FIXTURE = Path(__file__).resolve().parents[2] / "crates/forma-core/tests/winch/assembly.json"


def request(steps: int, duration: int, cold: bool) -> dict[str, Any]:
    """Give the M1 assembly the five metres of headroom specified by M0."""
    doc = json.loads(FIXTURE.read_text())
    for item in doc["scene"]["instances"]:
        if item["id"] == "load":
            item["transform"]["translation_m"][1] = -5.3
    for part in doc["study"]["parts"]:
        if part["id"] == "load":
            part["travel"][1] = 5000
    doc.update(duration_ms=duration, steps_per_ms=steps,
               drive=dict(mass=20, ratio=20, resistance=.2, isothermal=cold))
    doc["scene"]["revision"] += 1
    doc["study"]["revision"] = doc["scene"]["revision"]
    return doc


def measure(binary: str, doc: dict[str, Any]) -> dict[str, Any]:
    """Execute a fresh native model and require an uninterrupted measured trace."""
    proc = subprocess.run([binary, "electromechanical"], input=json.dumps(doc),
                          text=True, stdout=subprocess.PIPE, check=True)
    result = json.loads(proc.stdout)
    rows = result["samples"]
    if result["engine"] != "4.1.0" or result["accepted_ticks"] != doc["duration_ms"] * doc["steps_per_ms"]:
        raise ValueError("engine or accepted duration mismatch")
    for ms in range(1, doc["duration_ms"] + 1):
        r = rows[str(ms)]
        if r["tick"] != ms * doc["steps_per_ms"] or r["tension_n"] <= 0:
            raise ValueError("lost tick or slack cable")
        if abs(r["work"] - r["stored"] - r["losses"]) > max(.001, .01 * abs(r["work"])):
            raise ValueError("energy imbalance")
    return rows


def verify(binary: str, steps: int, expected: dict[str, Any]) -> dict[str, Any]:
    """Score all steady samples plus the signed dynamic witnesses."""
    report = {}
    for name, changes in (("nominal", {}), ("light", {"mass": 10}), ("heavy", {"mass": 30}),
                          ("weak", {"resistance": .6}), ("fast", {"ratio": 10}), ("slow", {"ratio": 30})):
        doc = request(steps, 3000, True)
        doc["drive"].update(changes)
        rows = measure(binary, doc)
        window = [rows[str(t)] for t in range(2000, 3001, 10)]
        for row in window:
            score(row, expected[name], name)
        report[name] = {key: mean(row[key] for row in window) for key in expected[name]}
    for name, duration in (("lift", 4000), ("unplug", 1200)):
        doc = request(steps, duration, False)
        if name == "unplug":
            doc["movement"] = dict(after_ms=1000, instance="plug", translation_m=[-.48, 0, 0])
        rows = measure(binary, doc)
        score(rows, expected[name], name)
        if name == "lift" and (rows["4000"]["height"] < 1.5 or rows["4000"]["shaft_j"] <= 0):
            raise ValueError("insufficient measured lift")
        report[name] = rows
    # Rebinding identical placement must not trigger a timed power loss.
    noop = request(steps, 1100, False)
    noop["movement"] = dict(after_ms=1000, instance="plug", translation_m=[-.5, 0, 0])
    unchanged = measure(binary, noop)
    for t in ("1001", "1050", "1100"):
        for key in ("amps", "height", "source_amps"):
            if unchanged[t][key] != report["lift"][t][key]:
                raise ValueError("no-op changed motion")
    opened = request(steps, 20, False)
    ground = next(link for link in opened["study"]["links"] if link["id"] == "ground")
    del ground["wire"]
    ground["plug"] = True
    for row in measure(binary, opened).values():
        if row["source_amps"] or row["amps"] or row["work"] or row["height"] >= 0:
            raise ValueError("unpowered hoist received assistance")
    return report


if __name__ == "__main__":
    reference = targets()
    for resolution in (10, 20):
        measured = verify(sys.argv[1], resolution, reference)
        traces: dict[str, Any] = {}
        protection.jam(sys.argv[1], request(resolution, 300, True), measured, traces)
        protection.shifted_fuse(sys.argv[1], request(resolution, 300, True), traces)
        protection.feedback(sys.argv[1], request(resolution, 3000, False), traces)
        protection.temperature(sys.argv[1], measured, traces)
        protection.cycle(sys.argv[1], request(resolution, 5000, False), traces)
        score(measured, reference)
        print(resolution, measured["fuse_s"], measured["thermal_s"])
        print(resolution, measured["nominal"], measured["lift"]["4000"], measured["unplug"]["1001"])
        if len(sys.argv) > 2:
            Path(f"{sys.argv[2]}-traces-{resolution}.json").write_text(json.dumps(traces, allow_nan=False))
            Path(f"{sys.argv[2]}-{resolution}.json").write_text(json.dumps(measured, allow_nan=False))
