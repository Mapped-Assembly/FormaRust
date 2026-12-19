"""Bounded counterfactual inventory search for single-unit production orders."""

from __future__ import annotations

from collections import deque
from string import ascii_uppercase

from embodied_p8 import Json
from team_objectives import Coordinator
from team_production import ready

CAP = 256


def successor(stock: frozenset[str], op: Json) -> frozenset[str] | None:
    """Consume inputs, retain tools and reject duplicate output identities."""
    if not (op["inputs"].keys() | op["tools"].keys()) <= stock:
        return None
    remaining = stock.difference(op["inputs"])
    if remaining.intersection(op["outputs"]):
        return None
    return remaining.union(op["outputs"])


def distance(start: frozenset[str], goal: frozenset[str], ops: list[Json], limit: int) -> int | None:
    """Measure minimum further strokes. Distinguish an inconclusive search from a dead end."""
    queue = deque([(start, 0)])
    seen = {start}
    while queue:
        stock, depth = queue.popleft()
        if goal <= stock:
            return depth
        if depth >= limit:
            continue
        for op in ops:
            after = successor(stock, op)
            if after is None or after in seen:
                continue
            if goal <= after:
                return depth + 1
            if len(seen) >= CAP:
                raise ValueError("Counterfactual search limit")
            seen.add(after)
            queue.append((after, depth + 1))
    return None


def plan(order: Json, team: Coordinator) -> Json:
    """Score each ready move using only the current public catalog and remaining budget."""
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
        raise ValueError("Expected bounded single-unit catalog")
    stock = frozenset(order["stock"])
    goal = frozenset(order["goal"])
    if goal <= stock:
        return {"status": "complete"}
    left = min(8, team.limit) - team.calls
    if left <= 0:
        raise ValueError("Team inference budget exhausted")
    candidates = set(ready(order))
    estimates = []
    choices = []
    for i, op in enumerate(ops):
        if op["id"] not in candidates:
            continue
        after = successor(stock, op)
        depth = None if after is None else distance(after, goal, ops, left - 1)
        estimate = {"operation": op["id"], "remaining": depth}
        estimates.append(estimate)
        if depth is None:
            continue
        # Count distinct single capability losses that still allow completion.
        survivors = sum(
            distance(after, goal, ops[:j] + ops[j + 1 :], left - 1) is not None for j in range(len(ops))
        )
        estimate["survivors"] = survivors
        choices.append((i, op, after, depth, survivors))
    result = {"counterfactuals": estimates}
    if not choices:
        return result | {"status": "stranded"}
    menu = [
        f"{letter}: job{i}, {depth} more actions, survives {count}/{len(ops)} possible single losses"
        for letter, (i, _, _, depth, count) in zip(ascii_uppercase, choices)
    ]
    aliases = {}

    def describe(group: Json) -> str:
        """Expose only short local resource handles."""
        return ",".join(aliases.setdefault(key, f"r{len(aliases)}") for key in group) or "-"

    text = "\n".join(
        [
            f"Stock {describe(order['stock'])}. Goal {describe(order['goal'])}.",
            *[
                f"job{i} consumes {describe(o['inputs'])}, requires {describe(o['tools'])}, yields {describe(o['outputs'])}"
                for i, o in enumerate(ops)
            ],
            "Choose a viable next operation. Prefer resilience to future losses, then fewer actions.",
            *menu,
        ]
    )
    labels = ascii_uppercase[: len(choices)]
    receipt = team.request(text, menu, labels, 1, "production")
    _, chosen, after, _, _ = choices[labels.index(receipt["label"])]
    return result | {
        "status": "proposed",
        "route": [chosen["id"]],
        "inference": receipt,
        "expected": dict.fromkeys(sorted(after), 1),
    }
