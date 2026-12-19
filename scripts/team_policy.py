"""Choose a material strategy from a private JSON observation, with no simulator access."""

from __future__ import annotations

import json
import sys
from typing import Any

Json = dict[str, Any]


def decide(view: Json) -> Json:
    """Compare holding, broad progress and a limited response to observed reversals."""
    offers = view["offers"]
    capacity = min(view["credits"], view["allowance"])
    if not capacity or not offers:
        return {"strategy": "hold", "reason": "budget" if not capacity else "no opportunity", "choices": []}

    # A lost placement is evidence that committing the entire fleet could waste credits.
    lost = set(view["reversed"])
    ranked = sorted(
        range(len(offers)),
        key=lambda i: (
            offers[i]["load"] in lost,
            -round(offers[i]["gain"] - 0.15 * offers[i]["gap"], 1),
            i,
        ),
    )
    choices = []
    used = set()
    for i in ranked:
        offer = offers[i]
        resources = {offer["actor"], offer["load"]}
        if used & resources:
            continue
        choices.append(i)
        used.update(resources)
        if len(choices) == capacity:
            break

    if any(offers[i]["load"] in lost for i in choices):
        # Test one response before risking other repeatedly displaced loads.
        return {"strategy": "probe", "reason": "placement reversed", "choices": choices[:1]}
    return {"strategy": "advance", "reason": "uncontested progress", "choices": choices}


if __name__ == "__main__":
    json.dump(decide(json.load(sys.stdin)), sys.stdout, allow_nan=False)
