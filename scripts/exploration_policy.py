"""Learn local actuator effects from reversible experiments on observed objects."""

from __future__ import annotations

import math
from string import ascii_uppercase

from embodied_p8 import Json
from team_objectives import Coordinator

LIMIT = 6
NOISE_MM = 0.5


def signature(delta: list[float]) -> tuple[int, int] | None:
    """Resolve a dominant translation axis and sign, ignoring sub-threshold drift."""
    if len(delta) != 3 or not all(math.isfinite(v) for v in delta):
        raise ValueError("Invalid translation")
    active = [i for i, v in enumerate(delta) if abs(v) > NOISE_MM]
    if len(active) != 1:
        return None
    i = active[0]
    return i, 1 if delta[i] > 0 else -1


def effect(before: Json, held: Json, released: Json) -> Json | None:
    """Identify a single affected body from measured motion and check reversibility."""
    if before.keys() != held.keys() or before.keys() != released.keys():
        raise ValueError("Changed observation scope")
    moved = []
    for key, start in before.items():
        if any(
            len(row) != 3 or not all(math.isfinite(v) for v in row)
            for row in (start, held[key], released[key])
        ):
            raise ValueError("Invalid position")
        if math.dist(start, released[key]) > NOISE_MM:
            raise ValueError("Unrecovered experiment")
        if math.dist(start, held[key]) > NOISE_MM:
            delta = [x - y for x, y in zip(held[key], start, strict=True)]
            direction = signature(delta)
            if direction is None:
                return None
            moved.append({"object": key, "direction": list(direction)})
    return moved[0] if len(moved) == 1 else None


def choose(view: Json, history: list[Json], team: Coordinator) -> Json:
    """Reuse measured effects before exploring another opaque control."""
    learned = {}
    completed = 0
    for row in history:
        action = row["action"]
        key = action["control"]
        result = effect(row["before"], row["held"], row["released"])
        if action["kind"] == "probe":
            learned[key] = result
        else:
            target = view["goals"][completed]
            if result != learned[key] or math.dist(row["held"][target["object"]], target["at"]) > NOISE_MM:
                return {"status": "mismatch"}
            completed += 1
    if completed == len(view["goals"]):
        return {"status": "complete"}
    if len(history) >= LIMIT:
        return {"status": "exhausted"}
    goal = view["goals"][completed]
    origin = view["positions"][goal["object"]]
    direction = signature([x - y for x, y in zip(goal["at"], origin, strict=True)])
    if not direction:
        raise ValueError("Expected a single-axis target")
    need = {"object": goal["object"], "direction": list(direction)}
    for control, observed in learned.items():
        if observed == need:
            return {
                "status": "proposed",
                "kind": "work",
                "control": control,
                "goal": completed,
                "evidence": observed,
            }
    unknown = [k for k in view["controls"] if k not in learned]
    if not unknown:
        return {"status": "unresolved", "observations": learned}
    decision = {"status": "proposed", "kind": "probe", "goal": completed}
    if len(unknown) > 1:
        labels = ascii_uppercase[: len(unknown)]
        menu = [f"{letter}: tip {view['controls'][k]}" for letter, k in zip(labels, unknown, strict=True)]
        prompt = "\n".join(
            [
                f"Move a part at {origin} toward {goal['at']} in mm.",
                "Control effects are unknown. Choose a short test of a tool likely to reach the part. Prefer a nearby tip behind the intended motion.",
                *menu,
            ]
        )
        reply = team.request(prompt, menu, labels, 1, "production")
        decision["inference"] = reply
        control = unknown[labels.index(reply["label"])]
    else:
        control = unknown[0]
    return decision | {"control": control}
