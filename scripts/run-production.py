"""Assemble a modular deadweight with canonical native motion and measured stock."""

from __future__ import annotations

import argparse
import gzip
import itertools
import json
import math
import os
import runpy
import subprocess
import xml.etree.ElementTree as ET
from collections.abc import Callable
from pathlib import Path

from embodied_p8 import EVAL, HERE, Json, digest, prepare, save

P8 = runpy.run_path(str(HERE / "run-embodied-p8.py"))


def position(sample: Json, part: str) -> list[float]:
    """Read a finite body origin in scene meters."""
    return EVAL["vector"](sample["objects"][part]["body_origin_scene_m"])


def inventory(sample: Json, job: Json) -> tuple[Json, list[str]]:
    """Classify released stock by its measured support chain and plate reaction."""
    parts = job["parts"]
    pairs = {
        frozenset(pair): EVAL["number"](force)
        for pair, force in zip(sample["contact_pairs"], sample["contact_pair_force_n"], strict=True)
    }
    stack: list[str] = []
    plate = position(sample, "target")
    support = "target_geom"
    mass = 0
    for part in sorted(parts, key=lambda item: position(sample, item)[1]):
        geom = parts[part]["geom"]
        body = sample["objects"][part]
        if body["linear_speed_m_s"] > 0.01 or body["angular_speed_rad_s"] > 0.1:
            raise ValueError("Part still moving")
        if max(sample["gripper_contact_force_n"][part]) >= 0.01:
            raise ValueError("Gripper has not released stock")
        if pairs.get(frozenset((geom, "floor")), 0) > 0.01:
            continue
        if pairs.get(frozenset((geom, support)), 0) < 0.01:
            raise ValueError("Unsupported or ambiguous part")
        point = position(sample, part)
        if math.hypot(point[0] - plate[0], point[2] - plate[2]) > 0.006:
            raise ValueError("Off-center load")
        mass += parts[part]["grams"]
        stack.append(part)
        support = geom
    load = sum(force for pair, force in pairs.items() if "target_geom" in pair)
    if abs(load - mass * 9.81 / 1000) > 0.02:
        raise ValueError("Measured plate force disagrees with assembled mass")
    stock = {part: 1 for part in parts if part not in stack}
    if mass:
        stock["load_g"] = mass
    return stock, stack


def order(job: Json, stock: Json) -> Json:
    """Expose all available transfers without assigning any part to the goal."""
    return {
        "machines": [job["machine"]],
        "state_limit": 256,
        "stock": stock,
        "goal": {"load_g": job["grams"]},
        "operations": [
            {
                "id": part,
                "machine": job["machine"],
                "inputs": {part: 1},
                "outputs": {"load_g": data["grams"]},
            }
            for part, data in job["parts"].items()
        ],
    }


def stack_destination(
    state: Json, job: Json, operation: str, stack: list[str]
) -> tuple[str, list[float], str]:
    """Resolve the next weight transfer from the current support chain."""
    support = stack[-1] if stack else "target"
    base = position(state, support)
    half = job["parts"][support]["half_height_m"] if stack else job["plate_half_height_m"]
    surface = job["parts"][support]["geom"] if stack else "target_geom"
    return operation, [base[0], base[1] + half + job["parts"][operation]["half_height_m"], base[2]], surface


def run(
    binary: Path,
    folder: Path,
    job: Json,
    *,
    measure: Callable[[Json, Json], tuple[Json, list[str]]] = inventory,
    catalog: Callable[[Json, Json], Json] = order,
    load_test: Callable | None = None,
    batch: Callable | None = None,
    policy: Callable[[Json], Json] | None = None,
    action_limit: int | None = None,
    destination: Callable[[Json, Json, str, list[str]], tuple[str, list[float], str]] = stack_destination,
) -> Json:
    """Ask Rust for one batch at a time and reconcile against a fresh observation."""
    fixture = folder / "fixture"
    timeline: list[Json] = []
    decisions: list[Json] = []
    session: Json = {
        "protocol_completed": False,
        "decisions": decisions,
        "trace": {"timeline": timeline, "physical_calls": [], "terminal": False},
    }
    with subprocess.Popen(
        [
            str(binary),
            "interactive",
            str(fixture / "machine-package.json"),
            str(fixture / "observation.json"),
        ],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as child:
        assert child.stdout and child.stdin

        def call(command: Json) -> Json:
            """Capture the native protocol including rejected requests."""
            assert child.stdout and child.stdin
            child.stdin.write(json.dumps(command) + "\n")
            child.stdin.flush()
            reply = json.loads(child.stdout.readline())
            result = reply.get("result") or {}
            event = {"tool": command["op"], "command": command, "result": result}
            timeline.append(event)
            if not reply["ok"]:
                event["error"] = "runtime rejected request: " + json.dumps(
                    reply["error"], separators=(",", ":"), ensure_ascii=False
                )
                raise RuntimeError(event["error"])
            if command["op"] in ("move_end_effector", "set_gripper", "wait"):
                session["trace"]["physical_calls"].append(event)
                if result.get("status") == "faulted" or result.get("feedback_valid") is False:
                    session["trace"]["terminal"] = True
                    raise RuntimeError("Physical fault")
                if command["op"] != "wait" and result["receipt"]["status"] != "completed":
                    raise RuntimeError("Incomplete action")
            return result

        def auth() -> Json:
            """Bind a request to the last explicit observation."""
            ident = state["identity"]
            return {"epoch": ident["epoch"], "expected_revision": ident["runtime_revision"]}

        def act(command: Json) -> None:
            """Refresh feedback after every mutation."""
            nonlocal state
            call(dict(command, record_observations=True))
            state = call({"op": "observe"})["observation"]

        def grip(close: bool) -> None:
            """Invoke the fixture's declared jaw interface."""
            act(
                {
                    "op": "set_gripper",
                    "action": dict(
                        auth(),
                        request_id=f"grip-{len(timeline)}",
                        action_id="close_gripper" if close else "open_gripper",
                        parameters={"position": 0} if close else {},
                    ),
                }
            )

        def move(point: list[float], allowed: set[frozenset[str]]) -> None:
            """Preview the exact Cartesian endpoint and reject unrelated contact changes."""
            goal = dict(
                auth(), action_id=cartesian, parameters={}, position_scene_m=point, tool_z_scene=None
            )
            preview = call({"op": "check_trajectory_feasibility", "goal": goal})
            if (
                preview["status"]
                not in ("completed_without_observed_contact_changes", "completed_with_contact_changes")
                or not preview["contact_telemetry_complete"]
                or preview["contact_evidence_truncated"]
                or preview["predicted_grasp_loss"]
                or preview["receipt_status"] != "completed"
                or any(frozenset(c["geometry_pair"]) not in allowed for c in preview["contact_changes"])
            ):
                raise RuntimeError(f"Motion needs review: {preview['status']} at {point}")
            act(
                {
                    "op": "move_end_effector",
                    "position_scene_m": point,
                    "tool_z_scene": None,
                    "action": dict(
                        auth(), request_id=f"move-{len(timeline)}", action_id=cartesian, parameters={}
                    ),
                }
            )

        def transfer(operation: str, occupied: list[str]) -> None:
            """Resolve a planned placement before invoking the shared gantry primitive."""
            key, land, surface = destination(state, job, operation, occupied)
            part = job["parts"][key]
            source = position(state, key)
            travel = max(job.get("transit_height_m", 0), max(land[1], source[1]) + job["lift_clearance_m"])
            allowed = {frozenset(pair) for pair in state["contact_pairs"]}
            allowed.update(frozenset((pad, part["geom"])) for pad in ("pad_a", "pad_b"))
            for pad, surfaces in part.get("pad_contacts", {}).items():
                allowed.update(frozenset((pad, geom)) for geom in surfaces)
            grip(False)
            move([source[0], travel, source[2]], allowed)
            move(source, allowed)
            grip(True)
            for point in ([source[0], travel, source[2]], [land[0], travel, land[2]], land):
                if min(state["gripper_contact_force_n"][key]) < 0.01:
                    raise RuntimeError("Bilateral grasp lost")
                if point == land:
                    allowed.add(frozenset((surface, part.get("support_geom", part["geom"]))))
                move(point, allowed)
            grip(False)
            move([land[0], travel, land[2]], allowed)
            act(dict(auth(), op="wait", seconds=0.6))

        try:
            if not json.loads(child.stdout.readline())["ready"]:
                raise RuntimeError("Native service unavailable")
            session["initial"] = call({"op": "observe"})
            timeline.clear()
            state = session["initial"]["observation"]
            cartesian = session["initial"]["capabilities"]["cartesian"]["action_id"]
            act(dict(auth(), op="wait", seconds=0.2))
            limit = len(job["parts"]) if action_limit is None else action_limit
            for index in range(limit + 1):
                stock, occupied = measure(state, job)
                request = catalog(job, stock)
                answer = policy(request) if policy else json.loads(
                    subprocess.check_output(
                        [str(binary), "plan-production"], input=json.dumps(request), text=True, timeout=10
                    )
                )
                decisions.append({"request": request, "decision": answer, "identity": state["identity"]})
                if answer["status"] == "complete":
                    if load_test is not None:
                        load_test(session, state, move, act, auth)
                    session["protocol_completed"] = True
                    break
                if answer["status"] != "proposed":
                    session["failure"] = answer["status"]
                    break
                if index == limit:
                    session["failure"] = "action_limit"
                    break
                if batch is None:
                    transfer(answer["route"][0], occupied)
                else:
                    batch(answer["route"][0], transfer, lambda: state, session)
                actual, _ = measure(state, job)
                if actual != answer["expected"]:
                    raise RuntimeError("Inventory reconciliation failed")
        except (RuntimeError, ValueError, KeyError, TypeError) as error:
            session["failure"] = str(error)
        finally:
            try:
                session["final_state"] = call({"op": "observe"})
            except (RuntimeError, ValueError) as error:
                session["final_error"] = str(error)
            child.kill()
    return session


def evaluate(session: Json, job: Json) -> Json:
    """Verify the product from measured samples without using the proposed route."""
    history = EVAL["samples"](session)
    if session.get("failure") in ("unreachable", "search_limit"):
        return {"passed": False, "error": session["failure"]}
    end = history[-1]["time_s"]
    tail = [s for s in history if s["time_s"] >= end - 0.525]
    if end - tail[0]["time_s"] < 0.5 - 1e-8 or any(
        b["time_s"] - a["time_s"] > 0.021 for a, b in itertools.pairwise(tail)
    ):
        raise ValueError("Missing settling samples")
    stock, stack = inventory(history[-1], job)
    if stock.get("load_g") != job["grams"]:
        raise ValueError("Wrong assembled mass")
    for s in tail:
        if inventory(s, job) != (stock, stack) or any(
            math.dist(s["tcp_scene_m"], position(s, key)) < 0.05 for key in stack
        ):
            raise ValueError("Unstable or obstructed product")
    for key in job["parts"]:
        start = position(history[0], key)
        if key not in stack:
            if any(math.dist(start, position(s, key)) > 0.003 for s in history):
                raise ValueError("Unused stock disturbed")
            continue
        retained = best = 0.0
        last = None
        for s in history:
            t = s["time_s"]
            if min(s["gripper_contact_force_n"][key]) >= 0.01 and position(s, key)[1] - start[1] >= 0.035:
                retained = retained + t - last if last is not None and t - last <= 0.021 else 0.0
                last = t
                best = max(retained, best)
            else:
                last = None
        if best < 0.5:
            raise ValueError("No retained lift")
    return {
        "passed": session["protocol_completed"]
        and not session["trace"]["terminal"]
        and not session.get("final_error"),
        "assembled": stack,
        "stock": stock,
        "measured_load_n": sum(
            f
            for pair, f in zip(
                history[-1]["contact_pairs"], history[-1]["contact_pair_force_n"], strict=True
            )
            if "target_geom" in pair
        ),
    }


def goose(args: argparse.Namespace, folder: Path) -> Json:
    """Run the standard bounded Goose host with the advisory production tool enabled."""
    fixture = folder / "fixture"
    command = [
        str(args.agent),
        "--production-session",
        str(args.binary),
        str(fixture / "machine-package.json"),
        str(fixture / "observation.json"),
        str(folder / "role-0.txt"),
    ]
    env = dict(
        os.environ,
        FORMA_SESSION_JOURNAL=str(folder / "journal.jsonl"),
        FORMA_INFERENCE_ALLOCATION_USD=str(args.usd_per_case),
    )
    process = P8["RUN"](command, folder, "goose", seconds=300, env=env)
    save(folder / "process.json", process)
    session = json.loads((folder / "goose.stdout").read_text())
    if process.get("exit_code") != 0:
        session["protocol_completed"] = False
    return session


def main() -> None:
    """Generate a fresh pinned cell and run the given product order."""
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--grams", type=int, required=True)
    p.add_argument("--seed", type=int, default=10001)
    p.add_argument("--agent", type=Path)
    p.add_argument("--usd-per-case", type=float)
    args = p.parse_args()
    if args.grams <= 0:
        p.error("Positive mass required")
    if (args.agent or args.usd_per_case is not None) and not (
        args.agent
        and args.agent.is_file()
        and args.usd_per_case
        and math.isfinite(args.usd_per_case)
        and args.usd_per_case > 0
        and os.getenv("OPENAI_API_KEY")
        and os.getenv("FORMA_REASONING_MODEL") == "gpt-5.5"
    ):
        p.error("Live mode requires Goose, credentials, gpt-5.5 and a positive allocation")
    folder = args.output.resolve()
    folder.mkdir(parents=True, exist_ok=False)
    prepare(folder, args.seed, "counterweight")
    (folder / "rubric.json").unlink()
    fixture = folder / "fixture"
    model = ET.parse(fixture / "model.xml")
    parts = {}
    for body in model.findall("worldbody/body"):
        if body.find("freejoint") is not None:
            geom = body.find("geom")
            assert geom is not None
            parts[body.attrib["name"]] = {
                "grams": round(float(geom.attrib["mass"]) * 1000),
                "geom": geom.attrib["name"],
                "half_height_m": float(geom.attrib["size"].split()[2]),
            }
    plate = model.find("worldbody/body[@name='target']/geom")
    assert plate is not None
    package = json.loads((fixture / "machine-package.json").read_text())
    job = {
        "grams": args.grams,
        "parts": parts,
        "machine": package["definition"]["machine_id"],
        "plate_half_height_m": float(plate.attrib["size"].split()[2]),
        "lift_clearance_m": 0.065,
    }
    save(folder / "order.json", job)
    (folder / "role-0.txt").write_text(
        f"Assemble a {args.grams} g modular weight centered on the green plate from available blocks. Leave unused stock undisturbed. Lift each used block at least 35 mm for half a second. Release, withdraw at least 50 mm and verify half a second of rest."
    )
    session = goose(args, folder) if args.agent else run(args.binary, folder, job)
    raw = json.dumps(session, allow_nan=False).encode()
    (folder / "session.json.gz").write_bytes(gzip.compress(raw, compresslevel=1, mtime=0))
    report = {
        "seed": args.seed,
        "grams": args.grams,
        "configuration_sha256": package["adapter"]["configuration_sha256"],
        "decisions": session.get("decisions", []),
        "mode": "goose" if args.agent else "production_planner",
        "session_sha256": digest(raw),
        "failure": session.get("failure"),
        "replay": P8["REPLAY"](args.binary, fixture, session),
    }
    try:
        report["evaluation"] = evaluate(session, job)
    except (ValueError, TypeError, KeyError) as error:
        report["evaluation"] = {"passed": False, "error": str(error)}
    save(folder / "report.json", report)
    print(json.dumps(report))
    if not (report["evaluation"]["passed"] and report["replay"]["passed"]):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
