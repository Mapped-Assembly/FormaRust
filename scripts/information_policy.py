"""An information-aware hybrid over an opaque catalog with one pending observation."""

from __future__ import annotations

from collections import deque
from string import ascii_uppercase

from counterfactual import CAP, distance, successor
from embodied_p8 import Json
from team_objectives import Coordinator
from uncertain_policy import BUDGET, decide


def classify(order: Json, team: Coordinator, used: int) -> Json:
    """Distinguish missing evidence, proven infeasibility and budget exhaustion."""
    stock = frozenset(order["stock"])
    goal = frozenset(order["goal"])
    ops = [o for o in order["operations"] if o["machine"] in order["machines"]]
    if len(ops) > 24 or any(
        n != 1
        for group in [
            order["stock"],
            order["goal"],
            *(o[k] for o in ops for k in ("inputs", "outputs", "tools")),
        ]
        for n in group.values()
    ):
        raise ValueError("Expected single-unit order")
    if goal <= stock:
        return {"status": "complete"}
    pending = order.get("inspection")
    triggers = set(pending["operations"]) if pending else set()
    ordinary = [o for o in ops if o["id"] not in triggers]
    # Exhaust the finite graph before concluding impossibility. A state cap error
    # remains an error, never a certificate of infeasibility.
    direct = distance(stock, goal, ordinary, CAP)
    left = BUDGET - used
    if direct is not None and direct <= left:
        return decide(order | {"operations": ordinary}, team, "hybrid", used) | {"basis": "known"}
    if not pending:
        return {"status": "impossible" if direct is None else "exhausted"}

    source = pending["source"]
    outcomes = pending["outcomes"]
    if not 2 <= len(outcomes) <= 8 or len(set(outcomes)) != len(outcomes) or source not in stock:
        raise ValueError("Malformed inspection")
    queue = deque([(stock, 0, None)])
    seen = {stock}
    candidates = []
    possible = direct is not None
    while queue:
        state, depth, first = queue.popleft()
        for index, op in enumerate(ops):
            after = successor(state, op)
            if after is None or source not in after:
                continue
            start = index if first is None else first
            if op["id"] in triggers:
                if after.intersection(outcomes):
                    raise ValueError("Ambiguous inspection lot")
                lengths = [distance((after - {source}) | {v}, goal, ops, CAP) for v in outcomes]
                possible |= any(n is not None for n in lengths)
                feasible = [n for n in lengths if n is not None and depth + 1 + n <= left]
                if feasible:
                    # Preserve the most outcomes, then minimize work before learning.
                    candidates.append(((len(feasible), -depth, -max(feasible)), start))
            elif after not in seen:
                if len(seen) >= CAP:
                    raise ValueError("Inspection search limit")
                seen.add(after)
                queue.append((after, depth + 1, start))
    if not candidates:
        return {"status": "exhausted" if possible else "impossible"}
    best = max(score for score, _ in candidates)
    options = sorted({i for score, i in candidates if score == best})
    result = {
        "status": "proposed",
        "basis": "missing_information",
        "options": len(options),
        "reachable_outcomes": best[0],
        "total_outcomes": len(outcomes),
        "steps_to_observe": 1 - best[1],
    }
    choice = options[0]
    if len(options) > 1:
        labels = ascii_uppercase[: len(options)]
        aliases = {}

        def describe(group: Json) -> str:
            """Expose short aliases only."""
            return ",".join(aliases.setdefault(k, f"r{len(aliases)}") for k in group) or "-"

        lines = [
            f"Stock {describe(order['stock'])}. Goal {describe(order['goal'])}.",
            f"Inspect {describe([source])} to learn one of {describe(outcomes)}.",
        ]
        for i, o in enumerate(ops):
            lines.append(
                f"job{i} uses {describe(o['inputs'])}, needs {describe(o['tools'])}, makes {describe(o['outputs'])}"
                + (" and inspects" if o["id"] in triggers else "")
            )
        menu = [f"{label}: job{i}" for label, i in zip(labels, options, strict=True)]
        reply = team.request(
            "\n".join(lines + ["Choose the next job to obtain information."] + menu),
            menu,
            labels,
            1,
            "production",
        )
        result["inference"] = reply
        choice = options[labels.index(reply["label"])]
    selected = ops[choice]
    return result | {
        "route": [selected["id"]],
        "expected": dict.fromkeys(sorted(successor(stock, selected)), 1),
    }
