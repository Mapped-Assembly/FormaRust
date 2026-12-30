"""Verify the six-panel torso installation orders for both pilots before bundling offline."""
from argparse import ArgumentParser
from hashlib import sha256
from itertools import groupby
import json
from math import isfinite
from pathlib import Path
from typing import Any

from mesh_index import indexed

HERE = Path(__file__).resolve().parent
UNITS = ("collar", "spine", "chest")
PANELS = {f"{unit}-{side}" for unit in UNITS for side in ("front", "rear")}
BODY = {"unit00", "liner", *(f"unit{i:02}" for i in range(4, 18))}


def verify_guard(proof: dict[str, Any], panel: str, stationary: set[str]) -> None:
    """Require both moving surfaces against exactly the stationary bodies in this stroke."""
    pairs = {f"{moving}_{fixed}" for moving in ("panel", "obstacle") for fixed in BODY | stationary}
    if not proof or set(proof["work"]) != pairs or set(proof["gap_lower_mm"]) != pairs:
        raise ValueError(f"Incomplete guard coverage for {panel}")
    gaps = [proof["panel_obstacle_mm"], *proof["gap_lower_mm"].values()]
    if not all(isfinite(gap) and gap > 2 for gap in gaps):
        raise ValueError(f"Insufficient clearance for {panel}")


def verify_install(install: dict[str, Any], frames: list[dict[str, Any]],
                   receipt: list[str] | None, stationary: set[str]) -> None:
    """Match each accepted move, the blocked retry and the pair's single lock."""
    panel = install["panel"]
    stages = [frame["stage"] for frame in frames]
    if receipt is None:
        expected = ["Ready", "Approach", "Resume", "Seated"]
        decisions = ["verified", "verified"]
    else:
        withdrawals = stages.count("Withdraw")
        if not withdrawals:
            raise ValueError(f"Missing withdrawal for {panel}")
        expected = ["Ready", "Approach", "Approach", "Approach", "Blocked",
                    *(["Withdraw"] * withdrawals), "Resume", "Seated", "Locked"]
        decisions = ["verified"] * 3 + ["blocked", "blocked"] + ["verified"] * (withdrawals + 1)
    moves = [request["motion"] for request in install["requests"]]
    if (stages != expected or install["receipt"] != receipt
            or (install["locked"] is None) != (receipt is None)
            or [m["sweep"]["decision"] for m in moves] != decisions):
        raise ValueError(f"Invalid sequence or lock for {panel}")
    if receipt is not None:
        blocked, hold = moves[3:5]
        held = frames[4]["offsets"]
        if (not 0 < blocked["accepted_fraction"] < 1
                or not blocked["recheck"]["path_verified"] or hold["accepted_fraction"] != 0
                or install["requests"][4]["held_at"] != held[panel]
                or any(f["offsets"] != held for f in frames[5:-3])
                or frames[4]["obstacle"] == frames[-4]["obstacle"]):
            raise ValueError(f"Missing hold or recovery evidence for {panel}")
    verify_guard(install["initial"], panel, stationary)
    revision = frames[0]["revision"]
    for request in install["requests"]:
        motion = request["motion"]
        if motion["accepted_fraction"]:
            verify_guard(request["check"], panel, stationary)
            revision += 1
        if motion["resulting_revision"] != revision:
            raise ValueError(f"Stale motion evidence for {panel}")
    if receipt is not None:
        # The mounted mate has become part of the moving, joined unit.
        verify_guard(install["locked"], panel, stationary - {receipt[0]})


def verify_run(run: dict[str, Any], trial: dict[str, Any], pilot: int, first: str) -> None:
    """Reject stale playback, unrecorded moves or handoffs before contact."""
    second = "rear" if first == "front" else "front"
    frames = run["frames"]
    if (trial["pilot"] != pilot or trial["first"] != first or run["first"] != first
            or trial["frames"] != frames or set(run["grips"]) != PANELS
            or set(trial["initial"]) != PANELS
            or len(run["obstacle"]) != 12 * 9):
        raise ValueError(f"Recording mismatch for pilot {pilot}, {first} first")
    previous = frames[0]
    if previous["revision"] != 1 or not all(any(v) for v in previous["offsets"].values()):
        raise ValueError("Expected six staged panels before the first stroke")
    locks: list[str] = []
    panels = [f"{unit}-{side}" for unit in UNITS for side in (first, second)]
    staged = {f"P{pilot:02}-{name}" for name in panels}
    present = staged.copy()
    groups = groupby(frames, key=lambda f: f["panel"])
    for panel, install, (key, group) in zip(panels, trial["installs"], groups, strict=True):
        if key != panel or install["panel"] != panel or len(run["grips"][panel]) != 3:
            raise ValueError(f"Wrong panel or grip for {panel}")
        active = f"P{pilot:02}-{panel}"
        verify_guard(trial["initial"][panel], panel, staged - {active})
        unit, side = panel.split("-")
        receipt = None if side == first else [f"P{pilot:02}-{unit}-{s}" for s in (first, second)]
        steps = list(group)
        verify_install(install, steps, receipt, present - {active})
        if receipt is not None:
            present.difference_update(receipt)
            present.add(f"P{pilot:02}-{unit}")
        for frame in steps:
            stage = frame["stage"]
            if stage == "Locked":
                locks.append(unit)
            offsets = frame["offsets"]
            ready = stage == "Ready"
            at_mount = stage in ("Resume", "Seated", "Locked")
            if (set(offsets) != PANELS or frame["locks"] != locks
                    or frame["revision"] != previous["revision"] + (0 if ready else 1)
                    or frame["holder"] != ("mount" if stage in ("Seated", "Locked") else "carrier")
                    or not frame["gap_mm"] > 2
                    or (offsets[panel] == [0, 0, 0]) != at_mount
                    or any(offsets[p] != previous["offsets"][p] for p in PANELS if p != panel or ready)
                    or (ready and previous["obstacle"] != frame["obstacle"])):
                raise ValueError(f"Invalid support, position or clearance at {panel} {stage}")
            previous = frame


def build(directory: Path, output: Path) -> None:
    """Index exact native positions, then embed geometry and the software renderer."""
    raw = (directory / "assembly-replay.json").read_bytes()
    trace = json.loads((directory / "assembly-trace.json").read_bytes())
    data = json.loads(raw)
    if (trace["replay_sha256"] != sha256(raw).hexdigest()
            or trace["required_gap_mm"] != 2 or len(data["pilots"]) != 2
            or len(trace["trials"]) != 4):
        raise ValueError("Missing or mismatched installation evidence")
    for p, pilot in enumerate(data["pilots"]):
        for i, (run, first) in enumerate(zip(pilot["runs"], ["front", "rear"], strict=True)):
            verify_run(run, trace["trials"][2*p+i], p+1, first)
        if (set(pilot["panels"]) != PANELS or not all(pilot["panels"].values())
                or len(pilot["armor"]) != 17
                or [i for i, mesh in enumerate(pilot["armor"]) if not mesh] != [1, 2, 3]
                or not pilot["skin"] or not pilot["liner"]):
            raise ValueError(f"Missing or duplicated geometry for pilot {p+1}")
        pilot["panels"] = {key: indexed(mesh) for key, mesh in pilot["panels"].items()}
        pilot["armor"] = [indexed(group) for group in pilot["armor"]]
        for key in ("skin", "liner"):
            pilot[key] = indexed(pilot[key])
    page = (HERE / "assembly.html").read_text(encoding="utf-8")
    script = (HERE / "assembly.js").read_text(encoding="utf-8")
    script = (HERE / "raster.js").read_text(encoding="utf-8") + script
    payload = json.dumps(data, separators=(",", ":"), allow_nan=False).replace("<", r"\u003c")
    result = page.replace("__ASSEMBLY_JS__", script).replace("__ASSEMBLY_JSON__", payload)
    output.write_text(result, encoding="utf-8")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.directory, args.output)
