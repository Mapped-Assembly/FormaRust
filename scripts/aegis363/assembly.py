"""Verify the 34-panel suit installation orders for both pilots before bundling offline."""
from argparse import ArgumentParser
from hashlib import sha256
from itertools import groupby
import json
from math import isclose, isfinite
from pathlib import Path
from typing import Any

from cover import LAYER, face_counts, validate_layer
from mesh_index import indexed
from sweep_evidence import verify_work

HERE = Path(__file__).resolve().parent
UNITS = (
    "boot-pos", "boot-neg", "shin-pos", "shin-neg", "thigh-pos", "thigh-neg", "pelvis",
    "glove-pos", "glove-neg", "forearm-pos", "forearm-neg", "shoulder-pos", "shoulder-neg",
    "helmet", "collar", "spine", "chest",
)
PANELS = {f"{unit}-{side}" for unit in UNITS for side in ("front", "rear")}


def verify_guard(proof: dict[str, Any], panel: str, faces: int,
                 stationary: dict[str, int]) -> None:
    """Match both moving surfaces to each stationary mesh, including the full skin."""
    moving = {"panel": faces, "obstacle": 12}
    products = {f"{name}_{fixed}": count * size for name, count in moving.items()
                for fixed, size in stationary.items()}
    if not proof or proof["gap_lower_mm"].keys() != products.keys():
        raise ValueError(f"Incomplete guard coverage for {panel}")
    verify_work(proof["work"], products, panel, substeps=proof["substeps"])
    gaps = [proof["panel_obstacle_mm"], *proof["gap_lower_mm"].values()]
    if not all(isfinite(gap) and gap > 2 for gap in gaps):
        raise ValueError(f"Insufficient clearance for {panel}")


def verify_install(install: dict[str, Any], frames: list[dict[str, Any]],
                   serial: str, receipt: list[str] | None,
                   faces: int, stationary: dict[str, int]) -> None:
    """Match each accepted move, the blocked retry and the pair's single lock."""
    panel = install["panel"]
    stages = [frame["stage"] for frame in frames]
    expected = ["Ready", "Approach", "Approach", "Approach", "Blocked",
                "Withdraw", "Resume", "Seated"]
    if receipt is not None:
        expected.append("Locked")
    decisions = ["verified"] * 3 + ["blocked", "blocked", "verified", "verified"]
    moves = [request["motion"] for request in install["requests"]]
    if (stages != expected or install["receipt"] != receipt
            or (install["locked"] is None) != (receipt is None)
            or [m["sweep"]["decision"] for m in moves] != decisions):
        raise ValueError(f"Invalid sequence or lock for {panel}")
    blocked, hold = moves[3:5]
    held = frames[4]["offsets"]
    lower, upper = blocked["sweep"]["bracket"]
    witness = blocked["sweep"]["witness"]
    if (not 0 < lower <= 117/480 <= upper < 1 or upper-lower > 1e-5
            or blocked["accepted_fraction"] != lower or not blocked["recheck"]["path_verified"]
            or witness["a_feature"] != serial or witness["b_feature"] != "stop"
            or any(move["sweep"]["surface_ids"] != [serial, "stop"] for move in (blocked, hold))
            or hold["accepted_fraction"] != 0 or install["requests"][4]["held_at"] != held[panel]
            or not 363 < abs(held[panel][2]) < 363.005 or frames[5]["offsets"] != held
            or frames[4]["obstacle"] == frames[5]["obstacle"]):
        raise ValueError(f"Missing hold or recovery evidence for {panel}")
    # Bind the pictured approach and hold to the accepted prefix. The three
    # approach records include the two moves that position the obstacle.
    sign = 1 if panel.endswith("-front") else -1
    remaining = 480 * (1 - lower)
    distances = [850, 480, 480, 480, remaining, remaining, 0, 0, 0]
    for index, frame in enumerate(frames):
        x, y, z = frame["offsets"][panel]
        if x or y or not isclose(z, sign * distances[index], rel_tol=0, abs_tol=1e-7):
            raise ValueError(f"Incorrect stroke position for {panel}")
        if index in (1, 4, 6, 7, 8) and frame["obstacle"] != frames[index-1]["obstacle"]:
            raise ValueError(f"Unrecorded stop motion for {panel}")
    verify_guard(install["initial"], panel, faces, stationary)
    revision = frames[0]["revision"]
    for request in install["requests"]:
        motion = request["motion"]
        if motion["sweep"]["decision"] == "verified" and (
                motion["accepted_fraction"] != 1 or not motion["sweep"]["path_verified"]):
            raise ValueError(f"Unverified motion for {panel}")
        if motion["accepted_fraction"]:
            verify_guard(request["check"], panel, faces, stationary)
            revision += 1
        if motion["resulting_revision"] != revision:
            raise ValueError(f"Stale motion evidence for {panel}")
    if receipt is not None:
        # The mounted mate has become part of the moving, joined unit.
        rest = stationary.copy()
        joined = faces + rest.pop(receipt[0])
        verify_guard(install["locked"], panel, joined, rest)


def verify_run(run: dict[str, Any], trial: dict[str, Any], pilot: int, first: str,
               meshes: dict[str, list[float]]) -> None:
    """Reject stale playback, unrecorded moves or handoffs before contact."""
    second = "rear" if first == "front" else "front"
    frames = run["frames"]
    if (trial["pilot"] != pilot or trial["first"] != first or run["first"] != first
            or trial["frames"] != frames or set(run["grips"]) != PANELS
            or set(trial["initial"]) != PANELS
            or len(run["obstacle"]) != 12 * 9):
        raise ValueError(f"Recording mismatch for pilot {pilot}, {first} first")
    previous = frames[0]
    staged_offsets = {key: [0, 0, 850 if key.endswith("-front") else -850] for key in PANELS}
    if previous["revision"] != 1 or previous["offsets"] != staged_offsets:
        raise ValueError("Expected all 34 staged panels before the first stroke")
    locks: list[str] = []
    panels = [f"{unit}-{side}" for unit in UNITS for side in (first, second)]
    if set(meshes) != PANELS or any(not m or len(m) % 9 for m in meshes.values()):
        raise ValueError(f"Invalid panel geometry for pilot {pilot}")
    staged = {f"P{pilot:02}-{name}": len(meshes[name]) // 9 for name in panels}
    staged["skin"] = LAYER["faces"]
    present = staged.copy()
    groups = groupby(frames, key=lambda f: f["panel"])
    for panel, install, (key, group) in zip(panels, trial["installs"], groups, strict=True):
        if key != panel or install["panel"] != panel or len(run["grips"][panel]) != 3:
            raise ValueError(f"Wrong panel or grip for {panel}")
        active = f"P{pilot:02}-{panel}"
        initial = staged.copy()
        faces = initial.pop(active)
        verify_guard(trial["initial"][panel], panel, faces, initial)
        unit, side = panel.rsplit("-", 1)
        receipt = None if side == first else [f"P{pilot:02}-{unit}-{s}" for s in (first, second)]
        steps = list(group)
        stationary = present.copy()
        stationary.pop(active)
        verify_install(install, steps, active, receipt, faces, stationary)
        if receipt is not None:
            present[f"P{pilot:02}-{unit}"] = sum(present.pop(key) for key in receipt)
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
                    or not isfinite(frame["gap_mm"]) or not frame["gap_mm"] > 2
                    or (offsets[panel] == [0, 0, 0]) != at_mount
                    or any(offsets[p] != previous["offsets"][p] for p in PANELS if p != panel or ready)
                    or (ready and previous["obstacle"] != frame["obstacle"])):
                raise ValueError(f"Invalid support, position or clearance at {panel} {stage}")
            previous = frame
    if (locks != list(UNITS) or any(any(v) for v in previous["offsets"].values())
            or set(present) != {"skin"} | {f"P{pilot:02}-{name}" for name in UNITS}):
        raise ValueError("The final suit must contain exactly 17 locked units")


def build(directory: Path, output: Path) -> None:
    """Index exact native positions, then embed geometry and the software renderer."""
    raw = (directory / "assembly-replay.json").read_bytes()
    trace = json.loads((directory / "assembly-trace.json").read_bytes())
    data = json.loads(raw)
    validate_layer(trace, data)
    if (trace["replay_sha256"] != sha256(raw).hexdigest()
            or trace["required_gap_mm"] != 2 or len(data["pilots"]) != 2
            or len(trace["trials"]) != 4):
        raise ValueError("Missing or mismatched installation evidence")
    for p, pilot in enumerate(data["pilots"]):
        for i, (run, first) in enumerate(zip(pilot["runs"], ["front", "rear"], strict=True)):
            verify_run(run, trace["trials"][2*p+i], p+1, first, pilot["panels"])
        if (set(pilot["panels"]) != PANELS or not all(pilot["panels"].values())
                or len(pilot["skin"]) != 9 * LAYER["faces"]
                or any(sum(len(pilot["panels"][f"{unit}-{side}"]) for unit in UNITS) != 9*count
                       for side, count in zip(("front", "rear"), face_counts(p), strict=True))):
            raise ValueError(f"Missing or duplicated geometry for pilot {p+1}")
        pilot["panels"] = {key: indexed(mesh) for key, mesh in pilot["panels"].items()}
        pilot["skin"] = indexed(pilot["skin"])
    page = (HERE / "assembly.html").read_text(encoding="utf-8")
    script = (HERE / "assembly.js").read_text(encoding="utf-8")
    script = (HERE / "coverage.js").read_text(encoding="utf-8") + script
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
