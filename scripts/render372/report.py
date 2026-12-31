"""Check fixed-step parity before scoring frame delivery. No wall-time CI gates."""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
from statistics import median
from typing import Any

Run = dict[str, Any]


def p95(values: list[float]) -> float:
    """Nearest-rank tail, retaining stalls."""
    return sorted(values)[math.ceil(.95 * len(values)) - 1]


def score(group: list[Run]) -> Run:
    """Pool intervals within runs. Charge idle callbacks but never count idle images."""
    elapsed = ticks = 0
    draws, intervals = [], []
    for run in group:
        gap = 0
        for row in run["rows"]:
            elapsed += row[0]
            ticks += row[1]
            gap += row[0]
            if row[4]:
                draws.append(row)
                intervals.append(gap)
                gap = 0
        intervals[-1] += gap
    return {
        "fps": 1000 * len(draws) / elapsed,
        "ticks_s": 1000 * ticks / elapsed,
        "frame_p50": median(intervals),
        "frame_p95": p95(intervals),
        "physics_p50": median(r[2] for r in draws),
        "draw_p50": median(r[3] for r in draws),
        "calls_p50": median(r[4] + r[7] for r in draws),
        "submitted_p50": median(r[6] for r in draws),
        "submit_p50": median(r[8] for r in draws) if draws[0][8] is not None else None,
    }


def verify(data: Run, n: int) -> list[int]:
    """Keep the original 48-pixel, single-code-value bound even on tiny silhouettes."""
    runs = data["runs"]
    assert data["setup"]["allocated"] == n
    for run in runs:
        assert sum(x[0] for x in run["rows"]) >= 5000
        assert all(0 <= x[6] <= n and 0 <= x[11] <= x[10] <= n for x in run["rows"])
        assert any(x[9] and x[10] and x[6] for x in run["rows"])
    if "trace" not in data:
        assert len(runs) >= 3
        return []
    assert [r["version"] for r in runs] == ["before", "after", "after", "before"]
    counts = data["trace"]["counts"]
    assert len(counts) == 91 and counts[1][4] == 5*n*(n-1)
    assert counts[-1][1] == 6 and counts[-1][-1] == n*90
    failed = set()
    for run in runs:
        assert len(run["checks"]) == 7 and run["checks"][-1]["hit"] == "unit-0"
        for i, check in enumerate(run["checks"]):
            if check["pixels"] > 48 or check["maxDelta"] > 1:
                failed.add(15*i)
            if run["version"] == "after":
                assert check["draws"] == dict(color=1, shadow=1, submitted=n, triangles=n*24)
    return sorted(failed)


def summarize(data: Run) -> Run:
    """Require every run, visual parity and simulation throughput to qualify."""
    n = int(data["key"].split("-")[0])
    runs = data["runs"]
    if not runs:
        assert n == 256 and "allocate memory" in data["setup"]["error"]
        return data["setup"]
    failed = verify(data, n)
    report: Run = {"failed_image_ticks": failed}
    for version in (["before", "after"] if "trace" in data else ["full"]):
        group = [r for r in runs if r.get("version", "full") == version]
        samples = [score([r]) for r in group]
        passed = [hz for hz in (30, 60) if not failed and all(
            s["fps"] >= hz and s["ticks_s"] >= 44.5 and s["frame_p95"] <= 1000/hz
            for s in samples)]
        report[version] = dict(pooled=score(group), runs=samples, sustained=passed)
    return report


def main() -> None:
    """Write all diagnostics, including rejected cases, before optional strict exit."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()
    results = {}
    failed = False
    for prefix in ("full", "pair"):
        for key in ("16-default", "32-default", "64-default", "128-default",
                    "256-default", "256-small"):
            name = f"{prefix}-{key}"
            result = summarize(json.loads((args.folder/f"{name}.json").read_bytes()))
            results[name] = result
            if result.get("failed_image_ticks"):
                print(name, "FAIL image parity at", result["failed_image_ticks"])
                failed = True
            if "error" in result:
                print(name, result["error"])
            for version, part in result.items():
                if isinstance(part, dict):
                    print(key, version, *(round(x, 2) if x is not None else "-" for x in
                          part["pooled"].values()), part["sustained"])
    (args.folder/"summary.json").write_text(json.dumps(results, indent=2)+"\n")
    if args.strict and failed:
        raise SystemExit("Image parity failed")


if __name__ == "__main__":
    main()
