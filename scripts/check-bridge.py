"""Re-score bridge contacts independently and challenge the proof with defective evidence."""

from __future__ import annotations

import argparse
import gzip
import itertools
import json
from copy import deepcopy
from pathlib import Path

from bridge_tooling import assess
from embodied_p8 import Json, digest


def reject(samples: list[Json], job: Json, goal: list[float]) -> None:
    """Require the loaded test to reject incomplete or inconsistent measurements."""
    try:
        assess(samples, job, goal, True)
    except ValueError:
        return
    raise ValueError("Accepted defective proof evidence")


def check(root: Path, run: Path) -> None:
    """Extract measured dwells from the pinned trace without reading planner decisions."""
    record = json.loads((run / "batch.json").read_text())
    raw = gzip.decompress((run / "production.json.gz").read_bytes())
    order = (root / "assembled/order.json").read_bytes()
    verification = (root / "verification.json").read_bytes()
    if (
        digest(raw) != record["trace_sha256"]
        or digest(verification) != record["verification_sha256"]
        or digest(order) != json.loads(verification)["assembled"]["order_sha256"]
    ):
        raise ValueError("Unmatched input or trace")
    job = json.loads(order)
    trace = json.loads(raw)
    dwells = []
    for before, entry in itertools.pairwise(trace):
        if entry["command"]["op"] == "wait":
            dwells.append([before["result"]["observation"], *entry["result"]["recorded_observations"]])
    if len(dwells) != 5:
        raise ValueError("Missing stage")
    goal = record["tooling"]["target"]
    for phase, samples in zip(("seated", "loaded", "released"), dwells[-3:], strict=True):
        if assess(samples, job, goal, phase == "loaded") != record["tooling"][phase]:
            raise ValueError("Proof measurements differ")
    loaded = dwells[-2]
    reject(loaded[:2] + loaded[3:], job, goal)
    reject(dwells[-1], job, goal)
    for name in job["batch"]["stock"]:
        altered = deepcopy(loaded)
        sample = altered[len(loaded) // 2]
        pair = sorted(["bridge_" + name, name + "_face"])
        sample["contact_pair_force_n"][sample["contact_pairs"].index(pair)] = 0.0
        reject(altered, job, goal)
    print("Three dwells verified. Missing data, missing weight and either lost support rejected.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("verification", type=Path)
    parser.add_argument("run", type=Path)
    args = parser.parse_args()
    check(args.verification, args.run)
