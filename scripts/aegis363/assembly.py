"""Verify the two installation orders for both pilots before bundling offline."""
from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
from typing import Any

from mesh_index import indexed

HERE = Path(__file__).resolve().parent


def verify_run(run: dict[str, Any], trial: dict[str, Any], pilot: int, first: str) -> None:
    """Match the visible sequence to the committed transforms and proof receipts."""
    second = "rear" if first == "front" else "front"
    panel = f"P{pilot:02}-chest-{second}"
    frames = run["frames"]
    expected = [f"{first.title()} only", "Approach", "Blocked", "Withdraw",
                "Resume", "Seated", "Locked"]
    if (run["panel"] != panel or trial["panel"] != panel
            or run["first"] != first or trial["first"] != first
            or trial["receipt"] != [f"P{pilot:02}-chest-{first}", panel]
            or trial["frames"] != frames or [f["stage"] for f in frames] != expected):
        raise ValueError(f"Identity, lock receipt or recording mismatch for {panel}")
    for i, frame in enumerate(frames):
        if (frame["holder"] != ("carrier" if i < 5 else "mount")
                or frame["locked"] != (i == 6) or frame["revision"] != i + 1
                or frame["gap_mm"] <= 2 or any(frame[first])
                or (i >= 4) != (not any(frame[second]))):
            raise ValueError(f"Invalid support or clearance at {panel} frame {i}")
    moves = [r["motion"] for r in trial["requests"]]
    if ([m["sweep"]["decision"] for m in moves]
            != ["verified", "blocked", "blocked", "verified", "verified"]
            or not moves[1]["recheck"]["path_verified"]
            or moves[2]["accepted_fraction"] != 0
            or frames[2][second] != frames[3][second]
            or frames[2]["obstacle"] == frames[3]["obstacle"]):
        raise ValueError(f"Missing hold or recovery evidence for {panel}")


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
        pilot["armor"] = [indexed(group) for group in pilot["armor"]]
        for key in ("front", "rear", "skin", "liner"):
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
