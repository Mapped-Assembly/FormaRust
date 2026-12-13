"""Apply a physical alignment load in the uninterrupted P11.1 simulation."""

from __future__ import annotations

import argparse
import gzip
import json
import math
import runpy
from collections.abc import Callable
from pathlib import Path

from embodied_p8 import EVAL, HERE, Json, digest, save

A = runpy.run_path(str(HERE / "assemble-locator.py"))
G = A["GANTRY"]
position = G["position"]
LOAD = A["ORDER"].with_name("load.json")


def load_events(session: Json) -> tuple[Json, Json]:
    """Locate the last two physical events in the replayed command stream."""
    actions = [
        e for e in session["trace"]["timeline"] if e["tool"] in ("move_end_effector", "set_gripper", "wait")
    ]
    return actions[-2], actions[-1]


def run(binary: Path, root: Path, control: bool, batch: Json | None = None) -> Json:
    """Run the same pull with either both stops or only the unloaded stop."""
    root.mkdir(parents=True, exist_ok=False)
    spec = json.loads(LOAD.read_text())
    job = A["prepare"](root, A["ORDER"], spec, batch)

    def catalog(job: Json, stock: Json) -> Json:
        """Leave the right socket empty in the negative control."""
        request = A["catalog"](job, stock)
        if control:
            del request["goal"]["seated-right"]
        return request

    def pull(session: Json, state: Json, move: Callable, act: Callable, auth: Callable) -> None:
        """Continue from the measured assembly without resetting the solver."""
        if not control:
            session["assembly"] = A["assess"](dict(session, protocol_completed=True), job)
        session["baseline"] = state
        allowed = {frozenset(pair) for pair in state["contact_pairs"]}
        for surface in ("right_x-1", "right_x1", "bed_deck"):
            allowed.add(frozenset(("spacer", surface)))
        for part in job["parts"]:
            allowed.add(frozenset(("spacer", part + "_jaw")))
            allowed.add(frozenset((part + "_key", "right_x1")))
        move(spec["pull_tcp_scene_m"], allowed)
        act(dict(auth(), op="wait", seconds=spec["dwell_s"]))

    session = G["run"](
        binary,
        root,
        job,
        measure=A["measure"],
        catalog=catalog,
        destination=A["destination"],
        load_test=pull,
    )
    raw = json.dumps(session, allow_nan=False).encode()
    (root / "session.json.gz").write_bytes(gzip.compress(raw, compresslevel=1, mtime=0))
    report: Json = {
        "configuration_sha256": job["configuration_sha256"],
        "session_sha256": digest(raw),
        "order_sha256": digest((root / "order.json").read_bytes()),
        "available_as_tool": False,
        "assembly": session.get("assembly"),
        "status": "inconclusive",
    }
    report["replay"] = G["P8"]["REPLAY"](binary, root / "fixture", session)
    if report["replay"]["passed"]:
        report.update(score(session, job))
        if report["status"] == "passed":
            # An interrupted trace must never qualify the fixture.
            frames = load_events(session)[1]["result"]["recorded_observations"]
            middle = len(frames) // 2
            removed = frames.pop(middle)
            report["missing_sample_check"] = score(session, job)["status"]
            frames.insert(middle, removed)
    save(root / "report.json", report)
    return report


def reading(sample: Json, job: Json, reference: list[float], stop: str | None, part: str = "blank") -> Json:
    """Derive horizontal cable force from observed endpoints and the pinned spring law."""
    spec = job["load"]
    geom = "spacer"
    if part != "blank":
        line = job["batch"]["stock"][part]
        spec = dict(
            spec,
            guide_mjcf_m=line["guide_mjcf_m"],
            return_site_mjcf_m=line["return_site_mjcf_m"],
            slack_length_m=line["slack_length_m"],
        )
        geom = part + "_face"
    x, y, z = spec["guide_mjcf_m"]
    guide = [x, z, -y]
    point = position(sample, part)
    segment = math.dist(point, guide)
    end = guide
    length = segment
    if "return_site_mjcf_m" in spec:
        u, v, w = spec["return_site_mjcf_m"]
        end = [u, w, -v]
        length += math.dist(guide, end)
    length += math.dist(EVAL["vector"](sample["tcp_scene_m"]), end)
    tension = max(0, length - spec["slack_length_m"]) * spec["stiffness_n_m"]
    q = [EVAL["number"](v) for v in sample["objects"][part]["rotation_scene_xyzw"]]
    if len(q) != 4 or abs(math.hypot(*q) - 1) > 1e-6 or segment == 0:
        raise ValueError("Invalid workpiece pose")
    pairs = sample["contact_pairs"]
    forces = sample["contact_pair_force_n"]
    contacts = {frozenset(pair): EVAL["number"](force) for pair, force in zip(pairs, forces, strict=True)}
    if len(contacts) != len(pairs) or any(len(k) != 2 or v < 0 for k, v in contacts.items()):
        raise ValueError("Invalid contact evidence")
    return {
        "time_s": sample["time_s"],
        "x_displacement_m": point[0] - reference[0],
        "x_error_m": abs(point[0] - position(sample, job["base"]["id"])[0]),
        "height_error_m": abs(point[1] - reference[1]),
        "angle_deg": 2 * math.degrees(math.acos(min(1, abs(q[3] - q[0]) / math.sqrt(2)))),
        "load_x_n": tension * (x - point[0]) / segment,
        "land_support_n": contacts.get(frozenset(("land", geom)), 0),
        "jaw_contact_n": contacts.get(frozenset((geom, f"{stop}_jaw")), 0),
        "deck_support_n": contacts.get(frozenset(("bed_deck", f"{stop}_key")), 0),
    }


def assess_hold(
    samples: list[Json], baseline: Json, job: Json, stop: str | None, part: str = "blank"
) -> Json:
    """Apply identical measured acceptance criteria to verification and production."""
    spec = job["load"]
    reference = position(baseline, part)
    if abs(samples[-1]["time_s"] - samples[0]["time_s"] - spec["dwell_s"]) > 1e-8:
        raise ValueError("Incomplete hold")
    rows = []
    previous = baseline["identity"]
    for s in samples:
        current = s["identity"]
        if (
            s["source"] != "simulated_feedback"
            or current["runtime_revision"] <= previous["runtime_revision"]
            or current["configuration_sha256"] != job["configuration_sha256"]
            or any(current[k] != previous[k] for k in ("epoch", "scene_revision"))
            or s["objects"][part]["source_digest"] != baseline["objects"][part]["source_digest"]
        ):
            raise ValueError("Changed load evidence identity")
        previous = current
        if rows and not 0 < s["time_s"] - rows[-1]["time_s"] <= spec["max_interval_s"]:
            raise ValueError("Missing load sample")
        rows.append(reading(s, job, reference, stop, part))
    ranges = {key: [min(r[key] for r in rows), max(r[key] for r in rows)] for key in rows[0]}
    failures = [
        key for key in ("x_error_m", "height_error_m", "angle_deg") if ranges[key][1] > spec["max_" + key]
    ]
    failures.extend(
        key
        for key in ("jaw_contact_n", "land_support_n", "deck_support_n")
        if ranges[key][0] < spec["min_" + key]
    )
    low, high = spec["load_x_n"]
    in_band = low <= ranges["load_x_n"][0] and ranges["load_x_n"][1] <= high
    status = "passed" if in_band else "inconclusive"
    if failures and (in_band or "x_error_m" in failures):
        status = "failed"
    return {
        "status": status,
        "start": baseline["identity"],
        "end": samples[-1]["identity"],
        "loaded_stop": stop,
        "samples": len(rows),
        "ranges": ranges,
        "load_in_band": in_band,
        "violations": failures,
    }


def score(session: Json, job: Json) -> Json:
    """Require complete measurements before classifying physical failures."""
    try:
        if not session["protocol_completed"] or session["trace"]["terminal"] or session.get("final_error"):
            raise ValueError(session.get("failure") or "Incomplete trial")
        spec = job["load"]
        history = EVAL["samples"](session)
        if history[0]["identity"]["configuration_sha256"] != job["configuration_sha256"]:
            raise ValueError("Wrong package")
        baseline = session["baseline"]
        if baseline not in history:
            raise ValueError("Unknown starting state")
        stock, slots = A["measure"](baseline, job)
        seated = [p for p in job["parts"] if p not in stock]
        stop = next((p for p, s in zip(seated, slots, strict=True) if s == "right"), None)
        reference = position(baseline, "blank")
        initial = reading(baseline, job, reference, stop)
        if (
            initial["load_x_n"]
            or initial["x_error_m"] > 0.0001
            or initial["land_support_n"] < spec["min_land_support_n"]
        ):
            raise ValueError("Invalid unloaded reference")
        move, wait = load_events(session)
        if (
            move["command"]["op"] != "move_end_effector"
            or move["command"]["position_scene_m"] != spec["pull_tcp_scene_m"]
            or wait["command"]["op"] != "wait"
        ):
            raise ValueError("Missing pull or dwell")
        samples = [move["result"]["observation"], *wait["result"]["recorded_observations"]]
        if (
            samples[-1] != history[-1]
            or samples[0]["time_s"] <= baseline["time_s"]
            or abs(samples[-1]["time_s"] - samples[0]["time_s"] - spec["dwell_s"]) > 1e-8
        ):
            raise ValueError("Incomplete load interval")
        return assess_hold(samples, baseline, job, stop)
    except (ValueError, KeyError, IndexError, TypeError, StopIteration) as error:
        return {"status": "inconclusive", "error": str(error)}


def main() -> None:
    """Publish both runs and require a discriminating, replayable result."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--batch", type=Path)
    parser.add_argument("--tooling", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    batch = json.loads(args.batch.read_text()) if args.batch else None
    if args.tooling:
        if not batch:
            parser.error("--tooling requires --batch")
        batch["tooling"] = json.loads(args.tooling.read_text())
    nominal = run(args.binary, args.output / "assembled", False, batch)
    control = run(args.binary, args.output / "missing-right", True, batch)
    passed = (
        nominal["status"] == "passed"
        and nominal.get("missing_sample_check") == "inconclusive"
        and control["status"] == "failed"
        and control["loaded_stop"] is None
        and "x_error_m" in control["violations"]
        and nominal["configuration_sha256"] == control["configuration_sha256"]
    )
    save(
        args.output / "verification.json",
        {
            "simulation_only": True,
            "available_as_tool": False,
            "verification_passed": passed,
            "protocol": json.loads(LOAD.read_text()),
            "assembled": nominal,
            "missing_right": control,
        },
    )
    if not passed:
        raise SystemExit("Verification incomplete or unsuccessful. Inspect both reports.")
    print("Verified +X alignment in simulation. No tool registered.")


if __name__ == "__main__":
    main()
