"""Recheck coupled evidence before spending a nonrenewable action."""

from __future__ import annotations

import math

from embodied_p8 import Json
from exploration_policy import NOISE_MM, choose, signature
from team_objectives import Coordinator


def motion(start: Json, finish: Json) -> Json:
    """Extract every changed coordinate direction, rejecting ambiguous motion."""
    if start.keys() != finish.keys():
        raise ValueError("Observation scope changed")
    changes = {}
    for key, point in start.items():
        end = finish[key]
        if any(len(p) != 3 or not all(map(math.isfinite, p)) for p in (point, end)):
            raise ValueError("Invalid observation")
        if math.dist(point, end) > NOISE_MM:
            direction = signature([b - a for a, b in zip(point, end, strict=True)])
            if direction is None:
                raise ValueError("Ambiguous motion")
            changes[key] = list(direction)
    return changes


def decide(
    view: Json, history: list[Json], team: Coordinator, trust_cache: bool = False
) -> Json:
    """Find a joint response, then require fresh evidence after arming unless ablated."""
    start = view["positions"]
    need = motion(start, start | view["targets"])
    if not need:
        raise ValueError("Missing motion objective")
    if any(row["action"]["kind"] == "work" for row in history):
        return {"kind": "stop", "reason": "spent"}
    tried = {}
    candidate = None
    for row in history:
        action = row["action"]
        if motion(start, row["before"]) or motion(start, row["released"]):
            raise ValueError("Unrecovered probe")
        key = action["control"]
        response = motion(start, row["held"])
        tried[key] = response
        if response == need:
            if candidate is not None or trust_cache:
                return {"kind": "work", "control": key, "evidence": response}
            candidate = key
            tried.clear()
    unknown = {k: v for k, v in view["controls"].items() if k not in tried}
    if not unknown:
        return {"kind": "stop", "reason": "unresolved"}
    if candidate is not None:
        # The last known tool poses no longer identify the current wiring.
        return {
            "kind": "probe",
            "control": candidate if not tried else next(iter(unknown)),
            "armed": True,
        }
    primary = next(iter(view["targets"]))
    goal = {"object": primary, "at": view["targets"][primary]}
    proposal = choose(
        {"positions": start, "controls": unknown, "goals": [goal]}, [], team
    )
    return proposal | {"armed": False}
