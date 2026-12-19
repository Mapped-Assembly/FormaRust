"""Transfer only a histogram of tool proximity ranks confirmed by physical motion."""

from __future__ import annotations

import math

from change_policy import calibrate
from embodied_p8 import Json
from team_objectives import Coordinator


def validate_store(store: Json) -> None:
    """Reject incompatible schemas, extra fields and non-count values."""
    if (
        not isinstance(store, dict)
        or set(store) != {"version", "counts"}
        or type(store["version"]) is not int
        or store["version"] != 1
        or not isinstance(store["counts"], list)
        or any(type(n) is not int or n < 0 for n in store["counts"])
    ):
        raise ValueError("Invalid probe memory")


def propose(prompt: Json, tested: list[str], team: Coordinator, store: Json) -> Json:
    """Use a unique learned rank once, falling back to the original model for discovery."""
    validate_store(store)
    position = prompt["positions"][prompt["goal"]["object"]]
    controls = prompt["controls"]
    order = sorted(controls, key=lambda k: math.dist(position, controls[k]))
    counts = store["counts"][: len(order)]
    if not tested and counts and max(counts) > 0 and counts.count(max(counts)) == 1:
        choice = {"control": order[counts.index(max(counts))], "source": "memory"}
    else:
        choice = calibrate(prompt, tested, team) | {"source": "discovery"}
    return choice | {"kind": "calibrate", "rank": order.index(choice["control"])}


def learn(store: Json, run: Json) -> Json:
    """Update only from a verified complete stream and a physically confirmed calibration."""
    validate_store(store)
    if run["outcomes"] != ["hit"] * (len(run["outcomes"]) - 1) + ["complete"]:
        return store
    ranks = [s["action"]["rank"] for s in run["history"] if s.get("confirmed")]
    if len(ranks) != 1:
        raise ValueError("Missing unique physical confirmation")
    rank = ranks[0]
    counts = store["counts"].copy()
    counts.extend([0] * (rank + 1 - len(counts)))
    counts[rank] += 1
    return {"version": 1, "counts": counts}
