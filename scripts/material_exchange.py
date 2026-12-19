"""Bounded shared-load allocation from observations, with physical push and release receipts."""

from __future__ import annotations

import math
import xml.etree.ElementTree as ET
from collections.abc import Callable

from embodied_p8 import Json
from live_travel import position
from planar_travel import clear


def verify_model(cfg: Json, xml: ET.ElementTree) -> None:
    """Bind each receipt to a free load and to the declared handler's own drives."""
    bodies = {b.get("name"): b for b in xml.findall("worldbody/body")}
    for load in cfg["loads"]:
        body = bodies.get(load["body"])
        if (
            body is None
            or body.find("freejoint") is None
            or load["geom"] not in {g.get("name") for g in body.findall("geom")}
        ):
            raise ValueError("Expected free load with matching contact geometry")
    drives = {a.get("name"): a.get("joint") for a in xml.findall("actuator/position")}
    for team in cfg["teams"]:
        for agent in team["agents"]:
            body = bodies.get(agent["body"])
            if body is None or agent["bumper"] not in {g.get("name") for g in body.findall("geom")}:
                raise ValueError("Missing handler bumper")
            joints = {j.get("name") for j in body.findall("joint")}
            if any(k not in joints or drives.get(k) != k for k in agent["axes"]):
                raise ValueError("Foreign handler drive")


def action(spec: Json) -> Json:
    """Expose each team's linear drives, leaving all loads passive."""
    axes = [k for team in spec["materials"]["teams"] for a in team["agents"] for k in a["axes"]]
    cfg = spec["materials"]
    agents = [a for team in cfg["teams"] for a in team["agents"]]
    bodies = [b["body"] for b in agents + cfg["loads"]]
    if len(set(bodies)) != len(bodies) or len({t["id"] for t in cfg["teams"]}) != len(cfg["teams"]):
        raise ValueError("Ambiguous resource identity")
    if not 0 < cfg["tolerance_mm"] < cfg["min_delta_mm"] or not 1 <= cfg["round_limit"] <= 32:
        raise ValueError("Invalid exchange limits")
    if any(a["face"] not in (-1, 1) or len(a["axes"]) != 2 for a in agents):
        raise ValueError("Expected signed planar pushers")
    if any(type(t["budget"]) is not int or t["budget"] < 0 for t in cfg["teams"]):
        raise ValueError("Invalid team budget")
    if len(set(axes)) != len(axes):
        raise ValueError("Shared material drive")
    return {
        "action_id": "transfer",
        "handler": "move",
        "parameters": {k: {"minimum": spec["minimum"][k], "maximum": spec["axes"][k][0]} for k in axes},
        "parameter_axes": {k: k for k in axes},
        "targets": {},
        "rates": {},
        "tool_parameters": [],
        "completion": {
            "source": "simulated",
            "positions": True,
            "tolerance": 0.8,
            "conditions": [],
            "dwell_s": 0.5,
            "timeout_s": 8,
        },
    }


def disjoint(box: list[float], item: Json, obs: Json) -> bool:
    """Reject swept regions containing a parked handler or another load."""
    x, y = position(obs, item["body"])
    w, h = item["half_mm"]
    return clear((box[0], box[1]), (box[2], box[3]), [(x - w, y - h, x + w, y + h)])


def bids(team: Json, cfg: Json, obs: Json) -> list[Json]:
    """Rank aligned, reachable loads by remaining distance and approach cost."""
    result = []
    for a in team["agents"]:
        x, y = position(obs, a["body"])
        for load in cfg["loads"]:
            u, v = position(obs, load["body"])
            sign = a["face"]
            goal = team["goal_x_mm"]
            gain = (goal - u) * sign
            gap = (u - x) * sign - a["reach_mm"] - load["half_mm"][0]
            if gain < cfg["min_delta_mm"] or gap < -1 or abs(y - v) > 2:
                continue
            target = goal - sign * (a["reach_mm"] + load["half_mm"][0])
            axis = a["axes"][0]
            drive = obs["axes"][axis]
            stroke = target - x + drive["position"]
            if not drive["minimum"] <= stroke <= drive["maximum"]:
                continue
            w, h = a["half_mm"]
            lw, lh = load["half_mm"]
            box = [
                min(x - w, target - w, u - lw, goal - lw),
                min(y - h, v - lh),
                max(x + w, target + w, u + lw, goal + lw),
                max(y + h, v + lh),
            ]
            other_items = [r for group in cfg["teams"] for r in group["agents"]] + cfg["loads"]
            if any(
                not disjoint(box, other, obs)
                for other in other_items
                if other["body"] not in {a["body"], load["body"]}
            ):
                continue
            result.append(
                {
                    "team": team["id"],
                    "agent": a["body"],
                    "axis": axis,
                    "load": load["body"],
                    "gain": gain,
                    "gap": gap,
                    "stroke": stroke,
                    "start": u,
                    "goal": goal,
                    "box": box,
                    "contact": [a["bumper"], load["geom"]],
                }
            )
    return sorted(result, key=lambda b: (-round(b["gain"], 1), b["gap"], b["agent"], b["load"]))


def reserve(proposals: list[list[Json]], remaining: dict[str, int]) -> list[Json]:
    """Round-robin resource arbitration with exclusive swept regions."""
    taken = set()
    grants = []
    slots = remaining.copy()
    for i in range(max(map(len, proposals), default=0)):
        for queue in proposals:
            if i >= len(queue):
                continue
            bid = queue[i]
            if slots[bid["team"]] <= 0 or {bid["agent"], bid["load"]} & taken:
                continue
            x, y, u, v = bid["box"]
            if not clear((x, y), (u, v), [g["box"] for g in grants]):
                continue
            slots[bid["team"]] -= 1
            taken.update([bid["agent"], bid["load"]])
            grants.append(bid)
    return grants


def verify_contacts(cfg: Json, grants: list[Json], obs: Json, samples: list[Json], phase: str) -> None:
    """Reject unrelated motion and require positive bumper reaction while the load is moving."""
    allowed = {g["load"]: set(g["contact"]) for g in grants}
    loads = {load["body"]: load["geom"] for load in cfg["loads"]}
    bumpers = {a["bumper"] for t in cfg["teams"] for a in t["agents"]}
    moving_contact = set()
    previous = obs
    for sample in samples:
        for pair, force in zip(sample["contact_pairs"], sample["contact_pair_force_n"], strict=True):
            if force <= 0.01 or not bumpers.intersection(pair):
                continue
            for body, geom in loads.items():
                if geom in pair:
                    if set(pair) != allowed.get(body):
                        raise ValueError("Unreserved material contact")
                    if math.dist(position(previous, body), position(sample, body)) > 0.1:
                        moving_contact.add(body)
        for body in loads:
            if (body not in allowed or phase == "after") and math.dist(
                position(obs, body), position(sample, body)
            ) > 1:
                raise ValueError("Material moved outside its push")
        previous = sample
    if phase == "during" and moving_contact != set(allowed):
        raise ValueError("Missing assigned contact during displacement")


def exchange(
    spec: Json,
    obs: Json,
    log: list[Json],
    dispatch: Callable[[str, Json], Json],
    validate: Callable[[Json, Json, str], None],
) -> Json:
    """Execute disjoint pushes together, verify release and re-auction on updated state."""
    cfg = spec["materials"]
    teams = cfg["teams"]
    remaining = {team["id"]: team["budget"] for team in teams}
    neutral = dict.fromkeys(action(spec)["parameters"], 0.0)
    for _ in range(cfg["round_limit"]):
        proposals = [bids(t, cfg, obs) if remaining[t["id"]] else [] for t in teams]
        grants = reserve(proposals, remaining)
        if not grants:
            break
        log.append(
            {"time_s": obs["time_s"], "remaining": remaining.copy(), "proposals": proposals, "grants": grants}
        )
        obs = execute(cfg, grants, neutral, remaining, obs, dispatch, validate)
        teams = teams[1:] + teams[:1]
    refresh(spec, obs)
    return obs


def execute(
    cfg: Json,
    grants: list[Json],
    neutral: Json,
    remaining: dict[str, int],
    obs: Json,
    dispatch: Callable[[str, Json], Json],
    validate: Callable[[Json, Json, str], None],
    joint: Json | None = None,
) -> Json:
    """Verify a standalone or concurrent push and retract before crediting the release."""
    targets = neutral | {g["axis"]: g["stroke"] for g in grants}
    for phase, params in [("during", targets), ("after", neutral)]:
        result = joint if phase == "during" and joint is not None else dispatch("transfer", params)
        verify_contacts(cfg, grants, obs, result["recorded_observations"], phase)
        for g in grants:
            tol = cfg["tolerance_mm"]
            guards = [[f"body:{g['load']}:x_mm", g["goal"] - tol, g["goal"] + tol]]
            validate(result, {"contact": g["contact"], phase: guards}, phase)
            if phase == "after":
                x = position(result["observation"], g["load"])[0]
                if abs(x - g["start"]) < cfg["min_delta_mm"] - tol:
                    raise ValueError("Unverified material displacement")
                g["settled"] = x
                remaining[g["team"]] -= 1
        obs = result["observation"]
    return obs


def refresh(spec: Json, obs: Json) -> None:
    """Replace stale dynamic footprints while preserving the original static obstacles."""
    cfg = spec["materials"]
    teams = cfg["teams"]
    for op in spec["capabilities"]:
        t = op.get("carrier", {})
        if "axes" not in t:
            continue
        t["blocked"] = t.setdefault("static_boxes", t["blocked"]).copy()
        for item in cfg["loads"] + [a for team in teams for a in team["agents"]]:
            x, y = position(obs, item["body"])
            w, h = [a + b for a, b in zip(item["half_mm"], t["half_mm"], strict=True)]
            t["blocked"].append((x - w, y - h, x + w, y + h))
