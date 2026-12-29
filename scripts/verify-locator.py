"""Apply a physical alignment load in the uninterrupted P11.1 simulation."""

from __future__ import annotations

import argparse
import gzip
import json
import math
import os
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
    try:
        result = score(binary, root, session)
        if result["status"] == "passed":
            # Keep the P11 stock reconciliation separate from the physical verdict.
            session["assembly"] = inventory_report(session, job)
    finally:
        raw = json.dumps(session, allow_nan=False).encode()
        (root / "session.json.gz").write_bytes(gzip.compress(raw, compresslevel=1, mtime=0))
    report: Json = {
        "configuration_sha256": job["configuration_sha256"],
        "session_sha256": digest(raw),
        "order_sha256": digest((root / "order.json").read_bytes()),
        "available_as_tool": False,
        "assembly": session.get("assembly"),
        **result,
    }
    if report["status"] == "passed":
        # A recorded trace with an interior hole must fail full native replay.
        frames = load_events(session)[1]["result"]["recorded_observations"]
        middle = len(frames) // 2
        removed = frames.pop(middle)
        try:
            interrupted = score(binary, root, session)
            report["missing_sample_check"] = interrupted["status"]
            report["missing_sample_replay"] = interrupted["replay"]
        finally:
            frames.insert(middle, removed)
    save(root / "report.json", report)
    return report


def reading(sample: Json, job: Json, reference: list[float], stop: str | None, part: str) -> Json:
    """Derive horizontal cable force from observed endpoints and the pinned spring law."""
    spec = job["load"]
    line = job["batch"]["stock"][part]
    geom = part + "_face"
    x, y, z = line["guide_mjcf_m"]
    guide = [x, z, -y]
    point = position(sample, part)
    segment = math.dist(point, guide)
    u, v, w = line["return_site_mjcf_m"]
    end = [u, w, -v]
    length = segment + math.dist(guide, end) + math.dist(EVAL["vector"](sample["tcp_scene_m"]), end)
    tension = max(0, length - line["slack_length_m"]) * spec["stiffness_n_m"]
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


def assess_hold(samples: list[Json], baseline: Json, job: Json, stop: str | None, part: str) -> Json:
    """Measure subsequent production pulls on the separate return pulleys."""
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


def inventory_report(session: Json, job: Json) -> Json:
    """Reconcile the P11 decisions against observations up to the start of the pull."""
    move, _ = load_events(session)
    timeline = session["trace"]["timeline"]
    before = timeline[:timeline.index(move)]
    return A["assess"](
        dict(session, trace=dict(session["trace"], timeline=before), final_state=None), job
    )


def score(binary: Path, folder: Path, session: Json) -> Json:
    """Compare the full trace and request the proof from the same live Rust owner."""
    proof: Json = {}

    def read_proof(call: Callable[[Json], Json]) -> None:
        """Only the native runtime can supply observations and the verdict."""
        reply = call({"op": "locator_evidence"})
        if not reply["ok"]:
            raise ValueError(reply["error"])
        proof.update(reply["result"])

    replay = G["P8"]["REPLAY"](binary, folder / "fixture", session, locator=True, after_replay=read_proof)
    if (
        not replay["passed"]
        or not session["protocol_completed"]
        or session["trace"]["terminal"]
        or session.get("final_error")
    ):
        return {
            "status": "inconclusive",
            "replay": replay,
            "error": replay.get("error", "Incomplete trial"),
        }
    if proof.get("status") != "inconclusive" and (
        proof["start"] != session["baseline"]["identity"]
        or session["baseline"] not in (
            event.get("result", {}).get("observation") for event in session["trace"]["timeline"]
        )
        or proof["end"] != session["final_state"]["observation"]["identity"]
    ):
        return {
            "status": "inconclusive",
            "replay": replay,
            "error": "Wrong proof interval",
        }
    return {**proof, "replay": replay}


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
        and nominal["assembly_evidence"]["all_seated"]
        and not nominal["missing_sample_replay"]["passed"]
        and "recorded_observations: lengths differ" in nominal["missing_sample_replay"]["error"]
        and nominal.get("missing_sample_check") == "inconclusive"
        and control["status"] == "failed"
        and control["loaded_stop"] is None
        and "x_error_m" in control["violations"]
        and nominal["order_sha256"] == control["order_sha256"]
        and nominal["configuration_sha256"] == control["configuration_sha256"]
    )
    save(
        args.output / "verification.json",
        {
            "simulation_only": True,
            "available_as_tool": False,
            "verification_passed": passed,
            "rust_revision": os.environ.get("GITHUB_SHA"),
            "model_sha256": digest((args.output / "assembled/fixture/model.xml").read_bytes()),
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
