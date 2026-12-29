"""Generate and check an independent panel-transfer cell using only the public CLI."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
from copy import deepcopy
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
SERVICE = Path(os.environ.get("FORMA_NATIVE_BIN", ROOT / "target/debug/forma-service")).resolve()
Json = dict[str, Any]
Point = tuple[int, int, int]

# Each row is a closed convex extrusion in mm. Positions are relative to the
# named parent. Only the carriage receives a target, including during recovery.
ROBOT = [
    ("carriage", None, (-380, 426, 0), (156, 62, 142), 12),
    ("drive", "carriage", (0, -59, 0), (106, 56, 100), 8),
    ("ram", "drive", (0, -67, 0), (52, 78, 52), 15),
    ("vacuum-bar", "ram", (0, -59, 0), (256, 40, 70), 8),
    ("left-pad", "vacuum-bar", (-94, -33, 0), (62, 26, 62), 18),
    ("right-pad", "vacuum-bar", (94, -33, 0), (62, 26, 62), 18),
    ("panel", "vacuum-bar", (0, -55, 0), (350, 18, 212), 14),
]
CELL = [
    ("bed", None, (0, -12, 0), (1280, 24, 500), 22),
    ("left-post", None, (-603, 232, 0), (54, 464, 100), 0),
    ("right-post", None, (603, 232, 0), (54, 464, 100), 0),
    ("guide", None, (0, 496, 0), (1280, 64, 96), 0),
    ("slide", None, (54, 75, 85), (108, 150, 292), 8),
    ("fixture", None, (54, 170, 0), (58, 40, 64), 6),
]


def encode(value: Any) -> str:
    """Produce reproducible JSON bytes for fixture files and geometry hashes."""
    return json.dumps(value, separators=(",", ":"), sort_keys=True, allow_nan=False)


def cli(command: str, value: Json, *, verified: bool = True) -> str:
    """Check both the native command's exit status and its structured output."""
    run = subprocess.run([SERVICE, command], input=encode(value), text=True,
                         capture_output=True, timeout=30)
    if (run.returncode == 0) != verified or not run.stdout:
        raise RuntimeError(f"{command} ({run.returncode}): {run.stderr} {run.stdout[:300]}")
    return run.stdout.strip()


def pose(x: int, y: int, z: int) -> Json:
    """Convert millimetres into the scene's metre-based XYZ translations."""
    return dict(translation_m=[x / 1000, y / 1000, z / 1000], rotation_xyz_deg=[0, 0, 0])


def prism(size: Point, bevel: int) -> list[list[Point]]:
    """Triangulate an exact rectangular or clipped-corner prism about its centre."""
    x, y, z = (extent // 2 for extent in size)
    b = bevel
    outline = [(-x+b, -z), (x-b, -z), (x, -z+b), (x, z-b),
               (x-b, z), (-x+b, z), (-x, z-b), (-x, -z+b)]
    low = [(u, -y, v) for u, v in dict.fromkeys(outline)]
    high = [(u, y, v) for u, _, v in low]
    faces = []
    for i in range(1, len(low)-1):
        faces.extend([[low[0], low[i], low[i+1]], [high[0], high[i+1], high[i]]])
    for i in range(len(low)):
        j = (i+1) % len(low)
        faces.extend([[low[i], high[i], high[j]], [low[i], high[j], low[j]]])
    return faces


def assembly(renamed: bool) -> tuple[Json, dict[str, str]]:
    """Bind every moving body to every external obstacle. Mounts stay internal."""
    parts = ROBOT + CELL
    names = sorted(p[0] for p in parts)
    ids = {name: f"n{i:02}" if renamed else name for i, name in enumerate(names)}
    phase = "p9" if renamed else "carry"
    assets, instances, surfaces, rules = [], [], [], []
    pins = {}
    for name, parent, center, size, bevel in parts:
        key = ids[name]
        triangles = prism(size, bevel)
        digest = "sha256:" + hashlib.sha256(encode(triangles).encode()).hexdigest()
        assets.append(dict(id=key, source_digest=digest, dimensions_xyz_m=[d/1000 for d in size]))
        instances.append(dict(id=key, name=key, parent_id=ids[parent] if parent else None,
                              asset_id=key, visible=True, transform=pose(*center)))
        surface = dict(id=key, instance_id=key, asset_id=key, source_digest=digest,
                       units="mm", frame="instance_y_up", local_frame=pose(0, 0, 0),
                       geometry=dict(kind="solid"), features=[dict(id=key, triangles=triangles)])
        surfaces.append(surface)
        pins[name] = dict(surface_id=key, revision=cli("surface-revision", surface))

    for moving, *_ in ROBOT:
        for obstacle, *_ in CELL:
            rules.append(dict(id=f"{ids[moving]}--{ids[obstacle]}", a=pins[moving], b=pins[obstacle],
                              required_gap_mm=2, active_phases=[phase], motion_model="rigid",
                              response="block", contacts=[]))
    if renamed:
        for table in (assets, instances, surfaces, rules):
            table.reverse()
    scene = dict(schema_version="0.3.0", id="s6" if renamed else "panel-transfer", revision=1,
                 coordinates=dict(units="m", up_axis="Y", handedness="right"),
                 room_width_depth_height_m=[4, 4, 4], assets=assets, instances=instances, regions=[],
                 non_penetration=dict(phase=phase, phases=[phase], surfaces=surfaces, rules=rules))
    request = dict(scene_revision=1, interpolation="linear_xyz",
                   frames=[dict(id=ids["carriage"], end=pose(380, 426, 0))])
    return dict(scene=scene, request=request), ids


def check(report: Json, case: str, ids: dict[str, str]) -> None:
    """Check the CCD bracket against the independent leading-face equation."""
    assert report["decision"] == case and report["path_verified"] == (case == "verified")
    if case == "verified":
        assert report["safe_fraction"] == 1 and report["stats"]["rules"] == len(ROBOT)*len(CELL)
        return
    # Zero work stops at the first unresolved broad-phase candidate. It
    # provides no evidence that this candidate would collide.
    body = ids["carriage" if case == "unresolved" else "panel"]
    assert report["rule_id"] == f"{body}--{ids['fixture']}", report
    assert report["surface_ids"] == sorted((body, ids["fixture"]))
    if case == "unresolved":
        assert report["safe_fraction"] == 0 and report["witness"] is None
        assert report["stats"]["queries"] == 0 and report["reason"] == "Triangle query budget exhausted"
        return

    # Panel spans y=[177,195], z=[-106,106]. The fixture spans y=[150,190],
    # z=[-32,32]. Their unchamfered X faces overlap in YZ. At u=0 and 1
    # their separations are 230 and 122 mm. At u=0.5 their interiors cross.
    # First 2 mm gap solves 25 - (-380 + 760*u + 175) = 2.
    lo, hi = report["bracket"]
    assert 0 < lo <= 0.3 <= hi and hi-lo <= 1e-5 and report["safe_fraction"] == lo
    witness = report["witness"]
    assert witness["a_feature"] == ids["panel"] and witness["b_feature"] == ids["fixture"]
    assert witness["required_gap_mm"] == 2 and witness["gap_mm"] < 2
    assert abs(witness["gap_mm"] - (230 - 760*hi)) < 1e-7
    assert abs(witness["point_a_mm"][0] - (-205 + 760*hi)) < 1e-7
    assert abs(witness["point_b_mm"][0] - 25) < 1e-7


def generate(output: Path) -> None:
    """Export six plain Scene + SweepRequest inputs with separate native evidence."""
    output.mkdir(parents=True, exist_ok=True)
    evidence = {}
    for renamed in (False, True):
        base, ids = assembly(renamed)
        prefix = "panel-renamed" if renamed else "panel"
        for suffix, expected in (("", "blocked"), ("-clear", "verified"), ("-unresolved", "unresolved")):
            trial = deepcopy(base)
            if expected == "verified":
                # Withdraw 12 mm along X and 160 mm along Z to increase the
                # gap immediately. Final Z separation is 160 - 32 - 106 = 22 mm.
                stop = next(i for i in trial["scene"]["instances"] if i["id"] == ids["fixture"])
                stop["transform"] = pose(66, 170, 160)
            if expected == "unresolved":
                trial["request"]["max_queries"] = 0
            name = prefix + suffix
            result = json.loads(cli("verify-sweep", trial, verified=expected == "verified"))
            check(result, expected, ids)
            data = (encode(trial) + "\n").encode()
            (output / f"{name}.json").write_bytes(data)
            evidence[name] = dict(sha256=hashlib.sha256(data).hexdigest(), ids=ids, sweep=result)
            print(name, expected, result["safe_fraction"], result["rule_id"], flush=True)
    (output / "evidence.json").write_text(json.dumps(evidence, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    generate(parser.parse_args().output)
