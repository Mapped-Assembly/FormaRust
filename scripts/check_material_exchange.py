"""Run independent physical controls for a shared-load fixture."""

from __future__ import annotations

import argparse
import gzip
import json
import math
import xml.etree.ElementTree as ET
from pathlib import Path

from embodied_p8 import Json
from live_travel import position
from servo_assembly import run
from team_llm import Recorded
from team_objectives import Coordinator, strategy_for
from team_observation import Team
from team_plans import Planner
from team_policy import decide
from team_production import reconstruct


def variant(root: Path, output: Path, case: Json) -> None:
    """Change only declared opening poses, budgets or a fault contact."""
    spec = json.loads((root / "cell.json").read_text())
    spec["materials"].update(case.get("materials", {}))
    for op in spec["capabilities"]:
        t = op.get("carrier", {})
        if t.get("body") in case.get("bounds", {}):
            t["bounds_mm"] = case["bounds"][t["body"]]
    tree = ET.parse(root / "cell.xml")
    for name, pos in case.get("positions", {}).items():
        body = tree.find(f"worldbody/body[@name='{name}']")
        if body is None:
            raise ValueError("Unknown opening body")
        body.set("pos", pos)
    for t in spec["materials"]["teams"]:
        t["budget"] = case.get("budgets", {}).get(t["id"], t["budget"])
    if "exclude" in case:
        a, b = case["exclude"]
        ET.SubElement(ET.SubElement(tree.getroot(), "contact"), "exclude", body1=a, body2=b)
    output.mkdir(parents=True)
    tree.write(output / "cell.xml")
    (output / "cell.json").write_text(json.dumps(spec))


def scenario(test: Json, name: str) -> Json:
    """Apply shared limits and optional per-case overrides without exposing expectations."""
    case = test["variants"][name]
    if "materials" not in test:
        return case
    return case | {
        "materials": test["materials"] | ({"sensor_mm": case["sensor_mm"]} if "sensor_mm" in case else {}),
        "budgets": test["budgets"] | case.get("budgets", {}),
    }


def verify_private(session: Json, cfg: Json, case: Json, spec: Json | None = None) -> None:
    """Reconstruct private observations and check grants against pre-arbitration intents."""
    frames = [session["initial"]["observation"]] + [
        e["result"]["observation"] for e in session["trace"]["timeline"] if e["tool"] == "dispatch"
    ]
    by_time = {f["time_s"]: f for f in frames}
    rounds = {e["time_s"]: e for e in session["exchange"]}
    teams = {t["id"]: t for t in cfg["teams"]}
    observers = {k: Team(cfg["sensor_mm"][k]) for k in teams}
    receipts = {k: Recorded({}) for k in teams}
    if "team_call_limit" in session:
        memory = session.get("initial_memory")
        if memory is not None and memory.keys() != teams.keys():
            raise ValueError("Missing team history")
        for k, team in teams.items():
            observers[k].strategy = strategy_for(
                team,
                receipts[k],
                session["team_call_limit"],
                memory,
                session.get("objectives", False),
                cfg.get("producer"),
            )
    credits = {k: t["budget"] for k, t in teams.items()}
    strategies = {k: set() for k in teams}
    history = session["team_history"]
    if not history or not rounds.keys() <= {r["time_s"] for r in history}:
        raise ValueError("Missing private decisions")
    producer = cfg.get("producer")
    production = iter(())
    if producer is not None and session.get("objectives"):
        leader = observers[producer].strategy
        if spec is None or not isinstance(leader, Coordinator):
            raise ValueError("Missing production audit context")
        production = reconstruct(session, spec, leader, receipts[producer])
    boundary = next(production, None)
    for index in range(len(history) + 1):
        while boundary == index:
            boundary = next(production, None)
        if index == len(history):
            if boundary is not None:
                raise ValueError("Out-of-order production receipt")
            break
        step = history[index]
        time = step["time_s"]
        frame = by_time[time]
        if step["teams"].keys() != teams.keys():
            raise ValueError("Incomplete simultaneous decision")
        event = rounds.get(time)
        for key, record in step["teams"].items():
            sensor = observers[key]
            allowance = record["view"]["allowance"]
            if not 0 <= allowance <= min(credits[key], cfg["per_trip"]):
                raise ValueError("Invalid local allowance")
            view, options = sensor.observe(teams[key], cfg, frame, credits[key], allowance)
            if sensor.strategy is not None:
                receipts[key].record = record
                expected = sensor.strategy.choose(view)
            else:
                expected = {"view": view, "decision": decide(view)}
            choice = expected["decision"]
            if record != expected:
                raise ValueError("Private decision replay mismatch")
            strategies[key].add(choice["strategy"])
            if not event:
                continue
            fields = ("agent", "load", "axis", "stroke")
            intents = {tuple(options[i][field] for field in fields) for i in choice["choices"]}
            for grant in event["grants"]:
                if grant["team"] != key:
                    continue
                token = tuple(grant[field] for field in fields)
                if token not in intents:
                    raise ValueError("Unrequested dispatch")
                intents.remove(token)
                if sensor.strategy is not None:
                    sensor.strategy.confirm()
                credits[key] -= 1
                sensor.placed[grant["load"]] = position(by_time[event["release_s"]], grant["load"])[0]
    if "team_call_limit" in session:
        if memory is not None and session.get("final_memory") != {
            k: t.strategy.memory for k, t in observers.items() if isinstance(t.strategy, Planner)
        }:
            raise ValueError("Memory replay mismatch")
        return
    if "unseen" in case:
        key = case["unseen"]
        if strategies[key] != {"hold"} or any(e["teams"][key]["view"]["visible"] for e in history):
            raise ValueError("Out-of-range team acquired a target")
    elif any(not {"advance", "probe"} <= modes for modes in strategies.values()):
        raise ValueError(f"Missing autonomous strategy switch {strategies}")
    print("Private decisions", len(history), strategies)


def verify(folder: Path, spec: Json, case: Json, probe: str) -> None:
    """Independently count physical motions, shared loads, team overlap and detours."""
    report = json.loads((folder / "report.json").read_text())
    if not report["replay"]["passed"]:
        raise ValueError("Native replay failed")
    with gzip.open(folder / "session.json.gz", "rt") as stream:
        session = json.load(stream)
    if "sensor_mm" in spec["materials"]:
        verify_private(session, spec["materials"], case)
    if "failure" in case:
        if report["passed"] or report["failure"] != case["failure"]:
            raise ValueError("Unexpected negative-control result")
        return
    if not report["passed"]:
        raise ValueError(report["failure"])
    cfg = spec["materials"]
    previous = session["initial"]["observation"]
    owners = {a["bumper"]: t["id"] for t in cfg["teams"] for a in t["agents"]}
    by_load = {load["body"]: set() for load in cfg["loads"]}
    budgets = {t["id"]: t["budget"] for t in cfg["teams"]}
    overlap = {True: 0.0, False: 0.0}
    carriers = {op["carrier"]["body"] for op in spec["capabilities"] if "axes" in op.get("carrier", {})}
    joint_s = 0.0
    count = 0
    detour = False
    origin = position(previous, probe)[0]
    for event in session["trace"]["timeline"]:
        if event["tool"] != "dispatch":
            continue
        samples = event["result"]["recorded_observations"]
        start = previous
        contacts = {body: set() for body in by_load}
        for sample in samples:
            dt = sample["time_s"] - previous["time_s"]
            if not 0 <= dt <= 0.021:
                raise ValueError("Incomplete trace")
            moving = {}
            for load in cfg["loads"]:
                body = load["body"]
                if math.dist(position(previous, body), position(sample, body)) > 0.1:
                    for pair, force in zip(
                        sample["contact_pairs"], sample["contact_pair_force_n"], strict=True
                    ):
                        if load["geom"] in pair and force > 0.01:
                            for k in pair:
                                if k in owners:
                                    contacts[body].add(owners[k])
                                    moving[body] = owners[k]
            if moving and any(math.dist(position(previous, c), position(sample, c)) > 0.1 for c in carriers):
                joint_s += dt
            if len(moving) > 1:
                overlap[len(set(moving.values())) > 1] += dt
            detour |= abs(position(sample, probe)[0] - origin) > 100
            previous = sample
        for body, who in contacts.items():
            if (
                math.dist(position(start, body), position(previous, body))
                > cfg["min_delta_mm"] - cfg["tolerance_mm"]
            ):
                if len(who) != 1:
                    raise ValueError("Motion missing unique contact attribution")
                team = next(iter(who))
                budgets[team] -= 1
                by_load[body].add(team)
                count += 1
    if count != case["moves"] or min(budgets.values()) < 0 or set().union(*by_load.values()) != set(budgets):
        raise ValueError("Unexpected movement or team attribution")
    if "per_trip" in cfg:
        verify_live(report, case, joint_s, detour)
        return
    if any(len(v) < 2 for v in by_load.values()):
        raise ValueError("Shared material motion or budget mismatch")
    if (
        detour != case["detour"]
        or (overlap[False] > 0.2) != case["concurrent"]
        or (overlap[True] > 0.2) != case["cross_team"]
    ):
        raise ValueError(f"Unexpected travel or parallel motion {detour}, {overlap}")
    print(folder.name, count, overlap, detour)


def verify_live(report: Json, case: Json, joint_s: float, detour: bool) -> None:
    """Require interrupted plans, physically resumed travel and work after assembly begins."""
    events = report["exchange"]
    stops = [e for e in events if e["interrupt"]]
    first_release = next(r["time_s"] for r in report["reactions"] if r["action"].endswith("-after"))
    if not any(e["time_s"] >= first_release for e in events):
        raise ValueError("No challenge after process release")
    if not any(e["planned"] != e["replanned"] for e in stops):
        raise ValueError("No changed route")
    for e in stops:
        if any(not path for path in e["replanned"].values()):
            continue
        if not any(t["start_s"] == e["release_s"] and t["plans"] == e["replanned"] for t in report["travel"]):
            raise ValueError("Replanned travel never resumed")
    recovered = any(any(not p for p in e["planned"].values()) and all(e["replanned"].values()) for e in stops)
    if (
        recovered != bool(case.get("bounds"))
        or detour != case["detour"]
        or (joint_s > 0.1) != case["overlap"]
    ):
        raise ValueError(
            f"Unexpected recovery, detour or simultaneous motion {recovered}, {detour}, {joint_s}"
        )
    print(len(stops), "interruptions,", joint_s, "seconds joint motion")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--case")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--continuous", action="store_true")
    modes.add_argument("--private", action="store_true")
    args = parser.parse_args()
    file = "private.json" if args.private else "continuous.json" if args.continuous else "check.json"
    test = json.loads((args.root / file).read_text())
    for name, case in test["variants"].items():
        if args.case and name != args.case:
            continue
        dest = args.output / name
        source = dest / "world"
        case = scenario(test, name)
        variant(args.root, source, case)
        run(args.binary.resolve(), source, dest, case["seed"])
        verify(dest, json.loads((source / "cell.json").read_text()), case, test["probe"])
    if args.case and args.case not in test["variants"]:
        parser.error("Unknown case")
