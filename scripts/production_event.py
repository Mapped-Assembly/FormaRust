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
        if old not in lots or new in lots:
            raise ValueError("Invalid inspection input")
        lots[new] = lots.pop(old)
        updated["stock"] = dict.fromkeys(lots, 1)
    return updated
