"""Validate the full suit motion proofs and bundle the recorded poses offline."""

from argparse import ArgumentParser
from hashlib import sha256
from itertools import combinations
import json
from math import isfinite
from pathlib import Path
from typing import Any

from cover import FRONT_ADDED, LAYER, REAR_ADDED, face_counts, validate_exposure, validate_layer
from mesh_index import indexed
from sweep_evidence import verify_work

HERE = Path(__file__).resolve().parent
SKIN = 17
SKIN_FACES = LAYER["faces"]
SKIN_VERTICES = 14_517
PAIRS = list(combinations(range(SKIN + 1), 2))
RULES = [f"u{a:02}_u{b:02}" for a, b in PAIRS]


def validate(pilot: int, replay: dict[str, Any], trace: dict[str, Any]) -> None:
    """Reject missing commands, bodies or unbound skin vertices."""
    frames = replay["frames"]
    skin = replay["skin"]
    if (trace["pilot"] != pilot or trace["decision"] != "verified"
            or len(frames) != 326 or len(replay["joints"]) != SKIN
            or any(len(f["bones"]) != SKIN for f in frames)
            or any(a["t"] >= b["t"] for a, b in zip(frames, frames[1:]))
            or [len(unit) for unit in replay["armor"]] != [9*n for n in trace["triangles"]]
            or len(skin["indices"]) != 3*SKIN_FACES or len(skin["positions"]) != 3*SKIN_VERTICES
            or any(not 0 <= i < SKIN_VERTICES for i in skin["indices"])
            or len(skin["bones"]) != 4*SKIN_VERTICES or len(skin["weights"]) != 4*SKIN_VERTICES
            or any(not 0 <= bone < SKIN for bone in skin["bones"])
            or [[f["t"], f["stage"], f["phase"]] for f in frames] != trace["commands"]):
        raise ValueError(f"Pilot {pilot} has inconsistent replay data")
    fronts = replay["front_triangles"]
    front_total, rear_total = face_counts(pilot-1)
    if (replay.get("return_triangles") != FRONT_ADDED
            or replay.get("rear_return_triangles") != REAR_ADDED
            or sum(fronts) != front_total or sum(trace["triangles"]) != front_total + rear_total
            or any(type(front) is not int or not a < front < total-b
                   for a, b, front, total in zip(FRONT_ADDED, REAR_ADDED, fronts,
                                                 trace["triangles"], strict=True))):
        raise ValueError(f"Pilot {pilot} is missing rigid panels or extensions")
    validate_exposure(trace["exposure"], len(frames))
    validate_intervals(pilot, frames, trace, replay["intervals"], replay["gap_mm"])


def validate_intervals(pilot: int, frames: list[dict[str, Any]], trace: dict[str, Any],
                       count: int, bound: float) -> None:
    """Check contiguous coverage and every triangle product in every interval."""
    proofs = trace["intervals"]
    sizes = [*trace["triangles"], trace["skin_triangles"]]
    if len(sizes) != SKIN + 1 or sizes[SKIN] != SKIN_FACES or any(n <= 0 for n in sizes):
        raise ValueError("Missing armor or skin geometry")
    expected = {name: sizes[a]*sizes[b] for name, (a, b) in zip(RULES, PAIRS, strict=True)}
    ends = {0.0}
    lower = float("inf")
    time = 0.0
    for proof in proofs:
        start, end = proof["interval_s"]
        gaps, errors = proof["gap_lower_mm"], proof["error_mm"]
        verify_work(proof["work"], expected, f"Pilot {pilot} at {time} s")
        if (start != time or not start < end or not isfinite(end)
                or len(gaps) != len(PAIRS) or len(errors) != len(sizes)
                or not all(isfinite(e) and e >= 0 for e in errors)
                or not all(isfinite(gap) and gap > 2 for gap in gaps)):
            raise ValueError(f"Pilot {pilot} lacks clearance evidence at {time} s")
        # A radius of 4.5 mm is already charged in each armor/cover rule.
        raw = [gap+LAYER["outer_mm"] for gap, (_, b) in zip(gaps, PAIRS) if b == SKIN]
        if proof.get("skin_gap_lower_mm") != raw:
            raise ValueError("Missing or inconsistent clearance to the underlying skin")
        lower = min(lower, *gaps)
        ends.add(end)
        time = end
    if (any(f["t"] not in ends for f in frames) or time != frames[-1]["t"]
            or count != len(proofs) or bound != lower):
        raise ValueError(f"Pilot {pilot} has incomplete interval coverage")


def motion_bounds(trace: dict[str, Any], commands: list[list[Any]]) -> dict[str, Any]:
    """Find the least certified gap and first limiting pair for each motion."""
    result = {}
    for name in ("Sequence", "Walk", "Sprint", "Squat"):
        times = [t for t, stage, _ in commands if name == "Sequence" or stage == name]
        finish = commands[-1][0] if name == "Squat" else times[-1]
        proof = min(
            (p for p in trace["intervals"] if times[0] <= p["interval_s"][0] < finish),
            key=lambda p: min(p["gap_lower_mm"]),
        )
        gaps = proof["gap_lower_mm"]
        gap = min(gaps)
        result[name] = {"mm": gap, "pair": PAIRS[gaps.index(gap)], "interval": proof["interval_s"]}
    return result


def add_partial(directory: Path, pilots: list[dict[str, Any]],
                locked: list[dict[str, Any]]) -> None:
    """Bind each front and rear proof to the exact corresponding locked triangles."""
    partial = json.loads((directory / "partial-trace.json").read_bytes())
    expected = {(pilot, side) for pilot in (1, 2) for side in ("front", "rear")}
    cases = {(case["pilot"], case["side"]): case for case in partial["cases"]}
    if (partial.get("coverage") != LAYER or partial["required_gap_mm"] != 2 or set(cases) != expected
            or len(partial["cases"]) != len(expected)):
        raise ValueError("Expected one front and one rear proof per pilot")
    for i, data in enumerate(pilots, 1):
        # Rust appends the rear triangles to the front of each locked unit.
        # Verify the exact split so the viewer can share one indexed mesh.
        data["partial"] = {}
        if data["front_triangles"] != cases[i, "front"]["triangles"]:
            raise ValueError("Front stream differs from the locked comparison")
        for side in ("front", "rear"):
            case = cases[i, side]
            raw = (directory / f"partial-{i}-{side}.json").read_bytes()
            if sha256(raw).hexdigest() != case["armor_sha256"]:
                raise ValueError(f"Pilot {i} {side} mesh digest mismatch")
            armor = json.loads(raw)
            if (case["commands"] != len(data["frames"])-1
                    or [len(unit) for unit in armor] != [9*n for n in case["triangles"]]):
                raise ValueError(f"Pilot {i} {side} has inconsistent geometry or commands")
            for unit, half, n in zip(data["armor"], armor, data["front_triangles"], strict=True):
                if half != (unit[:9*n] if side == "front" else unit[9*n:]):
                    raise ValueError(f"Pilot {i} {side} differs from its locked panels")
            count = len(case["intervals"])
            validate_intervals(i, data["frames"], case, count, case["lower_mm"])
            data["partial"][side] = {
                "intervals": count,
                "gap_mm": case["lower_mm"],
                "bounds": motion_bounds(case, locked[i-1]["commands"]),
            }


def build(directory: Path, output: Path, partial: bool = False) -> None:
    """Validate both pilots and embed recorded meshes and poses without a server."""
    raw = (directory / "gait-replay.json").read_bytes()
    replay = json.loads(raw)
    pilots = replay["pilots"]
    trace = json.loads((directory / "gait-trace.json").read_bytes())
    validate_layer(trace, replay)
    if sha256(raw).hexdigest() != trace["replay_sha256"]:
        raise ValueError("Replay does not match the verified geometry and poses")
    if (trace["version"] != "aegis363.gait.v4" or trace["baseline"] != "#386"
            or len(pilots) != 2
            or trace["gap_order"] != RULES or trace["required_gap_mm"] != 2
            or trace["armor_thickness_mm"] != 1 or len(trace["armor_units"]) != SKIN
            or trace["skin_unit"] != SKIN):
        raise ValueError("Expected both pilots and all 153 armor and skin pairs")
    for index, (data, result) in enumerate(zip(pilots, trace["pilots"], strict=True), 1):
        validate(index, data, result)
        data["exposure"] = result["exposure"]
        data["bounds"] = motion_bounds(result, result["commands"])
    if partial:
        add_partial(directory, pilots, trace["pilots"])
    for data in pilots:
        data["armor"] = [indexed(unit) for unit in data["armor"]]
    payload = {"pilots": pilots, "coverage": LAYER, "names": [*trace["armor_units"], "flex layer"]}
    recording = json.dumps(payload, separators=(",", ":"), allow_nan=False)
    template = (HERE / "gait.html").read_text(encoding="utf-8")
    script = (HERE / "raster.js").read_text(encoding="utf-8")
    script += (HERE / "coverage.js").read_text(encoding="utf-8")
    script += (HERE / "gait.js").read_text(encoding="utf-8")
    page = template.replace("__GAIT_JS__", script)
    page = page.replace("__GAIT_JSON__", recording.replace("<", r"\u003c"))
    output.write_text(page, encoding="utf-8")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--partial", action="store_true", help="Include both partial armor fits")
    args = parser.parse_args()
    build(args.directory, args.output, args.partial)
