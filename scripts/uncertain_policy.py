"""Matched single-action policies. Only the public production order enters this module."""

from __future__ import annotations

from string import ascii_uppercase

from counterfactual import distance, successor
from embodied_p8 import Json
from team_objectives import Coordinator

MODES = ("llm", "deterministic", "hybrid")
BUDGET = 8


def decide(order: Json, team: Coordinator, mode: str, used: int) -> Json:
    """Compare direct model choice, bounded search and model choice after search."""
    if mode not in MODES:
        raise ValueError("Unknown policy")
    stock, goal = frozenset(order["stock"]), frozenset(order["goal"])
    if goal <= stock:
        return {"status": "complete"}
    if used >= BUDGET:
        return {"status": "exhausted"}
    ops = [o for o in order["operations"] if o["machine"] in order["machines"]]
    if len(ops) > 24 or any(
        v != 1
        for group in [
            order["stock"],
            order["goal"],
            *(o[k] for o in ops for k in ("inputs", "outputs", "tools")),
        ]
        for v in group.values()
    ):
        raise ValueError("Expected bounded single-unit order")
    choices = []
    estimates = []
    for i, op in enumerate(ops):
        after = successor(stock, op)
        if after is None:
            continue
        estimate = {"index": i}
        estimates.append(estimate)
        if mode != "llm":
            left = BUDGET - used - 1
            depth = distance(after, goal, ops, left)
            estimate["remaining"] = depth
            if depth is None:
                continue
            estimate["survivors"] = sum(
                distance(after, goal, ops[:j] + ops[j + 1 :], left) is not None for j in range(len(ops))
            )
        choices.append((estimate, after))
    receipt = {"estimates": estimates, "options": len(choices)}
    if not choices:
        return receipt | {"status": "stranded"}
    if mode == "deterministic":
        selected = max(choices, key=lambda pair: (pair[0]["survivors"], -pair[0]["remaining"]))
    elif len(choices) == 1:
        selected = choices[0]
    else:
        aliases = {}

        def names(items: Json) -> str:
            """Avoid exposing persistent handles, seed and resource names."""
            return ",".join(aliases.setdefault(k, f"r{len(aliases)}") for k in items) or "-"

        lines = [
            f"Stock {names(order['stock'])}. Goal {names(order['goal'])}. {BUDGET - used} actions left.",
            *[
                f"job{i} consumes {names(o['inputs'])}, requires {names(o['tools'])}, yields {names(o['outputs'])}"
                for i, o in enumerate(ops)
            ],
            "Choose one job to finish all goals. Conditions may change. Preserve alternatives.",
        ]
        labels = ascii_uppercase[: len(choices)]
        menu = []
        for label, (info, _) in zip(labels, choices, strict=True):
            hint = (
                ""
                if mode == "llm"
                else f", {info['remaining']} more actions, survives {info['survivors']}/{len(ops)} single losses"
            )
            menu.append(f"{label}: job{info['index']}{hint}")
        reply = team.request("\n".join(lines + menu), menu, labels, 1, "production")
        receipt["inference"] = reply
        selected = choices[labels.index(reply["label"])]
    info, after = selected
    return receipt | {
        "status": "proposed",
        "route": [ops[info["index"]]["id"]],
        "expected": dict.fromkeys(sorted(after), 1),
    }
