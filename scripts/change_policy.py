"""Use unexpected motion and evidence age to decide when to inspect a control."""

from __future__ import annotations

from commit_policy import motion
from embodied_p8 import Json
from exploration_policy import choose
from team_objectives import Coordinator

MODES = ("adaptive", "always", "cache")
MAX_GAP = 2


def calibrate(view: Json, tested: list[str], team: Coordinator) -> Json:
    """Rank untested tools using the frozen geometry prompt during initial discovery."""
    controls = {k: v for k, v in view["controls"].items() if k not in tested}
    return choose({"positions": view["positions"], "controls": controls, "goals": [view["goal"]]}, [], team)


def update(memory: Json, sample: Json, mode: str) -> bool:
    """Compare the prediction with measured motion and invalidate stale associations."""
    if motion(sample["before"], sample["released"]):
        raise ValueError("Unrecovered motion")
    change = motion(sample["before"], sample["held"])
    if not change:
        raise ValueError("Missing response")
    control = sample["action"]["control"]
    known = memory["effects"]
    mismatch = (control in known and known[control]["effect"] != change) or any(
        k != control and row["effect"] == change for k, row in known.items()
    )
    memory["clock"] += 1
    if mode == "cache" and sample["action"]["kind"] != "calibrate":
        return mismatch
    if mismatch:
        known.clear()
        memory["surprise"] = True
    known[control] = {"effect": change, "at": memory["clock"]}
    return mismatch


def select(memory: Json, need: Json, irreversible: bool, tested: list[str], mode: str) -> Json:
    """Inspect on a missing prediction or an unreliable high-consequence prediction."""
    if mode not in MODES or not need:
        raise ValueError("Invalid decision request")
    effects = memory["effects"]
    for key, row in effects.items():
        if row["effect"] != need:
            continue
        gap = memory["clock"] - row["at"]
        reason = "reuse"
        if mode == "always":
            reason = "routine"
        elif mode == "adaptive" and irreversible:
            if memory["surprise"]:
                reason = "contradiction"
            elif gap >= MAX_GAP:
                reason = "age"
        if key in tested or reason == "reuse":
            return {
                "kind": "work" if irreversible else "pulse",
                "control": key,
                "reason": "verified" if key in tested else "reuse",
            }
        return {"kind": "probe", "control": key, "reason": reason}
    for key in memory["controls"]:
        if key not in effects and key not in tested:
            return {"kind": "probe", "control": key, "reason": "unknown"}
    return {"kind": "stop", "reason": "unresolved"}
