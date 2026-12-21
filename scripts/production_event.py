"""Apply an evaluator-owned update only at a verified action boundary."""

from __future__ import annotations

from embodied_p8 import Json, digest


def resource(seed: int, key: str) -> str:
    """Match public_order's opaque resource handle."""
    return digest(f"{seed}:resource:{key}".encode())


def reveal(order: Json, bindings: Json, event: Json, seed: int, lots: Json) -> Json:
    """Update public availability, requirements or inspection labels without creating bodies."""
    disabled = set(event["disable"])
    remaining = [op for op in order["operations"] if bindings[op["id"]]["axis"] not in disabled]
    if len(remaining) + len(disabled) != len(order["operations"]):
        raise ValueError("Unknown disabled capability")
    updated = order | {"operations": remaining}
    if "goal" in event:
        updated["goal"] = {resource(seed, k): n for k, n in event["goal"].items()}
    if "reclassify" in event:
        change = event["reclassify"]
        old, new = (resource(seed, change[k]) for k in ("from", "to"))
        if "inspection" in updated:
            pending = updated.pop("inspection")
            if old != pending["source"] or new not in pending["outcomes"]:
                raise ValueError("Undeclared reading")
        if old not in lots or new in lots:
            raise ValueError("Invalid inspection input")
        lots[new] = lots.pop(old)
        updated["stock"] = dict.fromkeys(lots, 1)
    return updated


def public_inspection(spec: Json, bindings: Json, seed: int) -> Json:
    """Encode possible readings and observation actions without selecting an outcome."""
    probe = spec["inspection"]
    axes = set(probe["axes"])
    ids = [key for key, op in bindings.items() if op["axis"] in axes]
    outcomes = probe["outcomes"]
    source = probe["source"]
    if (
        not ids
        or len(ids) != len(axes)
        or source not in spec["units"]
        or set(outcomes).intersection(spec["units"])
        or len(outcomes) != len(set(outcomes))
        or any(
            source in op["inputs"]
            or (set(outcomes).intersection(op["outputs"]) and not set(outcomes).intersection(op["inputs"]))
            for op in bindings.values()
        )
    ):
        raise ValueError("Invalid inspection contract")
    return {
        "inspection": {
            "operations": ids,
            "source": resource(seed, source),
            "outcomes": [resource(seed, k) for k in outcomes],
        }
    }


def due(order: Json, event: Json, key: str, step: int) -> bool:
    """Trigger once on a released probe, or at a legacy scheduled boundary."""
    if "after" in event:
        return step == event["after"]
    return key in order.get("inspection", {}).get("operations", [])
