"""Reconcile the native #124 measurements with each paired trial and its inputs."""

from __future__ import annotations

import hashlib
import json
import math
import os
import subprocess
from pathlib import Path
from typing import Any
from xml.etree import ElementTree as ET


def check_pair(control: Path, src: Path, trial: str, lane: int) -> None:
    """Allow only the declared physical intervention and its derived hashes."""
    for name, field in (
        ("configuration", "artifacts"),
        ("machine-package", "adapter"),
        ("task", "configuration_sha256"),
    ):
        expected = json.loads((control / f"{name}.json").read_bytes())
        actual = json.loads((src / f"{name}.json").read_bytes())
        if field == "artifacts":
            expected[field][0]["sha256"] = actual[field][0]["sha256"]
        elif field == "adapter":
            expected[field]["configuration_sha256"] = actual[field][
                "configuration_sha256"
            ]
        else:
            expected[field] = actual[field]
        assert expected == actual, (trial, lane, name)

    model = ET.parse(control / "model.xml")
    if trial != "open":
        missed = trial == "miss"
        body = "pusher" if missed else "barrier"
        node = model.find(f"worldbody/body[@name='{body}{lane}']")
        assert node is not None
        xyz = node.attrib["pos"].split()
        xyz[2 if missed else 0] = ".06" if missed else ".085"
        node.set("pos", " ".join(xyz))
        if trial == "jam":
            motor = model.find(f"actuator/position[@name='clear{lane}']")
            assert motor is not None
            motor.set("forcerange", "-.001 .001")
    assert ET.tostring(model.getroot()) == (src / "model.xml").read_bytes()


def validate(cost: dict[str, Any], raw: bytes) -> None:
    """Reject swapped reports, missing work, inconsistent clocks and bogus totals."""
    report = json.loads(raw)
    assert cost["schema"] == "forma.execution-benchmark.v1"
    assert cost["report_sha256"] == hashlib.sha256(raw).hexdigest()
    assert cost["host"] == report["host"] == "native-rust"
    assert cost["engine_version"] == report["engine_version"] == "4.1.0"
    assert cost["status"] == report["status"]
    assert cost["timestep_s"] == 0.002 and cost["render_s"] == 0
    assert cost["simulated_s"] == report["feedback"]["time_s"]
    assert cost["iterations_truncated"] is False
    for key in ("steps", "mj_step_iterations", "mj_forward_iterations"):
        assert type(cost[key]) is int and cost[key] > 0
    assert abs(cost["steps"] * cost["timestep_s"] - cost["simulated_s"]) < 1e-9
    assert 0 < cost["simulated_s"] <= 7.01
    assert 0 < cost["solver_s"] <= cost["wall_s"] <= report["wall_seconds"] < math.inf
    assert cost["mj_step_s"] > 0 and cost["mj_forward_s"] > 0
    assert abs(cost["mj_step_s"] + cost["mj_forward_s"] - cost["solver_s"]) < 1e-9


def record(folder: Path, raw: bytes, cancel_ms: int | None) -> dict[str, Any]:
    """Join timing and outcomes for inspection without scoring deliveries here."""
    cost = json.loads((folder / "benchmark.json").read_bytes())
    validate(cost, raw)
    report = json.loads(raw)
    counts = report["transfer_evidence"]
    if folder.name == "open-1":
        for key, value in (
            ("report_sha256", "0" * 64),
            ("steps", cost["steps"] + 1),
            ("render_s", 1),
            ("solver_s", cost["wall_s"] + 1),
            ("mj_forward_s", 0),
            ("mj_step_iterations", 0),
            ("iterations_truncated", True),
        ):
            try:
                validate({**cost, key: value}, raw)
            except AssertionError:
                continue
            raise AssertionError(f"Accepted invalid {key}")
    return {
        "trial": folder.name,
        "cancel_after_ms": cancel_ms,
        "run_sha256": report["factory"]["run_sha256"],
        **{key: counts[key] for key in ("verified", "failed", "unresolved", "virtual")},
        **cost,
    }


def publish(out: Path, service: Path, rows: list[dict[str, Any]]) -> None:
    """Archive runtime identity and distinct physics, measurement and wall clocks."""
    assert len(rows) == 9 and sum(row["verified"] for row in rows) == 84
    # Lane selection cannot change the clock or credit an extra shipment.
    by_trial = {row["trial"]: row for row in rows}
    for intervention in ("clear", "jam", "miss", "cancel"):
        a, b = (by_trial[f"{intervention}-{i}"] for i in (2, 9))
        for key in ("steps", "verified", "failed", "unresolved", "virtual"):
            assert a[key] == b[key], (intervention, key)
    revision = (
        os.environ.get("GITHUB_SHA")
        or subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=Path(__file__).parent, text=True
        ).strip()
    )
    with service.open("rb") as file:
        binary = hashlib.file_digest(file, "sha256").hexdigest()
    summary = {"revision": revision, "service_sha256": binary, "trials": rows}
    (out / "benchmarks.json").write_text(json.dumps(summary, indent=2) + "\n")
    lines = [
        "### Ten-carton line · headless native MuJoCo",
        "",
        "| Trial | Verified | Failed | Unresolved | Virtual dispatches | Steps | Sim s | Wall s | Solver s | Iterations (step + refresh) |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for row in rows:
        lines.append(
            "| {trial} | {verified} | {failed} | {unresolved} | {virtual} | {steps} | "
            "{simulated_s:.3f} | {wall_s:.6f} | {solver_s:.6f} | "
            "{mj_step_iterations} + {mj_forward_iterations} |".format(**row)
        )
    lines.extend(["", "Solver time is part of wall time. Rendering is disabled.", ""])
    table = "\n".join(lines)
    (out / "benchmarks.md").write_text(table)
    print(table)
