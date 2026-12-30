"""Pinned Aegis geometry shared by the assembly and motion builders."""

from typing import Any

LAYER = {
    "model": "exterior_skin_offset_v1",
    "inner_mm": 2.5,
    "outer_mm": 4.5,
    "thickness_mm": 2,
    "faces": 26_756,
}
# Front stream additions in bone order. Each side contributes four quads.
RETURNS = [0, 16, 16, 0, 16, 0, 8, 8, 8, 8, 8, 0, 8, 8, 8, 8, 8]
ORIGINAL = (22_556, 22_596)


def validate_layer(trace: dict[str, Any], replay: dict[str, Any]) -> None:
    """Reject stale evidence or a viewer using a different protective layer."""
    if trace.get("coverage") != LAYER or replay.get("coverage") != LAYER:
        raise ValueError("Expected the verified outer envelope over the entire pilot")


def validate_exposure(audits: list[dict[str, Any]], poses: int) -> None:
    """Account for all six projections at every locked pose."""
    if len(audits) != poses:
        raise ValueError("Missing pose coverage")
    for audit in audits:
        views = audit["views"]
        if audit["pitch_mm"] != 8 or set(views) != {"front", "back", "+x", "-x", "top", "bottom"}:
            raise ValueError("Expected six directions on the 8 mm grid")
        gained = total = 0
        for direction, sample in views.items():
            n = sample["samples"]
            a, b = sample["before_rigid"], sample["after_rigid"]
            if (any(type(x) is not int for x in sample.values()) or n <= 0 or not 0 <= a <= b <= n
                    or sample["before_exposed"] != n-a or sample["after_exposed"] != n-b
                    or sample["backed"] != n-b or sample["uncovered"] != 0):
                raise ValueError("Uncovered skin or inconsistent projected counts")
            if direction in ("+x", "-x") and (b-a)*10 < n:
                raise ValueError("Rigid side coverage gain below 10 percentage points")
            gained += b-a
            total += n
        if gained*20 < total:
            raise ValueError("Rigid coverage gain below 5 percentage points")
