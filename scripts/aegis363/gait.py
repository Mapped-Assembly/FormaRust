"""Check that the replay matches both complete Rust traces, then bundle offline."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent


def validate(pilot: int, replay: dict[str, Any], trace: dict[str, Any], pairs: list[str]) -> None:
    """Reject missing commands, bodies, time intervals or protection rules."""
    frames = replay["frames"]
    if (trace["pilot"] != pilot or trace["decision"] != "verified"
            or len(frames) != 326 or len(replay["armor"]) != 17
            or [len(unit) for unit in replay["armor"]] != [9*n for n in trace["triangles"]]
            or len(replay["skin"]["indices"]) != 3*trace["skin_triangles"]
            or trace["skin_triangles"] != 9892
            or [[f["t"], f["stage"], f["phase"]] for f in frames] != trace["commands"]):
        raise ValueError(f"Pilot {pilot} has inconsistent replay data")
    proofs = trace["intervals"]
    ends = {0.0}
    lower = float("inf")
    time = 0.0
    for proof in proofs:
        start, end = proof["interval_s"]
        gaps = proof["gap_lower_mm"]
        if (start != time or not start < end or set(proof["work"]) != set(pairs)
                or len(gaps) != len(pairs) or not all(gap > 2 for gap in gaps)):
            raise ValueError(f"Pilot {pilot} lacks clearance evidence at {time} s")
        lower = min(lower, *gaps)
        ends.add(end)
        time = end
    if (any(f["t"] not in ends for f in frames) or time != frames[-1]["t"]
            or replay["intervals"] != len(proofs) or replay["gap_mm"] != lower):
        raise ValueError(f"Pilot {pilot} has incomplete interval coverage")


def motion_bounds(trace: dict[str, Any]) -> dict[str, float]:
    """Summarize the two full cycles and the full squat, excluding transitions."""
    result: dict[str, float] = {}
    for name in ("Walk", "Sprint", "Squat"):
        times = [t for t, stage, _ in trace["commands"] if stage == name]
        finish = trace["commands"][-1][0] if name == "Squat" else times[-1]
        result[name] = min(
            min(proof["gap_lower_mm"]) for proof in trace["intervals"]
            if times[0] <= proof["interval_s"][0] < finish
        )
    return result


def build(directory: Path, output: Path) -> None:
    """Validate both pilots and embed recorded meshes and poses without a server."""
    raw = (directory / "gait-replay.json").read_text(encoding="utf-8")
    pilots = json.loads(raw)["pilots"]
    trace = json.loads((directory / "gait-trace.json").read_text(encoding="utf-8"))
    if sha256(raw.encode()).hexdigest() != trace["replay_sha256"]:
        raise ValueError("Replay does not match the verified geometry and poses")
    pairs = [f"u{a:02}_u{b:02}" for a in (8, 9, 10, 14, 15, 16, 17) for b in (1, 2, 3)]
    if len(pilots) != 2 or trace["gap_order"] != pairs or trace["required_gap_mm"] != 2:
        raise ValueError("Expected both pilots and all 21 protected pairs")
    for index, (data, result) in enumerate(zip(pilots, trace["pilots"], strict=True), 1):
        validate(index, data, result, pairs)
    template = (HERE / "gait.html").read_text(encoding="utf-8")
    script = (HERE / "gait.js").read_text(encoding="utf-8")
    bounds = [motion_bounds(pilot) for pilot in trace["pilots"]]
    script = script.replace("__MOTION_BOUNDS__", json.dumps(bounds, allow_nan=False))
    page = template.replace("__GAIT_JS__", script).replace("__GAIT_JSON__", raw.replace("<", r"\u003c"))
    output.write_text(page, encoding="utf-8")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.directory, args.output)
