"""Check the full recorded V3 matrix after changing timeout release handling."""

import argparse
import gzip
import json
from pathlib import Path
from typing import Any


def read(path: Path) -> Any:
    """Read an original compressed summary or a newly produced JSON result."""
    data = path.read_bytes()
    return json.loads(gzip.decompress(data) if path.suffix == ".gz" else data)


def verify(host: str, output: Path) -> None:
    """Compare both hosts against the recorded MuJoCo 4.1.0 outcomes."""
    root = Path(__file__).resolve().parents[1] / "evidence/embodied-p5.3-v3/raw/experiments"
    # V3 used native 3.3.7 and WASM 4.1.0 (see the V3 report). Both hosts
    # now use 4.1.0. Only failure-5111 differs between the archived outcomes:
    # closure times out on 4.1.0 and lift and retention must stay unattempted.
    old = read(root / "wasm-v3/summary.json.gz")
    baseline = {case["id"]: case for case in old}
    rows = read(output / "summary.json")
    if len(baseline) != 21 or sorted(case["id"] for case in rows) != sorted(baseline):
        raise ValueError(f"{host} requires every V3 case exactly once")
    retained = 0
    for row in rows:
        name = row["id"]
        prior = baseline[name]
        if not row["passed"] or row["host"] != host or row["policy"] != prior["policy"]:
            raise ValueError(f"{host} {name} invalid replay")
        receipt = row["closure"]["receipt"] if host == "native" else row["closure"]
        status = receipt["status"]
        expected = "timed_out" if name == "reference-5112" else prior["closure_status"]
        if status != expected or status == "faulted":
            raise ValueError(f"{host} {name} expected {expected}, got {status}")
        if status == "timed_out":
            control = receipt["contact_control"]
            waited = row["post_timeout_wait"]
            idle = waited["ok"] if host == "native" else waited["status"] == "waiting_for_action"
            if not (idle and control["timeout_release"] and control["opening_controls_applied"]
                    and 1 <= control["release_accepted_steps"] <= control["release_step_limit"]):
                raise ValueError(f"{host} {name} incomplete timeout release")
            print(host, name, status, "release steps", control["release_accepted_steps"],
                  "limit", control["release_step_limit"], "idle wait accepted", idle)
        for field in ("lift_status", "lift_success", "retention_status", "retention_success"):
            if row[field] != prior[field]:
                raise ValueError(f"{host} {name} changed {field}")
        retained += row["retention_success"]
    print(f"{host} verified {len(rows)} original V3 cases, {retained} retained, zero terminal faults")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", choices=("native", "wasm"))
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    verify(args.host, args.output)
