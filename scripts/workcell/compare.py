"""Compare the independent Linux and Windows evidence for the same workcell kit."""

from __future__ import annotations

import json
import math
import sys
from pathlib import Path
from typing import Any


def compare(a: Any, b: Any, path: str) -> None:
    """Allow solver roundoff only on floating-point values, preserving order and types."""
    if isinstance(a, dict) and isinstance(b, dict) and a.keys() == b.keys():
        for key in a:
            compare(a[key], b[key], f"{path}.{key}")
    elif isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        for i, (x, y) in enumerate(zip(a, b, strict=True)):
            compare(x, y, f"{path}[{i}]")
    elif isinstance(a, float) and isinstance(b, float):
        if not math.isclose(a, b, abs_tol=1e-8, rel_tol=1e-9):
            raise ValueError(f"{path} differs: {a} vs {b}")
    elif type(a) is not type(b) or a != b:
        raise ValueError(f"Mismatch at {path}")


def logical(report: dict[str, Any], system: str) -> dict[str, Any]:
    """Separate host-specific binaries, archive hashes and browser builds from results."""
    if report["artifacts"]["native"]["system"] != system:
        raise ValueError(f"Expected {system} execution")
    checkpoint = report["checkpoint"].copy()
    del checkpoint["chromium"]
    # The broken-file picker fires during motion, not on a scheduled tick.
    # live_checkpoint verifies that the saved tick equals the observed frozen
    # boundary and requires byte-identical native/Studio continuation from it.
    interruption = checkpoint.pop("program_tick")
    if not (
        checkpoint["completed"] < interruption < checkpoint["final_tick"]
        and checkpoint["byte_identical"] is True
    ):
        raise ValueError(f"Invalid {system} program interruption at {interruption}")
    print(f"{system} in-flight file-picker interruption at tick {interruption}")
    cad = []
    for trial in report["cad"]["trials"]:
        for stage in ("baseline", "rebound"):
            for host in ("native", "browser"):
                observation = trial[stage][host]
                cad.append(
                    [
                        trial["selected"],
                        trial["peer"],
                        trial["before_mm"],
                        trial["after_mm"],
                        observation["receipt"],
                        observation["measured"],
                        observation["body_motion"],
                        observation["time"],
                    ]
                )
    arms = {}
    for name, arm in report["spacers"]["arms"].items():
        batch = arm["batch"]
        arms[name] = [
            arm["requests"],
            arm["ticks"],
            arm["products"],
            arm["native_conforming"],
            arm["handoff_conforming"],
            batch["stock"],
            batch["consumed"],
            batch["rejected_repull"],
        ]
    return {
        "kit": report["artifacts"]["common"],
        "cad": cad,
        "checkpoint": checkpoint,
        "sessions": report["sessions"]["results"],
        "spacers": arms,
        "fixture": report["fixture_lf_sha256"],
    }


def main() -> None:
    """Require two independently successful executions on different operating systems."""
    linux, windows = [json.loads(Path(name).read_bytes()) for name in sys.argv[1:]]
    compare(logical(linux, "Linux"), logical(windows, "Windows"), "workcell")
    print("Linux and Windows workcell results agree")


if __name__ == "__main__":
    main()
