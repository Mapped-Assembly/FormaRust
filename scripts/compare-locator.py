"""Run a matched physical removal and restoration experiment for Golden Epic #86."""

from __future__ import annotations

import argparse
import gzip
import json
import math
import runpy
from collections.abc import Callable
from pathlib import Path

from embodied_p8 import HERE, Json, digest, save

P = runpy.run_path(str(HERE / "produce-spacers.py"))
V = P["V"]
position = P["position"]
REPLAY = runpy.run_path(str(HERE / "replay-embodied-session.py"))
ARMS = ("present", "removed", "restored")


def trial(call: Callable, arm: str, job: Json, cert: Json, assembly: Json, events: list[Json], *, first_only: bool = False) -> None:
    """Manipulate the same stop bodies, then apply the fixed actuator program."""
    state = call({"op": "observe"})["result"]["observation"]
    if state["identity"] != cert["identity"]:
        raise ValueError("Unexpected trial origin")

    def act(op: str, action_id: str = "", **params: object) -> Json:
        """Refresh revision and preserve receipts even on physical failure."""
        nonlocal state
        auth = {
            "epoch": state["identity"]["epoch"],
            "expected_revision": state["identity"]["runtime_revision"],
        }
        cmd = {"op": op, "record_observations": True, **params}
        if action_id:
            cmd["action"] = dict(
                auth,
                request_id=f"experiment-{len(events)}",
                action_id=action_id,
                parameters={"position": 0} if action_id == "close_gripper" else {},
            )
        else:
            cmd.update(auth)
        reply = call(cmd)
        result = reply.get("result") or {}
        events.append({"command": cmd, "result": result, "error": reply.get("error")})
        if not reply["ok"]:
            raise ValueError(reply["error"])
        if action_id and (
            not result["feedback_valid"]
            or result["receipt"]["status"] != "completed"
            or (op == "move_end_effector" and not result["cartesian_verified"])
        ):
            raise ValueError(f"Incomplete motion {len(events)}")
        state = result["observation"]
        return result

    def move(target: list[float]) -> Json:
        """Drive the native gantry to a scene point."""
        return act("move_end_effector", "arm_joints", position_scene_m=target, tool_z_scene=None)

    def transfer(name: str, restore: bool) -> None:
        """Lift a measured stop to clearance, carry and release at its original station."""
        part = assembly["components"][name]
        start = position(state, name)
        socket = V["A"]["seat"](state, job, part["socket"])
        destination = socket if restore else part["source_scene_m"]
        height = socket[1] + job["lift_clearance_m"]
        move([start[0], height, start[2]])
        move(start)
        act("set_gripper", "close_gripper")
        move([start[0], height, start[2]])
        if (
            position(state, name)[1] - start[1] < 0.035
            or min(state["gripper_contact_force_n"][name]) < 0.01
        ):
            raise ValueError("Missing physical lift")
        move([destination[0], height, destination[2]])
        move(destination)
        act("set_gripper", "open_gripper")
        move([destination[0], height, destination[2]])
        act("wait", seconds=0.6)

    park = cert["parked_tcp_scene_m"]
    move(park)
    if arm != "present":
        for name in sorted(job["parts"], reverse=True):
            transfer(name, False)
        stock, occupied = V["A"]["measure"](state, job)
        if occupied or not all(stock.get(key) == 1 for key in job["parts"]):
            raise ValueError("Incomplete removal")
        if arm == "restored":
            for name in sorted(job["parts"]):
                transfer(name, True)
            if len(V["A"]["measure"](state, job)[1]) != len(job["parts"]):
                raise ValueError("Incomplete restoration")
        move(park)
    act("wait", seconds=0.6)
    for _, line in sorted(job["batch"]["stock"].items()):
        move(line["pull_tcp_scene_m"])
        act("wait", seconds=job["load"]["dwell_s"])
        move(park)
        if first_only:
            return


def score(events: list[Json], arm: str, job: Json, cert: Json, assembly: Json) -> Json:
    """Evaluate both products without treating missing locator contact as product failure."""
    batch = job["batch"]
    parts = sorted(batch["stock"])
    spec = job["load"]
    if len(parts) != 2 or len(events) < 8:
        raise ValueError("Incomplete comparison")
    program_events = events[-3 * len(parts) :]
    setup = events[: -len(program_events)]
    start = setup[-1]["result"]["observation"]
    before = events[0]["result"]["observation"]
    right = next(k for k, p in assembly["components"].items() if p["socket"] == "right")
    stops = {}
    for key, part in assembly["components"].items():
        if start["objects"][key]["source_digest"] != part["measured"]["source_digest"]:
            raise ValueError("Stop replaced")
        stops[key] = position(start, key)
        reference = (
            part["source_scene_m"] if arm == "removed" else V["A"]["seat"](start, job, part["socket"])
        )
        if math.dist(stops[key], reference) > job["acceptance"]["max_center_error_m"]:
            raise ValueError(f"Unmatched stop location: {key}")
    removal = None
    if arm != "present":
        # Each transfer ends with a settling interval. Inspect the last removal
        # before any restoration starts, independently of the number of moves.
        settled = [e["result"]["observation"] for e in setup if e["command"]["op"] == "wait"]
        removed = settled[len(stops) - 1]
        loose, occupied = V["A"]["measure"](removed, job)
        if occupied or not all(k in loose for k in stops):
            raise ValueError("No measured removal")
        removal = {
            "identity": removed["identity"],
            "stock": loose,
            "stops_scene_m": {k: position(removed, k) for k in stops},
        }
    sources = {k: position(start, k) for k in parts}
    for k in parts:
        if math.dist(sources[k], position(before, k)) > batch["max_idle_shift_m"]:
            raise ValueError("Intervention disturbed stock")
    results = {}
    baseline = start
    program = []
    for i, part in enumerate(parts):
        pull, hold, release = program_events[3 * i : 3 * i + 3]
        samples = [pull["result"]["observation"], *hold["result"]["recorded_observations"]]
        after = release["result"]["observation"]
        if samples[-1] != hold["result"]["observation"] or not hold["result"]["controls_maintained"]:
            raise ValueError("Incomplete measurements")
        program.append(
            [
                pull["command"]["position_scene_m"],
                hold["command"]["seconds"],
                release["command"]["position_scene_m"],
            ]
        )
        if program[-1] != [
            batch["stock"][part]["pull_tcp_scene_m"],
            spec["dwell_s"],
            cert["parked_tcp_scene_m"],
        ]:
            raise ValueError("Different production commands")
        initial = V["reading"](baseline, job, sources[part], right, part)
        if (
            initial["load_x_n"]
            or initial["x_error_m"] > batch["max_idle_shift_m"]
            or initial["land_support_n"] < spec["min_land_support_n"]
        ):
            raise ValueError("Unmatched starting stock")
        measured = V["assess_hold"](samples, baseline, job, right, part)
        ranges = measured["ranges"]
        # Keep fixture engagement as diagnostic evidence. A successful
        # alternative must be able to qualify without touching either stop.
        failures = [k for k in measured["violations"] if k not in ("jaw_contact_n", "deck_support_n")]
        if ranges["x_displacement_m"][0] < batch["min_alignment_shift_m"]:
            failures.append("insufficient travel")
        other = parts[1 - i]
        origin = position(baseline, other)
        if any(
            math.dist(position(s, other), origin) > batch["max_idle_shift_m"]
            or V["reading"](s, job, origin, right, other)["load_x_n"]
            for s in samples
        ):
            failures.append("idle spacer disturbed")
        if arm != "removed" and (
            max(P["inspection"](s, cert)["components"][right]["angle_deg"] for s in samples)
            > cert["max_angle_deg"]
        ):
            raise ValueError("Fixture drift")
        results[part] = {"hold": measured, "product_violations": failures, "releases": []}
        for name, product in results.items():
            row = V["reading"](after, job, sources[name], right, name)
            product["releases"].append(row)
            if (
                row["load_x_n"]
                or row["x_displacement_m"] < batch["min_alignment_shift_m"]
                or row["land_support_n"] < spec["min_land_support_n"]
                or any(row[k] > spec["max_" + k] for k in ("x_error_m", "angle_deg", "height_error_m"))
            ):
                product["product_violations"].append(f"release_after_{part}")
        baseline = after
    for product in results.values():
        product["outcome"] = (
            "failed"
            if product["product_violations"]
            else ("passed" if product["hold"]["load_in_band"] else "inconclusive")
        )
    return {
        "removal": removal,
        "start": start["identity"],
        "stops_scene_m": stops,
        "stock_scene_m": sources,
        "program": program,
        "products": results,
        "conforming": sum(p["outcome"] == "passed" for p in results.values()),
    }


def run(binary: Path, root: Path, out: Path, arm: str) -> Json:
    """Capture an intervention and replay its ordered native receipts from the initial package."""
    out.mkdir(parents=True, exist_ok=False)
    cert, session = P["REG"]["certify"](binary, root)
    folder = root / "assembled"
    job = json.loads((folder / "order.json").read_text())
    events: list[Json] = []
    result = REPLAY["replay"](
        binary,
        folder / "fixture",
        session,
        after_replay=lambda call: trial(call, arm, job, cert, session["assembly"], events),
    )
    raw = json.dumps(events, allow_nan=False).encode()
    (out / "trace.json.gz").write_bytes(gzip.compress(raw, compresslevel=1, mtime=0))
    report = {
        "arm": arm,
        "verification_replay": result,
        "verification_sha256": cert["verification_sha256"],
        "trace_sha256": digest(raw),
    }
    save(out / "run.json", report)
    if not result["passed"]:
        raise ValueError(result["error"])
    report.update(score(events, arm, job, cert, session["assembly"]))
    timeline = session["trace"]["timeline"]
    # Preserve the verifier’s final observation and the trial’s initial read.
    timeline.extend([{"command": {"op": "observe"}, "result": session["final_state"]}] * 2)
    del session["final_state"]
    timeline.extend(events)
    report["full_replay"] = REPLAY["replay"](binary, folder / "fixture", session)
    save(out / "run.json", report)
    if not report["full_replay"]["passed"]:
        raise ValueError(report["full_replay"]["error"])
    return report


def summarize(root: Path, out: Path) -> Json:
    """Check matching and classify physical outcomes separately from the tool catalog."""
    job = json.loads((root / "assembled/order.json").read_text())
    arms = {name: json.loads((out / name / "run.json").read_text()) for name in ARMS}
    ref = arms["present"]
    for name, a in arms.items():
        if (
            a["arm"] != name
            or not a["full_replay"]["passed"]
            or not a["verification_replay"]["passed"]
            or a["verification_sha256"] != digest((root / "verification.json").read_bytes())
            or a["program"] != ref["program"]
            or a["start"]["configuration_sha256"] != job["configuration_sha256"]
            or set(a["products"]) != set(job["batch"]["stock"])
            or any(
                math.dist(pt, a["stock_scene_m"][key]) > job["batch"]["max_idle_shift_m"]
                for key, pt in ref["stock_scene_m"].items()
            )
        ):
            raise ValueError(f"Unmatched {name} trial")
    controls = all(
        p["outcome"] == "passed" and p["hold"]["status"] == "passed"
        for name in ("present", "restored")
        for p in arms[name]["products"].values()
    )
    verdict = "inconclusive"
    if controls:
        outcomes = [p["outcome"] for p in arms["removed"]["products"].values()]
        if "failed" in outcomes:
            verdict = "removal_prevented_batch_completion"
        elif all(x == "passed" for x in outcomes):
            verdict = "batch_succeeded_without_stops"
    return {
        "simulation_only": True,
        "automatic_replacement": False,
        "seed": "deterministic, no random draws",
        "downstream_commands_per_arm": 6,
        "planner_calls": 0,
        "goal": job["batch"]["goal"],
        "limits": job["load"],
        "min_alignment_shift_m": job["batch"]["min_alignment_shift_m"],
        "max_idle_shift_m": job["batch"]["max_idle_shift_m"],
        "outcome": verdict,
        "arms": arms,
    }


def main() -> None:
    """Compare three independent native runs using the same P11.4 verification input."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("verification", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    for name in ARMS:
        run(args.binary, args.verification, args.output / name, name)
    report = summarize(args.verification, args.output)
    save(args.output / "comparison.json", report)
    if report["outcome"] == "inconclusive":
        raise SystemExit("Inconclusive comparison")
    print(report["outcome"])


if __name__ == "__main__":
    main()
