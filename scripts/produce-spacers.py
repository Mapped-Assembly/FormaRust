"""Run two independently scored spacer alignments in the verified native scene."""

from __future__ import annotations

import argparse
import gzip
import json
import math
import runpy
from collections.abc import Callable
from pathlib import Path

import bridge_tooling
from embodied_p8 import HERE, Json, digest, save

REG = runpy.run_path(str(HERE / "register-locator.py"))
V = REG["VERIFY"]
position = V["position"]


def inspection(state: Json, cert: Json) -> Json:
    """Compare each physical component against its original assembled pose."""
    result = {}
    for name, ref in cert["components"].items():
        obj = state["objects"][name]
        if obj["source_digest"] != ref["source_digest"]:
            raise ValueError("Replaced component")
        shift = math.dist(position(state, name), ref["body_origin_scene_m"])
        dot = sum(
            a * b for a, b in zip(obj["rotation_scene_xyzw"], ref["rotation_scene_xyzw"], strict=True)
        )
        angle = 2 * math.degrees(math.acos(min(1, abs(dot))))
        result[name] = {"shift_m": shift, "angle_deg": angle}
        if "support" in ref:
            result[name]["support_n"] = state["contact_pair_force_n"][
                state["contact_pairs"].index(ref["support"])
            ]
    return {"identity": state["identity"], "components": result}


def produce(call: Callable, cert: Json, job: Json, report: Json, trace: list[Json]) -> None:
    """Commit one measured product at a time and replan from reconciled inventory."""

    def command(cmd: Json) -> Json:
        """Record native evidence, stripping lease secrets."""
        reply = call(cmd)
        result = reply.get("result") or {}
        trace.append(
            {
                "command": {k: v for k, v in cmd.items() if k != "lease"},
                "result": {k: v for k, v in result.items() if k != "lease"},
                "error": reply.get("error"),
            }
        )
        if not reply["ok"]:
            raise ValueError(f"{cmd['op']}: {reply['error']}")
        return result

    state = command({"op": "observe"})["observation"]
    if state["identity"] != cert["identity"]:
        raise ValueError("Wrong verified endpoint")

    def auth() -> Json:
        """Bind the next command to current native feedback."""
        return {
            "epoch": state["identity"]["epoch"],
            "expected_revision": state["identity"]["runtime_revision"],
        }

    def tools(action: str, **values: object) -> Json:
        """Ask the live Rust registry for a revision-checked transition."""
        return command(dict(auth(), op="tooling", action=action, **values))

    def move(point: list[float]) -> None:
        """Apply a leased Cartesian action with measured completion."""
        nonlocal state
        result = command(
            {
                "op": "move_end_effector",
                "position_scene_m": point,
                "lease": lease,
                "tool_z_scene": None,
                "record_observations": True,
                "action": dict(
                    auth(), action_id="arm_joints", parameters={}, request_id=f"batch-{len(trace)}"
                ),
            }
        )
        if (
            not result["cartesian_verified"]
            or not result["feedback_valid"]
            or result["receipt"]["status"] != "completed"
        ):
            raise ValueError("Incomplete physical motion")
        state = result["observation"]

    def grip(close: bool) -> None:
        """Use the same leased, force-gated gantry gripper."""
        nonlocal state
        action = dict(
            auth(),
            action_id="close_gripper" if close else "open_gripper",
            request_id=f"batch-{len(trace)}",
            parameters={"position": 0} if close else {},
        )
        result = command(
            {"op": "set_gripper", "lease": lease, "action": action, "record_observations": True}
        )
        if not result["feedback_valid"] or result["receipt"]["status"] != "completed":
            raise ValueError("Incomplete grip")
        state = result["observation"]

    def wait(seconds: float) -> list[Json]:
        """Hold the current controls and collect native measurements."""
        nonlocal state
        hold = command(dict(auth(), op="wait", lease=lease, record_observations=True, seconds=seconds))
        samples = [state, *hold["recorded_observations"]]
        state = hold["observation"]
        if samples[-1] != state or not hold["controls_maintained"]:
            raise ValueError("Incomplete hold")
        return samples

    def unload() -> Json:
        """Relax the spring and inspect before surrendering exclusive use."""
        move(cert["parked_tcp_scene_m"])
        measured = inspection(state, cert)
        tools("release", lease=lease)
        return measured

    batch = job["batch"]
    lease = tools("register", verification_sha256=cert["verification_sha256"])["lease"]
    report["initial"] = unload()
    stock = batch["stock"]
    if len(stock) != 2 or len({state["objects"][k]["source_digest"] for k in stock}) != 2:
        raise ValueError("Expected two distinct blanks")
    sources = {name: position(state, name) for name in stock}
    remaining = set(stock)
    finished = set()
    stop = next(
        key
        for key, p in cert["components"].items()
        if p.get("support") and p["body_origin_scene_m"][0] > position(state, job["base"]["id"])[0]
    )
    tooling = batch.get("tooling")
    inventory = {"blank": len(stock)}
    if tooling:
        inventory.update(rail=1, weight=1)
        report["tooling"] = {
            "parts": {k: state["objects"][k]["source_digest"] for k in ("bridge", "proof")}
        }
    while True:
        order = {
            "stock": inventory,
            "goal": tooling["goal"] if tooling else batch["goal"],
            "machines": [job["machine"]],
            "operations": [],
            "state_limit": 32,
        }
        request = {"order": order, "limits": cert["limits"]}
        if tooling and len(remaining) in (2, 0) and "rail" in inventory:
            # Projected stock alone must never authorize using an absent physical tool.
            claimed = (
                {"aligned": 2, "rail": 1, "weight": 1}
                if remaining
                else {"assembled-bridge": 1, "weight": 1}
            )
            attempted = dict(
                auth(),
                op="tooling",
                action="reserve",
                order=dict(order, stock=claimed),
                limits=cert["limits"],
            )
            reply = call(attempted)
            if reply["ok"] or "No compatible free tool" not in reply["error"]:
                raise ValueError("Unmeasured tooling prerequisite was not rejected")
            trace.append({"command": attempted, "error": reply["error"]})
            report["tooling"].setdefault("rejected_claims", []).append(claimed)
        plan = tools("plan", **request)["decision"]
        if plan["status"] == "complete":
            if remaining or len(finished) != 2:
                raise ValueError("Unreconciled final inventory")
            report["final_stock"] = {**inventory, cert["instance"]: 1}
            return
        if plan["status"] != "proposed":
            raise ValueError("No viable batch")
        selected = tools("reserve", **request)
        if selected["decision"] != plan:
            raise ValueError("Reservation differs from plan")
        lease = selected["lease"]
        operation = plan["route"][0]
        if operation != cert["operation"]["id"]:
            if not tooling or remaining:
                raise ValueError("Unverified supports")
            stage = {"stock_before": inventory, "plan": plan}
            report["tooling"][operation] = stage
            bridge_tooling.execute(operation, job, report["tooling"], lambda: state, move, grip, wait)
            stage["inspection"] = unload()
            inventory = {
                "weight": 1,
                ("assembled-bridge" if operation == "seat-bridge" else "proof-tested-bridge"): 1,
            }
            if plan["expected"] != {**inventory, cert["instance"]: 1}:
                raise ValueError("Tool inventory mismatch")
            continue
        part = min(remaining)
        baseline = state
        ref = position(baseline, part)
        initial = V["reading"](state, job, ref, stop, part)
        if (
            initial["load_x_n"]
            or initial["x_error_m"] > batch["max_idle_shift_m"]
            or initial["jaw_contact_n"]
            or initial["land_support_n"] < job["load"]["min_land_support_n"]
        ):
            raise ValueError("Unavailable blank")
        cycle = {
            "input": part,
            "source_digest": state["objects"][part]["source_digest"],
            "plan": plan,
            "stock_before": inventory,
        }
        report["cycles"].append(cycle)
        move(stock[part]["pull_tcp_scene_m"])
        cycle["loaded_fixture"] = inspection(state, cert)
        samples = wait(job["load"]["dwell_s"])
        measurement = V["assess_hold"](samples, baseline, job, stop, part)
        cycle["measurement"] = measurement
        cycle["peak_stop_angle_deg"] = max(
            inspection(s, cert)["components"][stop]["angle_deg"] for s in samples
        )
        if cycle["peak_stop_angle_deg"] > cert["max_angle_deg"]:
            raise ValueError("Excessive stop rotation")
        for other in set(stock) - {part}:
            origin = position(baseline, other)
            if any(
                math.dist(position(s, other), origin) > batch["max_idle_shift_m"]
                or V["reading"](s, job, origin, stop, other)["load_x_n"]
                for s in samples
            ):
                raise ValueError("Unselected product disturbed")
        if (
            measurement["status"] != "passed"
            or measurement["ranges"]["x_displacement_m"][0] < batch["min_alignment_shift_m"]
        ):
            raise ValueError("Nonconforming alignment")
        cycle["inspection"] = unload()
        # Previously accepted pieces must still be aligned after unloading each new one.
        cycle["released_products"] = {}
        for name in sorted(finished | {part}):
            row = V["reading"](state, job, sources[name], stop, name)
            if (
                row["load_x_n"]
                or row["x_displacement_m"] < batch["min_alignment_shift_m"]
                or row["land_support_n"] < job["load"]["min_land_support_n"]
                or any(
                    row[k] > job["load"]["max_" + k] for k in ("x_error_m", "height_error_m", "angle_deg")
                )
            ):
                raise ValueError("Alignment lost on release")
            cycle["released_products"][name] = row
        remaining.remove(part)
        finished.add(part)
        expected = {cert["instance"]: 1, "aligned": len(finished)}
        if remaining:
            expected["blank"] = len(remaining)
        if tooling:
            expected.update(rail=1, weight=1)
        inventory = {k: v for k, v in expected.items() if k != cert["instance"]}
        if expected != plan["expected"]:
            raise ValueError("Inventory mismatch")
        cycle["output"] = part
        cycle["stock_after"] = expected


def main() -> None:
    """Replay the verified package into one process and retain the full downstream trace."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("verification", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--compare-trace", type=Path, help="Require matching commands and native results from a prior run"
    )
    args = parser.parse_args()
    cert, session = REG["certify"](args.binary, args.verification)
    args.output.mkdir(parents=True, exist_ok=False)
    root = args.verification / "assembled"
    job = json.loads((root / "order.json").read_text())
    if "tooling" in job["batch"]:
        bridge_tooling.bind(cert, job)
    path = args.output / "certificate.json"
    save(path, cert)
    report: Json = {
        "simulation_only": True,
        "instance": cert["instance"],
        "verification_sha256": cert["verification_sha256"],
        "goal": job["batch"].get("tooling", job["batch"])["goal"],
        "limits": cert["limits"],
        "cycles": [],
    }
    trace: list[Json] = []
    replay = REG["REPLAY"](
        args.binary,
        root / "fixture",
        session,
        certificate=path,
        after_replay=lambda call: produce(call, cert, job, report, trace),
    )
    raw = json.dumps(trace, allow_nan=False).encode()
    (args.output / "production.json.gz").write_bytes(gzip.compress(raw, compresslevel=1, mtime=0))
    report.update(verification_replay=replay, trace_sha256=digest(raw))
    report["passed"] = replay["passed"]
    if replay["passed"] and args.compare_trace:
        prior = gzip.decompress(args.compare_trace.read_bytes())
        try:
            runpy.run_path(str(HERE / "replay-embodied-session.py"))["compare"](json.loads(prior), trace)
            report["repeat"] = {"prior_trace_sha256": digest(prior), "commands_matched": len(trace)}
        except ValueError as error:
            report.update(passed=False, comparison_error=str(error))
    save(args.output / "batch.json", report)
    if "comparison_error" in report:
        raise SystemExit(report["comparison_error"])
    if not replay["passed"]:
        raise SystemExit(replay["error"])
    print(
        "Bridge assembled and proof-tested."
        if "tooling" in report
        else "Two measured spacer alignments passed."
    )


if __name__ == "__main__":
    main()
