"""Compare online inspection decisions and costs on matched native change streams."""

from __future__ import annotations

import argparse
import json
import math
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

from change_policy import MODES
from embodied_p8 import Json, digest
from run_change import folder, inspect_run, measure, suite, trial
from run_exploration import ROOT, measurements

HOME = ROOT / "fixtures/risk"


def inputs() -> tuple[Json, Json]:
    """Reject changes to prices, policy, parent suite or native inputs."""
    for path, expected in json.loads((HOME / "freeze.json").read_text())["files"].items():
        if digest((ROOT / path).read_bytes()) != expected:
            raise ValueError(f"Changed input {path}")
    return suite(), json.loads((HOME / "prices.json").read_text())


def batch(root: Path, source: Path, binary: Path, jobs: int) -> None:
    """Repeat initial calibration using only audited P2.6 replies, then operate live."""
    data, prices = inputs()
    root.mkdir(parents=True, exist_ok=False)
    with ProcessPoolExecutor(max_workers=jobs) as pool:
        tasks = []
        for layout in data["layouts"]:
            first = data["streams"][0]
            seed = folder(source, layout, first, MODES[0])
            calibration = inspect_run(seed, layout, first, MODES[0], True)["history"][:3]
            for stream in data["streams"]:
                for label, price in prices.items():
                    tasks.append(
                        pool.submit(trial, root, binary, layout, stream, label, None, calibration, price)
                    )
        for task in tasks:
            task.result()


def charge(run: Json, price: Json) -> Json:
    """Bill all elapsed simulation time and classify physical losses separately."""
    seconds = run["final_state"]["observation"]["time_s"] - run["initial"]["observation"]["time_s"]
    if not math.isfinite(seconds) or seconds <= 0:
        raise ValueError("Invalid simulated time")
    inspections = sum(s["action"]["kind"] in {"calibrate", "probe"} for s in run["history"])
    failures = sum(o not in {"hit", "complete"} for o in run["outcomes"])
    scrap = int(run["outcomes"][-1] == "wrong_commit")
    charges = {
        "inspection_cost": inspections * price["inspection"],
        "delay_cost": round(seconds * price["delay_per_s"], 6),
        "failure_cost": failures * price["failure"],
        "scrap_cost": scrap * price["scrap"],
    }
    return {
        "seconds": round(seconds, 6),
        "failures": failures,
        "scrapped": scrap,
        **charges,
        "total": round(sum(charges.values()), 6),
    }


def compare(root: Path, source: Path) -> list[Json]:
    """Audit each physical trajectory once and reprice the three price-blind controls."""
    data, prices = inputs()
    rows = []
    for layout in data["layouts"]:
        seed = None
        prefixes = {}
        for stream in data["streams"]:
            for mode in (*MODES, *prices):
                cost = prices.get(mode)
                dest = folder(source if cost is None else root, layout, stream, mode)
                run = inspect_run(dest, layout, stream, mode, True, cost)
                history = run["history"]
                if seed is None:
                    seed = history[:3]
                if history[:3] != seed:
                    raise ValueError("Calibration drift")
                key = (mode, tuple(stream["jobs"]), tuple(stream["rotate"][:-1]))
                end = next(i for i, s in enumerate(history) if s.get("job") == len(stream["jobs"]) - 1)
                prefix = (history[:end], history[end]["action"])
                if prefixes.setdefault(key, prefix) != prefix:
                    raise ValueError("Last-job change leaked")
                physical = measure(run, layout, stream, "risk" if cost is not None else mode)
                for label, p in prices.items():
                    if cost is None or mode == label:
                        rows.append({"profile": label, **physical, **charge(run, p)})
    return rows


def totals(rows: list[Json]) -> list[Json]:
    """Aggregate each policy and price pair over the same physical jobs."""
    groups = {}
    for row in rows:
        key = (row["profile"], row["policy"])
        group = groups.setdefault(key, {"profile": key[0], "policy": key[1], "runs": 0})
        group["runs"] += 1
        for field in (
            "perfect",
            "probes",
            "failures",
            "scrapped",
            "seconds",
            "inspection_cost",
            "delay_cost",
            "failure_cost",
            "scrap_cost",
            "total",
            "commands",
        ):
            group[field] = round(group.get(field, 0) + row[field], 6)
    return list(groups.values())


def report(root: Path, source: Path, audit: bool) -> None:
    """Reconstruct the complete cost ledger and compare with stored receipts."""
    rows = compare(root, source)
    summary = totals(rows)
    for file, table in (("ledger.csv", rows), ("results.csv", summary)):
        path = root / file
        if audit:
            if path.read_text() != measurements(table):
                raise ValueError(f"Changed {file}")
        else:
            path.write_text(measurements(table))
    print(measurements(summary), end="")


def main() -> None:
    """Run the frozen policy against P2.6 calibration records or audit both archives."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--source", type=Path, required=True, help="P2.6 GGUF trial directory")
    parser.add_argument("--audit", action="store_true")
    parser.add_argument("--binary", type=Path, default=Path("target/release/forma-service"))
    parser.add_argument("--jobs", type=int, default=1)
    args = parser.parse_args()
    if not args.audit:
        batch(args.output, args.source, args.binary.resolve(), args.jobs)
    report(args.output, args.source, args.audit)


if __name__ == "__main__":
    main()
