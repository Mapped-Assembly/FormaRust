"""Compare the local advisory WASM in Node and Chromium with the native service."""
from __future__ import annotations

import argparse
import json
import os
import math
import subprocess
from copy import deepcopy
from pathlib import Path
from typing import Any, NamedTuple

from evidence import Record, difference
from run import BASELINE, ROOT, WINDOWS, inputs

SERVICE = ROOT / "target/debug" / ("forma-service.exe" if WINDOWS else "forma-service")
COMMANDS = {"planProduction": "plan-production", "evaluateEco": "eco-evaluate"}


class Case(NamedTuple):
    """One raw JSON request shared by all hosts, with an optional expected rejection."""

    name: str
    operation: str
    payload: Record
    error: str | None = None

    def request(self) -> dict[str, str]:
        """Keep u64 revisions out of the JavaScript number representation."""
        return {"name": self.name, "operation": self.operation, "input": json.dumps(self.payload)}


def cases() -> list[Case]:
    """Exercise every decision and EcoIR model, including scene and validation failures."""
    data = inputs()
    order, scene = data["order"], data["eco_scene"]
    water, tracer = data["models"]
    # The frozen v1 release inputs predate the cover experiment.
    retention = json.loads((ROOT / "fixtures/eco/retention.json").read_bytes())
    invalid_cover = deepcopy(retention)
    invalid_cover["model"]["parameters"]["covers"][0]["evaporation_transmission_fraction"] = 1.2
    stock = order["stock"]
    large = 2**53
    bound = {**water, "scene": {**water["scene"], "revision": large + 1}}
    missing = {**water, "scene": {**water["scene"], "entity_ids": ["missing"]}}
    geometry = deepcopy(water)
    geometry["model"]["parameters"]["beds"][0]["area_m2"] = 100
    units, duration = deepcopy(tracer), deepcopy(tracer)
    units["model"]["parameters"]["mass_unit"] = "g"
    duration["model"]["parameters"]["duration_days"] = 1_000_000

    def plan(name: str, error: str | None = None, **changes: Any) -> Case:
        """Vary one aspect of the bracket order at a time."""
        return Case(name, "planProduction", {**order, **changes}, error)

    def eco(name: str, document: Record, snapshot: Record | None = None,
            error: str | None = None) -> Case:
        """Use the same document and optional snapshot envelope as eco-evaluate."""
        return Case(name, "evaluateEco", {"document": document, "scene": snapshot}, error)

    conflict = "REVISION_CONFLICT at scene.revision"
    return [
        plan("proposed"),
        plan("reordered", operations=order["operations"][::-1]),
        plan("complete", stock={**stock, "bracket": 2}),
        plan("search_limit", state_limit=1),
        plan("unreachable", stock={**stock, "blank": 1}),
        plan("invalid_limit", "invalid_production_order at production", state_limit=0),
        plan("oversized_limit", "invalid_production_order at production", state_limit=2**32 + 256),
        eco("water", water, scene),
        eco("tracer", tracer),
        eco("retention", retention, scene),
        eco("retention_stale", retention, {**scene, "revision": scene["revision"] + 1}, conflict),
        eco("invalid_cover", invalid_cover, scene, "ECO_INVALID at evaporation_transmission_fraction"),
        Case("unbound", "evaluateEco", {"document": tracer}),
        eco("bad_schema", {**tracer, "schema_id": "forma.eco/99"}, error="ECO_INVALID at schema_id"),
        eco("unknown_entity", missing, scene, "ECO_INVALID at scene.entity_ids"),
        eco("missing_scene", water, error="REFERENCE at scene"),
        eco("extra_scene", tracer, scene, "ECO_INVALID at scene"),
        eco("wrong_id", water, {**scene, "id": "other"}, "ECO_INVALID at scene.id"),
        eco("stale", water, {**scene, "revision": scene["revision"] + 1}, conflict),
        eco("large_revision", bound, {**scene, "revision": large + 1}),
        eco("rounded_revision", bound, {**scene, "revision": large}, conflict),
        eco("geometry", geometry, scene, "ECO_INVALID at bed-1-1"),
        eco("units", units, error="ECO_INVALID at units"),
        eco("work_limit", duration, error="ECO_INVALID at duration_days"),
        plan("replay"),
    ]


def native(case: Case, raw: str) -> Record:
    """Read native success JSON or the core's Display diagnostic on stderr."""
    result = subprocess.run([SERVICE, COMMANDS[case.operation]], cwd=ROOT, input=raw,
                            text=True, capture_output=True, timeout=30)
    if case.error:
        label, separator, message = result.stderr.strip().partition(": ")
        if result.returncode != 1 or label != case.error or not separator or not message:
            raise ValueError(f"{case.name}: expected {case.error}, got {result.stderr!r}")
        code, path = label.split(" at ", 1)
        return {"error": {"code": code, "path": path, "message": message}}
    if result.returncode:
        raise ValueError(f"{case.name}: {result.stderr}")
    value = json.loads(result.stdout)
    if case.operation == "planProduction":
        expected = (BASELINE["advisory_result"] if case.name in ("proposed", "reordered", "replay")
                    else {"status": case.name})
        if diff := difference(expected, value):
            raise ValueError(f"{case.name}: {diff}")
    return {"result": value}


def compare(expected: Any, actual: Any, path: str = "$") -> None:
    """Allow EcoIR tolerances only for finite floating-point scenario measurements."""
    if isinstance(expected, dict) and isinstance(actual, dict) and expected.keys() == actual.keys():
        for key, value in expected.items():
            compare(value, actual[key], f"{path}.{key}")
    elif isinstance(expected, list) and isinstance(actual, list) and len(expected) == len(actual):
        for index, (left, right) in enumerate(zip(expected, actual)):
            compare(left, right, f"{path}[{index}]")
    elif path.startswith("$.result.scenarios[") and isinstance(expected, float):
        if (type(actual) not in (float, int) or not math.isfinite(actual)
                or not math.isfinite(expected) or abs(actual - expected) > 1e-9 + 1e-12 * abs(expected)):
            raise ValueError(f"{path}: expected {expected}, got {actual!r}")
    elif diff := difference(expected, actual, path):
        raise ValueError(diff)


def main() -> None:
    """Run both WASM hosts once and identify the first failing host, case and JSON path."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--retention-evidence", type=Path)
    args = parser.parse_args()
    probes = cases()
    requests = [case.request() for case in probes]
    reference = [native(case, req["input"]) for case, req in zip(probes, requests)]
    command = ["node", "--experimental-vm-modules", "scripts/portability/advisory.mjs"]
    run = subprocess.run(command, cwd=ROOT, input=json.dumps(requests), text=True,
                         stdout=subprocess.PIPE, check=True, timeout=120)
    report = json.loads(run.stdout)
    for host in ("node", "chromium"):
        for case, expected, raw in zip(probes, reference, report[host], strict=True):
            try:
                compare(expected, json.loads(raw))
            except ValueError as error:
                raise ValueError(f"{host}/{case.name}: {error}") from error
    if args.retention_evidence:
        index = next(i for i, case in enumerate(probes) if case.name == "retention")
        package = {"request": probes[index].payload, **reference[index]}
        raw = json.dumps(package, allow_nan=False, indent=2)
        verified = subprocess.run([SERVICE, "eco-verify"], cwd=ROOT, input=raw, text=True,
                                  capture_output=True, check=True, timeout=30)
        folder = args.retention_evidence
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "retention.json").write_text(raw + "\n", encoding="utf-8")
        provenance = {"revision": os.environ.get("GITHUB_SHA"), "verification": json.loads(verified.stdout),
                      "compared_hosts": ["native", "node", "offline-chromium"]}
        (folder / "provenance.json").write_text(json.dumps(provenance, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"hosts": ["native", "node", "chromium"], "bytes": report["bytes"],
                      "passed": [case.name for case in probes]}, indent=2))


if __name__ == "__main__":
    main()
