"""Check a paired verify-blends trace against native STEP files and summarize each round."""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
from pathlib import Path
from statistics import median
from typing import Any

Row = dict[str, Any]


def rss_mib(sample: Row, kind: str) -> float | None:
    """Sum resident memory only when all processes of this type report RSS."""
    values = [p.get("VmRSS") for p in sample["processes"] if p["type"] == kind]
    return sum(values) / 1024 if values and None not in values else None


def metrics(points: list[Row]) -> Row:
    """Use case completion points only, without interpreting growth as a leak."""
    renderer = [rss_mib(row, "renderer") for row in points]
    gpu = [rss_mib(row, "GPU") for row in points]
    wasm = [sum(p["app"]["wasmBytes"]) if p["app"]["wasmBytes"] else None for p in points]
    first = points[0]
    return dict(
        mode=first["mode"], round=first["round"], cases=len(points),
        renderer_median_mib=None if None in renderer else round(median(renderer), 2),
        renderer_max_mib=None if None in renderer else round(max(renderer), 2),
        renderer_end_mib=renderer[-1], gpu_max_mib=None if None in gpu else round(max(gpu), 2),
        v8_max_bytes=max(p["heap"]["usedSize"] for p in points),
        wasm_max_bytes=None if None in wasm else max(wasm),
        nodes_end=points[-1]["dom"]["nodes"], listeners_end=points[-1]["dom"]["jsEventListeners"],
        buffers_end=points[-1]["app"]["buffersCreated"] - points[-1]["app"]["buffersDeleted"],
    )


def summarize(path: Path, native: Path) -> list[Row]:
    """Reject failed, mismatched or incomplete pairs, including truncated final traces."""
    arms: dict[str, list[Row]] = {"persistent": [], "fresh": []}
    with path.open(encoding="utf-8") as source:
        for line in source:
            row = json.loads(line)
            if row["event"] in {"page_crash", "target_crash", "error", "failed", "arm_failed"}:
                raise ValueError(f"Failure in {path}: {row}")
            if row["event"] == "sample" and row["app"]["contextLosses"]:
                raise ValueError(f"WebGL context loss at {row['mode']} index {row['index']}")
            if row["event"] != "phase":
                arms[row["mode"]].append(row)
    results: list[Row] = []
    reference = None
    for mode, rows in arms.items():
        if (not rows or rows[0]["event"] != "start" or rows[-1]["event"] != "finished"
                or sum(r["event"] == "start" for r in rows) != 1):
            raise ValueError(f"Missing or incomplete {mode} arm")
        start = rows[0]
        cases, rounds = start["cases"], start["rounds"]
        if not cases or rounds < 1:
            raise ValueError("Empty schedule")
        plan = [(i, i // len(cases) + 1, name) for i, name in enumerate(cases * rounds)]
        verified = [r for r in rows if r["event"] == "verified"]
        points = [r for r in rows if r["event"] == "sample" and r["phase"] == "complete"]
        targets = [r["target"] for r in rows if r["event"] == "page_open"]
        if len(set(targets)) != len(targets) or len(targets) != (1 if mode == "persistent" else len(plan)):
            raise ValueError(f"Unexpected page reuse in {mode}")
        if rows[-1]["verified"] != len(plan) or sum(r["event"] == "finished" for r in rows) != 1:
            raise ValueError(f"Inconsistent {mode} completion")
        for records in (verified, points):
            if [(r["index"], r["round"], r["case"]) for r in records] != plan:
                raise ValueError(f"Sequence differs in {mode}")
            if [r["target"] for r in records] != (targets * len(plan) if mode == "persistent" else targets):
                raise ValueError(f"Unexpected target in {mode}")
        for phase in ("loaded", "edited"):
            samples = [(r["index"], r["round"], r["case"]) for r in rows
                       if r["event"] == "sample" and r["phase"] == phase]
            expected = [] if phase == "edited" and start["load_only"] else plan
            if samples != expected:
                raise ValueError(f"Incomplete {phase} samples in {mode}")
        hashes: dict[str, str] = {}
        for row in verified:
            name = row["case"]
            if Path(name).name != name or not name:
                raise ValueError("Invalid fixture name")
            if name not in hashes:
                hashes[name] = sha256((native / f"{name}.step").read_bytes()).hexdigest()
            if not (row["reopened"] and row["native_step_bytes_match"] and
                    row["step_sha256"] == hashes[name]):
                raise ValueError(f"STEP mismatch at {mode} index {row['index']}")
        pair = (start["html_sha256"], start["chromium"], start["load_only"], plan,
                [(r["edge_ref"], r["fillets"]) for r in verified])
        if reference is not None and pair != reference:
            raise ValueError("The two workloads or their bindings differ")
        reference = pair
        for offset in range(0, len(plan), len(cases)):
            results.append(metrics(points[offset:offset + len(cases)]))
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("native", type=Path)
    args = parser.parse_args()
    print(json.dumps(summarize(args.log, args.native), indent=2))
