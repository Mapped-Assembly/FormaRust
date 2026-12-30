"""Check that the replay matches both complete Rust traces, then bundle offline."""

from argparse import ArgumentParser
from hashlib import sha256
import json
from math import isfinite
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
TORSO = (1, 2, 3)
LINER_FACES = 3316
ARM_PAIRS = [(a, b) for a in (8, 9, 10, 14, 15, 16, 17) for b in TORSO]
NEIGHBOR_PAIRS = [(a, b) for i, a in enumerate(TORSO)
                  for b in (*TORSO[i+1:], 0, 4, 5, 11, 18)]


def gaps(proof: dict[str, Any]) -> list[float]:
    """Combine the arm-major array and the separately named torso checks."""
    return [*proof["gap_lower_mm"], *proof["neighbors"]["gap_lower_mm"].values()]


def coverage(proof: dict[str, Any]) -> dict[str, int]:
    """Return the triangle product recorded by the engine for each rule."""
    return {rule: work["possible_pairs"] for rule, work in proof["work"].items()}


def validate(pilot: int, replay: dict[str, Any], trace: dict[str, Any], pairs: list[str]) -> None:
    """Reject missing commands, bodies, time intervals or protection rules."""
    frames = replay["frames"]
    if (trace["pilot"] != pilot or trace["decision"] != "verified"
            or len(frames) != 326 or len(replay["armor"]) != 17
            or [len(unit) for unit in replay["armor"]] != [9*n for n in trace["triangles"]]
            or len(replay["skin"]["indices"]) != 3*trace["skin_triangles"]
            or trace["skin_triangles"] != 9892
            or len(replay["skin"]["torso"]) != 3*LINER_FACES
            or [[f["t"], f["stage"], f["phase"]] for f in frames] != trace["commands"]):
        raise ValueError(f"Pilot {pilot} has inconsistent replay data")
    validate_intervals(pilot, frames, trace, pairs, replay["intervals"], replay["gap_mm"])


def validate_intervals(pilot: int, frames: list[dict[str, Any]], trace: dict[str, Any],
                       pairs: list[str], count: int, bound: float) -> None:
    """Check contiguous coverage of the common motion and all protected faces."""
    proofs = trace["intervals"]
    sizes = [*trace["triangles"], trace["skin_triangles"], LINER_FACES]
    if len(sizes) != 19 or any(n <= 0 for n in sizes):
        raise ValueError("Missing armor or skin geometry")
    arms = {name: sizes[a]*sizes[b] for name, (a, b) in zip(pairs, ARM_PAIRS, strict=True)}
    neighbors = {f"u{a:02}_u{b:02}": sizes[a]*sizes[b] for a, b in NEIGHBOR_PAIRS}
    ends = {0.0}
    lower = float("inf")
    time = 0.0
    for proof in proofs:
        start, end = proof["interval_s"]
        extra = proof.get("neighbors")
        if (start != time or not start < end or coverage(proof) != arms
                or len(proof["gap_lower_mm"]) != len(arms) or not extra
                or coverage(extra) != neighbors
                or extra["gap_lower_mm"].keys() != neighbors.keys()
                or not all(isfinite(gap) and gap > 2 for gap in gaps(proof))):
            raise ValueError(f"Pilot {pilot} lacks clearance evidence at {time} s")
        lower = min(lower, *gaps(proof))
        ends.add(end)
        time = end
    if (any(f["t"] not in ends for f in frames) or time != frames[-1]["t"]
            or count != len(proofs) or bound != lower):
        raise ValueError(f"Pilot {pilot} has incomplete interval coverage")


def motion_bounds(trace: dict[str, Any], commands: list[list[Any]]) -> dict[str, float]:
    """Summarize the two full cycles and the full squat, excluding transitions."""
    result: dict[str, float] = {}
    for name in ("Walk", "Sprint", "Squat"):
        times = [t for t, stage, _ in commands if stage == name]
        finish = commands[-1][0] if name == "Squat" else times[-1]
        result[name] = min(
            min(gaps(proof)) for proof in trace["intervals"]
            if times[0] <= proof["interval_s"][0] < finish
        )
    return result


def add_partial(directory: Path, pilots: list[dict[str, Any]], locked: list[dict[str, Any]],
                pairs: list[str]) -> str:
    """Bind each half to its Rust mesh, reuse verified poses and index without rounding."""
    from mesh_index import indexed

    partial = json.loads((directory / "partial-trace.json").read_bytes())
    expected = {(pilot, side) for pilot in (1, 2) for side in ("front", "rear")}
    cases = {(case["pilot"], case["side"]): case for case in partial["cases"]}
    if (partial["required_gap_mm"] != 2 or set(cases) != expected
            or len(partial["cases"]) != len(expected)):
        raise ValueError("Expected one front and one rear proof per pilot")
    for i, data in enumerate(pilots, 1):
        data["armor"] = [indexed(unit) for unit in data["armor"]]
        data["partial"] = {}
        for side in ("front", "rear"):
            case = cases[i, side]
            raw = (directory / f"partial-{i}-{side}.json").read_bytes()
            if sha256(raw).hexdigest() != case["armor_sha256"]:
                raise ValueError(f"Pilot {i} {side} mesh digest mismatch")
            armor = json.loads(raw)
            if (case["commands"] != len(data["frames"])-1 or case["skin_triangles"] != 9892
                    or [len(unit) for unit in armor] != [9*n for n in case["triangles"]]):
                raise ValueError(f"Pilot {i} {side} has inconsistent geometry or commands")
            count = len(case["intervals"])
            validate_intervals(i, data["frames"], case, pairs, count, case["lower_mm"])
            data["partial"][side] = {
                "armor": [indexed(unit) for unit in armor],
                "intervals": count,
                "gap_mm": case["lower_mm"],
                "bounds": motion_bounds(case, locked[i-1]["commands"]),
            }
    return json.dumps({"pilots": pilots}, separators=(",", ":"), allow_nan=False)


def build(directory: Path, output: Path, partial: bool = False) -> None:
    """Validate both pilots and embed recorded meshes and poses without a server."""
    raw = (directory / "gait-replay.json").read_text(encoding="utf-8")
    pilots = json.loads(raw)["pilots"]
    trace = json.loads((directory / "gait-trace.json").read_text(encoding="utf-8"))
    if sha256(raw.encode()).hexdigest() != trace["replay_sha256"]:
        raise ValueError("Replay does not match the verified geometry and poses")
    pairs = [f"u{a:02}_u{b:02}" for a, b in ARM_PAIRS]
    if (len(pilots) != 2 or trace["gap_order"] != pairs or trace["required_gap_mm"] != 2
            or trace["skin_unit"] != 17 or trace["liner_unit"] != 18):
        raise ValueError("Expected both pilots and the protected armor and skin groups")
    for index, (data, result) in enumerate(zip(pilots, trace["pilots"], strict=True), 1):
        validate(index, data, result, pairs)
    if partial:
        raw = add_partial(directory, pilots, trace["pilots"], pairs)
    template = (HERE / "gait.html").read_text(encoding="utf-8")
    script = (HERE / "raster.js").read_text(encoding="utf-8")
    script += (HERE / "gait.js").read_text(encoding="utf-8")
    bounds = [motion_bounds(pilot, pilot["commands"]) for pilot in trace["pilots"]]
    script = script.replace("__MOTION_BOUNDS__", json.dumps(bounds, allow_nan=False))
    page = template.replace("__GAIT_JS__", script).replace("__GAIT_JSON__", raw.replace("<", r"\u003c"))
    output.write_text(page, encoding="utf-8")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--partial", action="store_true", help="Include both partial armor fits")
    args = parser.parse_args()
    build(args.directory, args.output, args.partial)
