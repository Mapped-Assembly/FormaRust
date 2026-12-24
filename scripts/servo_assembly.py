"""Plan and verify single-stroke operations in a pinned native workcell."""

from __future__ import annotations

import argparse
import gzip
import itertools
import json
import math
import shutil
import subprocess
import xml.etree.ElementTree as ET
from pathlib import Path

import counterfactual
import material_exchange
from continuous_exchange import Contest, joint_action
from embodied_p8 import Json, digest, save
from information_policy import classify
from live_travel import companion, navigate, position, transit_action
from physical_sandboxes import HOST, LIMIT
from planar_travel import check_clearance, compile_routes
from production_event import due, public_inspection, reveal
from team_llm import Model
from team_objectives import Coordinator
from team_plans import Planner
from team_production import catalog, select
from uncertain_policy import decide


def predicates(rows: list[list]) -> list[Json]:
    """Compile contact minima and scalar intervals into native dwell guards."""
    result = []
    for a, b, bound in rows:
        if isinstance(b, str):
            key = "contact:" + json.dumps(sorted((a, b)), separators=(",", ":"))
            result.append({"observation": key, "operator": "gte", "value": bound})
        else:
            result.extend(
                [
                    {"observation": a, "operator": "gte", "value": b},
                    {"observation": a, "operator": "lte", "value": bound},
                ]
            )
    return result


def phases(op: Json) -> list[tuple[str, str, float]]:
    """Bracket a tool stroke with optional carrier travel and return."""
    key = op["axis"]
    steps = [("during", key, op["stroke"]), ("after", key, 0.0)]
    if "carrier" in op:
        travel = op["carrier"]
        if "axes" in travel:
            home = travel["path"][0]
            dock = travel["path"][-1]
            if key in travel["axes"]:
                idx = travel["axes"].index(key)
                steps[-1] = ("after", key, dock[idx] - home[idx])
            return travel["approach"] + steps + travel["depart"]
        steps.insert(0, ("approach", travel["axis"], travel["stroke"]))
        steps.append(("depart", travel["axis"], 0.0))
    return steps


def prepare(root: Path, folder: Path, spec: Json) -> None:
    """Generate a machine package and observation scope for named linear actuators."""
    folder.mkdir(parents=True)
    shutil.copyfile(root / "cell.xml", folder / "model.xml")
    xml = ET.parse(folder / "model.xml")
    axes = [
        {
            "axis_id": key,
            "minimum": spec.get("minimum", {}).get(key, 0),
            "maximum": maximum,
            "max_rate": rate,
            "unit": "mm",
            "neutral": 0,
        }
        for key, (maximum, rate) in spec["axes"].items()
    ]
    definition = {"machine_id": "workcell", "axes": axes}
    actions = [transit_action(spec)] if "traffic" in spec else []
    if "materials" in spec:
        material_exchange.verify_model(spec["materials"], xml)
        actions.append(material_exchange.action(spec))
        if "sensor_mm" in spec["materials"] and "per_trip" not in spec["materials"]:
            raise ValueError("Private sensing requires continuous exchange")
        if "per_trip" in spec["materials"]:
            actions.append(joint_action(spec))
    for op in spec["capabilities"]:
        key = op["axis"]
        for mode, axis, target in phases(op):
            if "traffic" in spec and "axes" in op.get("carrier", {}) and mode not in ("during", "after"):
                continue
            press = mode == "during"
            actions.append(
                {
                    "action_id": op.get("action_prefix", key) + "-" + mode,
                    "handler": "move",
                    "parameters": {},
                    "parameter_axes": {},
                    "tool_parameters": [],
                    "targets": {axis: target},
                    "rates": {},
                    "completion": {
                        "source": "simulated",
                        "positions": True,
                        "tolerance": 3.5 if press else 0.8,
                        "conditions": predicates(op[mode]),
                        "dwell_s": 0.5,
                        "timeout_s": 8,
                    },
                }
            )
    config = {
        "format": "forma.mujoco-joints",
        "version": 1,
        "definition": definition,
        "model": "model.xml",
        "artifacts": [{"path": "model.xml", "sha256": digest((folder / "model.xml").read_bytes())}],
        "bindings": {k: {"joint": k, "actuator": k, "control": "position"} for k in spec["axes"]},
        "physical_limits": {
            "penetration_mm": 2,
            "joint_linear_mm": 1,
            "joint_angular_degree": 1,
            "check_gravity_at_neutral": True,
        },
        "interactive_actions": [a["action_id"] for a in actions],
    }
    pin = digest(json.dumps(config, sort_keys=True, separators=(",", ":")).encode())
    save(folder / "configuration.json", config)
    save(
        folder / "machine-package.json",
        {
            "format": "forma.machine-package",
            "version": 1,
            "definition": definition,
            "adapter": {"configuration_sha256": pin},
            "actions": actions,
        },
    )
    assets, instances = [], []
    bodies = xml.findall("worldbody//body")
    parents = {child: parent.attrib["name"] for parent in bodies for child in parent.findall("body")}
    for body in bodies:
        # This box/cylinder adapter uses MJCF radians and longitudinal folds.
        rx, ry, rz = map(float, body.get("euler", "0 0 0").split())
        if ry or rz or any(k in body.attrib for k in ("quat", "axisangle", "xyaxes", "zaxis")):
            raise ValueError("Unsupported body rotation in scene metadata")

        key = body.attrib["name"]
        pos = list(map(float, body.attrib["pos"].split()))
        spans = [0.0, 0.0, 0.0]
        for geom in body.findall("geom"):
            half = geom.attrib["size"].split()
            if geom.get("type") == "sphere":
                half = half * 3
            if geom.get("type") == "cylinder":
                radius, length = map(float, half)
                tilt = list(map(float, geom.get("euler", "0 0 0").split()))
                if tilt[0] or tilt[2]:
                    raise ValueError("Cylinder metadata requires a Y-axis rotation")
                sin, cos = abs(math.sin(tilt[1])), abs(math.cos(tilt[1]))
                half = [radius * cos + length * sin, radius, radius * sin + length * cos]
            for i, (p, h) in enumerate(zip(geom.attrib["pos"].split(), half, strict=True)):
                spans[i] = max(spans[i], 2 * (abs(float(p)) + float(h)))
        assets.append(
            {
                "id": key + "-asset",
                "source_digest": digest(ET.tostring(body)),
                "dimensions_xyz_m": spans,
                "project_revision": None,
            }
        )
        instances.append(
            {
                "id": key,
                "name": key,
                "visible": True,
                "asset_id": key + "-asset",
                "parent_id": parents.get(key),
                "cloud_version_id": None,
                "transform": {
                    "translation_m": [pos[0], pos[2], -pos[1]],
                    "rotation_xyz_deg": [math.degrees(rx), 0, 0],
                },
            }
        )
    scene = {
        "schema_version": "0.1.0",
        "id": "cell",
        "revision": 0,
        "coordinates": {"units": "m", "up_axis": "Y", "handedness": "right"},
        "room_width_depth_height_m": [3, 3, 3],
        "assets": assets,
        "instances": instances,
        "regions": [],
        "source_oi": None,
    }
    request = {
        "identity": {
            "epoch": "trial",
            "runtime_revision": 0,
            "scene_revision": 0,
            "configuration_sha256": pin,
        },
        "scene": scene,
        "frame": {
            "model_frame": "model",
            "scene_frame": "scene",
            "rotation": [[1, 0, 0], [0, 0, 1], [0, -1, 0]],
            "translation_m": [0, 0, 0],
        },
        "scope": {
            "bodies": {o["id"]: o["id"] for o in instances},
            "axes": list(spec["axes"]),
            "geoms": [g.attrib["name"] for g in xml.findall("worldbody//geom")],
        },
    }
    save(folder / "observation.json", request)


def validate(result: Json, op: Json, mode: str) -> None:
    """Check measured contact, contiguous dwell and independent feedback on a stroke."""
    receipt = result["receipt"]
    if receipt["status"] != "completed" or not result["feedback_valid"]:
        raise ValueError(f"{receipt['action_id']}: {receipt['status']} {receipt['error']}")
    samples = result["recorded_observations"]
    if not samples or not result["completion"] or result["completion"]["dwell_s"] < 0.499:
        raise ValueError("Missing physical dwell")

    def force(o: Json, a: str, b: str) -> float:
        """Read a geometry-pair reaction irrespective of engine contact ordering."""
        return sum(
            v
            for pair, v in zip(o["contact_pairs"], o["contact_pair_force_n"], strict=True)
            if set(pair) == {a, b}
        )

    if mode == "during" and not any(force(s, *op["contact"]) > 0.01 for s in samples):
        raise ValueError("Stroke never engaged its workpiece")
    tail = [s for s in samples if samples[-1]["time_s"] - s["time_s"] <= 0.5]
    if tail[-1]["time_s"] - tail[0]["time_s"] < 0.46 or any(
        not 0 < b["time_s"] - a["time_s"] <= 0.021 for a, b in itertools.pairwise(tail)
    ):
        raise ValueError("Incomplete dwell samples")
    for s in tail:
        if mode != "during" and force(s, *op["contact"]) > 0.01:
            raise ValueError("Tool still touching workpiece")
        for a, b, c in op[mode]:
            if isinstance(b, str):
                if not force(s, a, b) >= c:
                    raise ValueError("Support reaction below minimum")
            else:
                _, name, axis = a.split(":")
                x, y, z = s["objects"][name]["body_origin_scene_m"]
                value = {"x_mm": x * 1000, "y_mm": -z * 1000, "z_mm": y * 1000}[axis]
                if not b <= value <= c:
                    raise ValueError("Body outside declared bounds")


def reachable(spec: Json) -> list[Json]:
    """Do not bind physical guards on parts that no available operation can supply."""
    available = set(spec["units"])
    pending = list(spec["capabilities"])
    enabled = []
    while pending:
        batch = [op for op in pending if (op["inputs"].keys() | op.get("tools", {}).keys()) <= available]
        if not batch:
            break
        for op in batch:
            available.update(op["outputs"])
            pending.remove(op)
        enabled.extend(batch)
    return enabled


def withdraw(order: Json, bindings: Json, axis: str) -> Json:
    """Remove an unavailable drive from the public catalog without altering stock."""
    remaining = [op for op in order["operations"] if bindings[op["id"]]["axis"] != axis]
    if len(remaining) != len(order["operations"]) - 1:
        raise ValueError("Unknown or repeated withdrawal")
    return order | {"operations": remaining}


def run(
    binary: Path,
    root: Path,
    output: Path,
    seed: int = 0,
    control: Path | None = None,
    *,
    model: Model | None = None,
    call_limit: int = 8,
    memory: Json | None = None,
    objectives: bool = False,
    production_model: Model | None = None,
    outage: Json | None = None,
    lookahead: bool = False,
    policy: str | None = None,
    event: Json | None = None,
) -> Json:
    """Replan after each verified stroke and release, in one continuous engine."""
    spec = json.loads((root / "cell.json").read_text())
    if (policy is None) != (event is None) or (policy and (lookahead or outage or production_model is None)):
        raise ValueError("Expected isolated uncertainty trial")
    if lookahead and production_model is None:
        raise ValueError("Lookahead requires standalone production")
    if outage and (production_model is None or not 0 < outage["after"] < LIMIT):
        raise ValueError("Invalid production outage")
    if production_model is not None and (model is not None or objectives or "materials" in spec):
        raise ValueError("Standalone production requires an uncontested cell")
    if objectives and memory is None:
        memory = {t["id"]: [] for t in spec.get("materials", {}).get("teams", [])}
    if memory is not None and (model is None or "per_trip" not in spec.get("materials", {})):
        raise ValueError("Planning requires continuous model decisions")
    if model is not None and "sensor_mm" not in spec.get("materials", {}):
        raise ValueError("Model strategies require private observations")
    compile_routes(ET.parse(root / "cell.xml"), spec)
    for op in spec["capabilities"]:
        if (
            any(not op[mode] for mode, _, _ in phases(op))
            or len(op["outputs"]) != 1
            or set(op["inputs"].values()) != {1}
            or set(op["outputs"].values()) != {1}
        ):
            raise ValueError("Require guarded strokes with one unit per resource and a single output")
    folder = output / "fixture"
    available = spec
    if "inspection" in spec:
        # Bind every declared outcome identically. The actual reading is still private.
        available = spec | {"units": spec["units"] | dict.fromkeys(spec["inspection"]["outcomes"])}
    elif event and "reclassify" in event:
        # Include actuator guards for the alternate inspection result, without spawning inventory.
        available = spec | {"units": spec["units"] | {event["reclassify"]["to"]: None}}
    prepare(root, folder, spec if production_model is None else spec | {"capabilities": reachable(available)})
    lots = {digest(f"{seed}:resource:{k}".encode()): [v] for k, v in spec["units"].items()}
    if len(set(spec["units"].values())) != len(lots):
        raise ValueError("Duplicate opening body")
    order, bindings = catalog(spec, seed)
    if "inspection" in spec:
        order.update(public_inspection(spec, bindings, seed))
    producer = spec.get("materials", {}).get("producer") if objectives else None
    timeline = []
    session = {"trace": {"timeline": timeline}, "decisions": [], "protocol_completed": False}
    session["travel"] = []
    cmd = [
        str(binary),
        "interactive",
        str(folder / "machine-package.json"),
        str(folder / "observation.json"),
    ]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as child:
        assert child.stdin and child.stdout

        def call(command: Json) -> Json:
            """Persist the exact request and scoped response for native replay."""
            child.stdin.write(json.dumps(command) + "\n")
            child.stdin.flush()
            reply = json.loads(child.stdout.readline())
            if not reply["ok"]:
                raise RuntimeError(reply["error"])
            result = reply["result"]
            timeline.append({"command": command, "result": result, "tool": command["op"]})
            return result

        def dispatch(action: str, parameters: Json) -> Json:
            """Dispatch against the latest measured native revision."""
            ident = (timeline[-1]["result"]["observation"] if timeline else obs)["identity"]
            return call(
                {
                    "op": "dispatch",
                    "record_observations": True,
                    "action": {
                        "action_id": action,
                        "request_id": f"run-{len(timeline)}",
                        "parameters": parameters,
                        "epoch": ident["epoch"],
                        "expected_revision": ident["runtime_revision"],
                    },
                }
            )

        staged = None
        try:
            session["engine"] = json.loads(child.stdout.readline())
            session["initial"] = call({"op": "observe"})
            timeline.clear()
            obs = session["initial"]["observation"]
            if not set(spec["units"].values()) <= obs["objects"].keys():
                raise ValueError("Missing opening body")
            contest = None
            if "materials" in spec:
                session["exchange"] = []
                if "per_trip" in spec["materials"]:
                    contest = Contest(
                        spec, session["exchange"], dispatch, validate, model, call_limit, memory, objectives
                    )
                    if memory is not None:
                        if objectives:
                            session["objectives"] = True
                        session["initial_memory"] = memory
                        session["final_memory"] = {
                            k: t.strategy.memory
                            for k, t in contest.private.items()
                            if isinstance(t.strategy, Planner)
                        }
                    if model is not None:
                        session["team_call_limit"] = call_limit
                    if contest.private:
                        session["team_history"] = contest.history
                else:
                    obs = material_exchange.exchange(spec, obs, session["exchange"], dispatch, validate)
            leader = None
            if production_model is not None:
                leader = Coordinator(production_model, call_limit, [], 0)
                session["production_seed"] = seed
                session["team_call_limit"] = call_limit
            elif producer is not None:
                if not contest or producer not in contest.private:
                    raise ValueError("Unknown producer")
                leader = contest.private[producer].strategy
                if not isinstance(leader, Coordinator):
                    raise ValueError("Production requires a coordinator")
                session["production_seed"] = seed
            for i in range(LIMIT + 1):
                if policy and leader is not None:
                    answer = (
                        classify(order, leader, i)
                        if policy == "information"
                        else decide(order, leader, policy, i)
                    )
                elif leader is not None:
                    answer = (
                        counterfactual.plan(order, leader)
                        if lookahead
                        else select(order, bindings, leader, staged)
                    )
                    answer["history_index"] = len(contest.history) if contest else 0
                else:
                    answer = json.loads(
                        subprocess.check_output(
                            [str(binary), "plan-production"], input=json.dumps(order), text=True, timeout=10
                        )
                    )
                session["decisions"].append({"request": order, "decision": answer})
                if answer["status"] == "impossible":
                    raise ValueError("Impossible under declared capabilities")
                if answer["status"] == "exhausted":
                    raise ValueError("Action budget exhausted")
                if answer["status"] == "stranded":
                    raise ValueError("No feasible continuation")
                if answer["status"] == "complete":
                    session["protocol_completed"] = True
                    break
                if answer["status"] != "proposed" or i == LIMIT:
                    raise ValueError("No bounded route")
                action_id = answer["route"][0]
                op = bindings[action_id]
                public = next(o for o in order["operations"] if o["id"] == action_id)
                live = "traffic" in spec and "axes" in op.get("carrier", {})
                if staged is not None and action_id != staged:
                    raise ValueError("Production plan changed while a carrier was staged")
                if live and staged is None:
                    batch = [op]
                    if companion(order, answer["route"], bindings):
                        staged = answer["route"][1]
                        batch.append(bindings[staged])
                    obs = navigate(
                        spec, batch, "approach", obs, session["travel"], dispatch, validate, control, contest
                    )
                elif staged is not None:
                    travel = op["carrier"]
                    if math.dist(position(obs, travel["body"]), travel["goal_mm"]) > 1:
                        raise ValueError("Staged carrier left its dock")
                    staged = None
                for mode, _, _ in phases(op):
                    if live and mode not in ("during", "after"):
                        continue
                    result = dispatch(op["axis"] + "-" + mode, {})
                    if contest:
                        contest.guard(obs, result)
                    validate(result, op, mode)
                    if "axes" in op.get("carrier", {}):
                        check_clearance(op["carrier"], result["recorded_observations"], obs)
                    obs = result["observation"]
                if live:
                    obs = navigate(
                        spec, [op], "depart", obs, session["travel"], dispatch, validate, control, contest
                    )
                output_id = next(iter(public["outputs"]))
                members = [body for k in public["inputs"] for body in lots.pop(k)]
                if output_id in lots:
                    raise ValueError("Duplicate output")
                lots[output_id] = members
                stock = dict.fromkeys(lots, 1)
                if stock != answer["expected"]:
                    raise ValueError("Inventory mismatch")
                order = order | {"stock": stock}
                if event and due(order, event, action_id, i + 1):
                    order = reveal(order, bindings, event, seed, lots)
                    session["event"] = event | {"time_s": obs["time_s"]}
                if outage and i + 1 == outage["after"]:
                    order = withdraw(order, bindings, outage["disable"])
                    session["outage"] = {
                        "after": i + 1,
                        "disable": outage["disable"],
                        "time_s": obs["time_s"],
                    }
            session["final_state"] = call({"op": "observe"})
        except (ValueError, RuntimeError) as exc:
            session["failure"] = str(exc)
        finally:
            child.kill()
    with gzip.open(output / "session.json.gz", "wt", compresslevel=1) as stream:
        json.dump(session, stream, allow_nan=False)
    replay = HOST["P8"]["REPLAY"](binary, folder, session) if "initial" in session else {"passed": False}
    result = {
        **({"production": session["decisions"]} if "production_seed" in session else {}),
        "passed": session["protocol_completed"] and replay["passed"] and not session.get("failure"),
        "engine": session.get("engine"),
        "lots": lots,
        "travel": session["travel"],
        "exchange": session.get("exchange", []),
        **(
            {"initial_memory": session["initial_memory"], "final_memory": session["final_memory"]}
            if "initial_memory" in session
            else {}
        ),
        "team_history": session.get("team_history", []),
        "routes_mm": {
            op["axis"]: op["carrier"]["path"]
            for op in spec["capabilities"]
            if "axes" in op.get("carrier", {})
        },
        "replay": replay,
        "failure": session.get("failure"),
        "spec_sha256": digest((root / "cell.json").read_bytes()),
        "reactions": [
            {
                "action": e["command"]["action"]["action_id"],
                "time_s": e["result"]["observation"]["time_s"],
                "newtons": [
                    [a, b, f]
                    for (a, b), f in zip(
                        e["result"]["observation"]["contact_pairs"],
                        e["result"]["observation"]["contact_pair_force_n"],
                        strict=True,
                    )
                ],
            }
            for e in timeline
            if e["tool"] == "dispatch" and e["result"].get("observation")
        ],
        "actions": [e["command"]["action"]["action_id"] for e in timeline if e["tool"] == "dispatch"],
    }
    save(output / "report.json", result)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--control", type=Path, help="Barrier command file or - for interactive prompts")
    args = parser.parse_args()
    report = run(args.binary.resolve(), args.root, args.output, args.seed, args.control)
    print(json.dumps(report))
    if not report["passed"]:
        raise SystemExit(1)
