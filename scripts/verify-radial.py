#!/usr/bin/env python3
"""Exercise the radial lab offline and compare Rust, WASM and same-command replay."""
import argparse
import hashlib
import json
import math
import os
import subprocess
from pathlib import Path
from typing import Any

from playwright.sync_api import sync_playwright

CASES = [(n, 360, "nominal") for n in (1, 2, 4, 8)] + [
    (8, 3600, "nominal"), (1, 360, "weak"), (1, 360, "missing"), (1, 360, "limited"),
]


def verify(row: dict[str, Any], native: dict[str, Any], folder: Path) -> None:
    """Compare endpoints, every passive slide and expected negative controls."""
    banks, mode = row["banks"], row["mode"]
    assert row["sha"] == hashlib.sha256((folder / "assembly.step").read_bytes()).hexdigest()
    assert row["solids"] == 1 + 38 * banks
    assert row["engine"] == native["engine_version"]
    assert row["audited"]["status"] == row["baseline"]["status"] == native["status"]
    assert row["ramErrorMm"] < 1e-7 and row["shaftErrorDeg"] < 1e-7
    assert row["profile"]["feedbackBytes"] > 0
    feedback = native["feedback"]
    accepted = row["audited"]["accepted"]
    for host in [row["baseline"], row["audited"]]:
        assert math.isclose(host["seconds"], feedback["time_s"], abs_tol=1e-8)
        assert host["accepted"] == accepted
        if mode != "nominal":
            fault = host["fault"]
            assert fault["code"] == native["fault_diagnostic"]["code"]
            assert math.isclose(fault["sample_time_s"], row["ticks"]/1000, abs_tol=1e-8)
            assert math.isclose(fault["sample_time_s"], native["fault_diagnostic"]["sample_time_s"], abs_tol=1e-8)
            assert not fault["feedback_valid"]
            assert not native["receipts"]
    assert math.isclose(feedback["time_s"], (row["ticks"] - int(bool(accepted))) / 1000, abs_tol=1e-8)
    assert abs((accepted or row)["deg"] - feedback["positions"]["shaft"]) < 1e-6
    cad = json.loads((folder / "cad.json").read_text())
    obs = feedback["observations"]
    assert len(row["stations"]) == 12 * banks
    for i, (station, stats) in enumerate(zip(cad["stations"], row["stations"], strict=True)):
        radius = sum(d * obs[f"body:ram_{i}:{k}_mm"] for d, k in zip(station["axis"], "xy", strict=True))
        assert abs(radius - (accepted["radii"][i] if accepted else stats["actual"])) < 1e-6
    assert row["pass"] == (mode == "nominal")
    if mode == "nominal":
        assert native["status"] == "completed" and row["loaded"] == 12 * banks
        assert row["maxPenetration"] <= 0.35
    else:
        assert native["status"] == "faulted" and accepted is not None
        assert row["ticks"] == {"missing": 2, "weak": 363, "limited": 3996}[mode]
        if mode == "weak":
            assert row["lost"] == 1 and row["stations"][0]["firstLoss"] == row["ticks"]
        if mode == "missing":
            assert row["maxPenetration"] > 0.35
        if mode == "limited":
            assert row["peakDeg"] > 361 and not row["inRange"]


def main() -> None:
    """Run in a fresh output directory. Keep full per-station traces out of Git."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--html", type=Path, default=Path("target/forma-radial.html"))
    args = parser.parse_args()
    if not __debug__:
        raise RuntimeError("Enable Python assertions")
    args.output.mkdir(parents=True, exist_ok=False)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM"))
        page = browser.new_page(offline=True)
        page.goto(args.html.resolve().as_uri() + "#bench")
        summary: dict[str, Any] = {"chromium": browser.version, "cases": []}
        for banks, rate, mode in CASES:
            folder = args.output / f"{banks}-{rate}-{mode}"
            subprocess.run(["target/release/examples/radial", folder, str(banks), str(rate), mode],
                           check=True)
            process = subprocess.run(["target/release/forma-service", "execute",
                                      folder / "machine-package.json", folder / "task.json"],
                                     capture_output=True, timeout=120)
            if process.returncode and mode == "nominal":
                process.check_returncode()
            native = json.loads(process.stdout)
            row = page.evaluate("args => window.bench(...args)", [banks, rate, mode])
            (folder / "native.json").write_bytes(process.stdout)
            (folder / "browser.json").write_text(json.dumps(row, indent=2))
            verify(row, native, folder)
            print(folder, row["audited"]["status"], "inspection", row["pass"], flush=True)
            entry = {k: v for k, v in row.items() if k not in ("stations", "loads", "gaps")}
            entry["nativeWallMs"] = native["wall_seconds"] * 1000
            entry["firstGapTick"] = row["stations"][0]["firstLoss"]
            entry["gapTicksStation0"] = row["stations"][0]["lossTicks"]
            summary["cases"].append(entry)
        browser.close()
        (args.output / "results.json").write_text(json.dumps(summary, indent=2) + "\n")


if __name__ == "__main__":
    main()
