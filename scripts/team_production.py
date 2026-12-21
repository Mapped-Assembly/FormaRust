"""Select executable capability waves from an opaque production objective."""

from __future__ import annotations

from collections.abc import Iterator
from itertools import permutations
from string import ascii_uppercase

from embodied_p8 import Json, digest
from live_travel import companion
from physical_sandboxes import public_order
from team_llm import Recorded
from team_objectives import Coordinator


def catalog(spec: Json, seed: int) -> tuple[Json, Json]:
    """Separate public dependencies from private physical bindings."""
    operations = [
        {
            "id": o["axis"],
            "machine": o["machine"],
            "tools": o.get("tools", {}),
            "inputs": o["inputs"],
            "outputs": o["outputs"],
        }
        for o in spec["capabilities"]
    ]
    order = public_order(
        {
            "machines": sorted({o["machine"] for o in operations}),
            "stock": dict.fromkeys(spec["units"], 1),
            "goal": spec["goal"],
            "operations": operations,
        },
        seed,
    )
    bindings = {digest(f"{seed}:op:{op['axis']}".encode()): op for op in spec["capabilities"]}
    if len(bindings) != len(operations):
        raise ValueError("Duplicate capability")
    return order, bindings


def ready(order: Json) -> list[str]:
    """Backchain from unmet goals through consumed inputs and reusable tools."""
    stock = order["stock"]
    needed = set(order["goal"]) - stock.keys()
    while True:
        before = len(needed)
        for op in order["operations"]:
            if needed.intersection(op["outputs"]):
                needed.update((op["inputs"].keys() | op["tools"].keys()) - stock.keys())
        if len(needed) == before:
            break
    return [
        op["id"]
        for op in order["operations"]
        if needed.intersection(op["outputs"])
        and op["machine"] in order["machines"]
        and all(stock.get(k, 0) >= n for req in ("inputs", "tools") for k, n in op[req].items())
    ]


def select(order: Json, bindings: Json, team: Coordinator, staged: str | None) -> Json:
    """Let the model choose ready work. Recheck staged work against verified inventory."""
    stock = order["stock"]
    if all(stock.get(k, 0) >= v for k, v in order["goal"].items()):
        if staged is not None:
            raise ValueError("Pending assignment at completion")
        return {"status": "complete"}
    ids = ready(order)
    ops = {o["id"]: o for o in order["operations"]}
    if not ids or staged is not None and staged not in ids:
        raise ValueError("No ready production assignment")
    result = {"status": "proposed"}
    if staged is not None:
        route = [staged]
    else:
        if len(ops) > 24:
            raise ValueError("Production catalog too large")
        choices = [[a, b] for a, b in permutations(ids, 2) if companion(order, [a, b], bindings)] + [
            [a] for a in ids
        ]
        if len(choices) > 26:
            raise ValueError("Production menu too large")
        names = {k: f"job{i}" for i, k in enumerate(ops)}
        machines = {k: f"robot{i}" for i, k in enumerate(order["machines"])}
        resources = {}

        def describe(items: Json) -> str:
            """Use short aliases for public resource handles."""
            return (
                ",".join(f"{v}*" + resources.setdefault(k, f"r{len(resources)}") for k, v in items.items())
                or "-"
            )

        menu = [
            f"{letter}: " + " + ".join(names[k] for k in wave)
            for letter, wave in zip(ascii_uppercase, choices)
        ]
        text = "\n".join(
            [
                f"Finish goal {describe(order['goal'])}. Verified stock {describe(stock)}.",
                *[
                    f"{names[k]} by {machines[o['machine']]} consumes {describe(o['inputs'])}, requires {describe(o['tools'])}, yields {describe(o['outputs'])}"
                    for k, o in ops.items()
                ],
                "Choose next ready assignment. Plus stages independent robots together. Minimize trips under interference.",
                *menu,
            ]
        )
        labels = ascii_uppercase[: len(menu)]
        receipt = team.request(text, menu, labels, 1, "production")
        route = choices[labels.index(receipt["label"])]
        result["inference"] = receipt
    op = ops[route[0]]
    return result | {
        "route": route,
        "expected": {k: v for k, v in stock.items() if k not in op["inputs"]} | op["outputs"],
    }


def reconstruct(session: Json, spec: Json, leader: Coordinator, receipt: Recorded) -> Iterator[int]:
    """Interleave saved model calls with the material history, checking every inventory change."""
    order, bindings = catalog(spec, session["production_seed"])
    staged = None
    complete = False
    actions = []
    for row in session["decisions"]:
        answer = row["decision"]
        index = answer["history_index"]
        if type(index) is not int or index < 0:
            raise ValueError("Invalid production boundary")
        yield index
        if complete or row["request"] != order:
            raise ValueError("Production inventory mismatch")
        receipt.record = answer
        expected = select(order, bindings, leader, staged)
        if answer != expected | {"history_index": index}:
            raise ValueError("Production decision mismatch")
        complete = expected["status"] == "complete"
        if not complete:
            route = expected["route"]
            staged = route[1] if len(route) > 1 else None
            actions.extend(bindings[route[0]]["axis"] + suffix for suffix in ("-during", "-after"))
            order = order | {"stock": expected["expected"]}
    observed = [
        r["command"]["action"]["action_id"] for r in session["trace"]["timeline"] if r["tool"] == "dispatch"
    ]
    if not complete or actions != [a for a in observed if a.endswith(("-during", "-after"))]:
        raise ValueError("Missing or reordered production strokes")


def verify_lots(report: Json, spec: Json, seed: int) -> None:
    """Trace consumed material bodies to final lots without consuming reusable tools."""
    lots = {digest(f"{seed}:resource:{k}".encode()): [body] for k, body in spec["units"].items()}
    for step in report["production"]:
        decision = step["decision"]
        if decision["status"] == "complete":
            break
        operation = next(op for op in step["request"]["operations"] if op["id"] == decision["route"][0])
        members = [body for key in operation["inputs"] for body in lots.pop(key)]
        output = next(iter(operation["outputs"]))
        if output in lots:
            raise ValueError("Duplicate production lot")
        lots[output] = members
    if lots != report["lots"]:
        raise ValueError("Production lot mismatch")
