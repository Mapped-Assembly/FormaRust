"""Certify P11.2 evidence, then exercise the live native tooling registry."""

from __future__ import annotations

import argparse
import gzip
import json
import runpy
from collections.abc import Callable
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory

from embodied_p8 import HERE, Json, digest, save

VERIFY = runpy.run_path(str(HERE / "verify-locator.py"))
SESSION = runpy.run_path(str(HERE / "replay-embodied-session.py"))
REPLAY = SESSION["replay"]


def certify(binary: Path, root: Path) -> tuple[Json, Json]:
    """Check both raw trials before binding the tool to the replay endpoint."""
    raw = (root / "verification.json").read_bytes()
    record = json.loads(raw)
    protocol = json.loads(VERIFY["LOAD"].read_text())
    if (
        record["verification_passed"] is not True
        or record["simulation_only"] is not True
        or record["protocol"] != protocol
    ):
        raise ValueError("Unverified or changed protocol")
    for key in ("missing_right", "assembled"):
        report = record[key]
        folder = root / key.replace("_", "-")
        order = (folder / "order.json").read_bytes()
        trace = gzip.decompress((folder / "session.json.gz").read_bytes())
        job = json.loads(order)
        session = json.loads(trace)
        if (
            digest(trace) != report["session_sha256"]
            or digest(order) != report["order_sha256"]
            or job["load"] != protocol
            or report["replay"]["passed"] is not True
            or job["configuration_sha256"] != record["assembled"]["configuration_sha256"]
        ):
            raise ValueError("Unpinned evidence")
        # Rebuild the package from the declared fixture instead of trusting a
        # self-consistent report that loosened the order or changed the cable.
        with TemporaryDirectory() as work:
            fresh = Path(work)
            fixture = VERIFY["A"]
            expected = fixture["prepare"](fresh, fixture["ORDER"], protocol, deepcopy(job.get("batch")))
            if (
                job != expected
                or report["order_sha256"] != record["assembled"]["order_sha256"]
                or digest((folder / "fixture/model.xml").read_bytes()) != record["model_sha256"]
                or any(
                    file.read_bytes() != (folder / "fixture" / file.name).read_bytes()
                    for file in (fresh / "fixture").iterdir()
                )
            ):
                raise ValueError("Changed locator package")
        scored = VERIFY["score"](binary, folder, session)
        SESSION["compare"]({k: report[k] for k in scored}, scored, "verification")
        if key == "missing_right" and (
            scored["status"] != "failed"
            or scored["loaded_stop"] is not None
            or "x_error_m" not in scored["violations"]
        ):
            raise ValueError("Ineffective control")
    if (
        scored["status"] != "passed"
        or not scored["assembly_evidence"]["all_seated"]
        or report["missing_sample_replay"]["passed"]
        or report["missing_sample_check"] != "inconclusive"
        or report["assembly"] != session["assembly"]
        or session["assembly"] != VERIFY["inventory_report"](session, job)
        or report["assembly"]["identity"] != scored["start"]
    ):
        raise ValueError("Incomplete assembly or load evidence")
    measured = scored["assembly_evidence"]
    parts = {job["base"]["id"]: dict(measured["bed"])}
    for part, data in job["parts"].items():
        held = measured["components"][part]
        previous = report["assembly"]["components"][part]
        SESSION["compare"](held["measured"], previous["measured"], part)
        if (
            held["socket"] != previous["socket"]
            or previous["source_scene_m"]
            != session["initial"]["observation"]["objects"][part]["body_origin_scene_m"]
        ):
            raise ValueError("Assembly disagrees with canonical observations")
        parts[part] = dict(
            held["measured"],
            support=sorted(["bed_deck", data["support_geom"]]),
        )
    instance = job["id"]
    limits = {
        "direction": "+X",
        "load_x_n": protocol["load_x_n"],
        "dwell_s": protocol["dwell_s"],
        "max_angle_deg": protocol["max_angle_deg"],
        "max_x_error_m": protocol["max_x_error_m"],
        "max_height_error_m": protocol["max_height_error_m"],
        "blank_mass_kg": protocol["blank_mass_kg"],
        "size_m": [
            job["downstream"]["blank_width_m"],
            protocol["blank_length_m"],
            job["downstream"]["blank_height_m"],
        ],
    }
    return {
        "instance": instance,
        "identity": scored["end"],
        "verification_sha256": digest(raw),
        "components": parts,
        "min_support_n": protocol["min_deck_support_n"],
        "max_shift_m": job["join"]["clearance_per_side_m"] + job["acceptance"]["max_center_error_m"],
        "max_angle_deg": job["acceptance"]["max_angle_deg"],
        "parked_tcp_scene_m": [0.12, 0.12, 0],
        "limits": limits,
        "operation": {
            "id": "align-spacer",
            "machine": job["machine"],
            "inputs": {"blank": 1},
            "tools": {instance: 1},
            "outputs": {"aligned": 1},
        },
    }, session


def exercise(call: Callable, cert: Json, events: Json) -> None:
    """Require exclusivity, measured release, compatible planning and irreversible invalidation."""
    state = call({"op": "observe"})["result"]["observation"]
    if state["identity"] != cert["identity"]:
        raise ValueError("Replay endpoint changed")
    order = {
        "stock": {"blank": 1},
        "goal": {"aligned": 1},
        "machines": [cert["operation"]["machine"]],
        "operations": [],
        "state_limit": 16,
    }
    request = {"order": order, "limits": cert["limits"]}
    pin = {"verification_sha256": cert["verification_sha256"]}

    def auth() -> Json:
        """Use the latest measured revision."""
        return {
            "epoch": state["identity"]["epoch"],
            "expected_revision": state["identity"]["runtime_revision"],
        }

    def check(name: str, action: str, reject: bool = False, **params: object) -> Json:
        """Record outcomes without persisting live lease tokens."""
        reply = call({"op": "tooling", "action": action, **auth(), **params})
        if reply["ok"] == reject:
            raise ValueError(f"Unexpected {name}: {reply.get('error')}")
        result = reply.get("result", {})
        events[name] = reply.get("error") or {k: v for k, v in result.items() if k != "lease"}
        return result

    check("before_registration", "reserve", True, **request)
    check("wrong_record", "register", True, verification_sha256="0" * 64)
    check("stale_revision", "register", True, expected_revision=0, **pin)
    lease = check("registered", "register", **pin)["lease"]
    check("duplicate", "register", True, **pin)
    check("still_loaded", "release", True, lease=lease)
    move = {
        "op": "move_end_effector",
        "lease": lease,
        "position_scene_m": cert["parked_tcp_scene_m"],
        "tool_z_scene": None,
        "action": dict(auth(), action_id="arm_joints", request_id="unload", parameters={}),
    }
    if call(dict(move, lease="wrong"))["ok"]:
        raise ValueError("Unowned motion accepted")
    result = call(move)["result"]
    if result["receipt"]["status"] != "completed" or not result["feedback_valid"]:
        raise ValueError("Failed to remove load")
    state = call({"op": "observe"})["result"]["observation"]
    events["parked"] = {
        "identity": state["identity"],
        "tcp_scene_m": state["tcp_scene_m"],
        "contacts": state["contact_pairs"],
        "forces_n": state["contact_pair_force_n"],
    }
    check("unloaded", "release", lease=lease)
    check("incompatible", "reserve", True, order=order, limits=dict(cert["limits"], direction="-X"))
    check(
        "duplicate_stock",
        "plan",
        True,
        order=dict(order, stock={cert["instance"]: 1}),
        limits=cert["limits"],
    )
    proposal = check("selected", "reserve", **request)
    if proposal["decision"]["expected"] != {cert["instance"]: 1, "aligned": 1}:
        raise ValueError("Fixture consumed or duplicated")
    check("busy", "reserve", True, **request)
    check("old_lease", "release", True, lease=lease)
    check("released", "release", lease=proposal["lease"])
    if not check("reusable", "plan", **request)["available"]:
        raise ValueError("Release lost the fixture")
    check("damage", "invalidate")
    check("after_damage", "reserve", True, **request)
    check("reregister", "register", True, **pin)


def main() -> None:
    """Replay into a single service and run the resource lifecycle checks."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("verification", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    cert, session = certify(args.binary, args.verification)
    args.output.mkdir(parents=True, exist_ok=False)
    path = args.output / "certificate.json"
    save(path, cert)
    events: Json = {}
    replay = REPLAY(
        args.binary,
        args.verification / "assembled/fixture",
        session,
        certificate=path,
        after_replay=lambda call: exercise(call, cert, events),
    )
    save(
        args.output / "registration.json",
        {"simulation_only": True, "certificate": cert, "events": events, "replay": replay},
    )
    if not replay["passed"]:
        raise SystemExit(replay["error"])
    print("Verified tool lifecycle passed. No production batch executed.")


if __name__ == "__main__":
    main()
