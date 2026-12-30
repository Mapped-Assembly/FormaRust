"""Pinned Aegis geometry shared by the assembly and motion builders."""

from typing import Any

LAYER = {
    "model": "exterior_skin_offset_v1",
    "inner_mm": 2.5,
    "outer_mm": 4.5,
    "thickness_mm": 2,
    "faces": 26_756,
}
# The #386 guards are part of the baseline. New faces end each physical
# half independently, in bone order. The viewer uses both cut positions.
FRONT_ADDED = [0, 0, 8, 4, 8, 16, 8, 16, 12, 12, 12, 16, 8, 16, 12, 12, 12]
REAR_ADDED = [4, 8, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 4, 0]
BASE_FRONT = (12_692, 12_704)
BASE_REAR = (9_992, 10_020)


def face_counts(pilot: int) -> tuple[int, int]:
    """Return expected front and rear counts for a zero-based pilot."""
    return BASE_FRONT[pilot] + sum(FRONT_ADDED), BASE_REAR[pilot] + sum(REAR_ADDED)


def validate_layer(trace: dict[str, Any], replay: dict[str, Any]) -> None:
    """Reject stale evidence or a viewer using a different protective layer."""
    if trace.get("coverage") != LAYER or replay.get("coverage") != LAYER:
        raise ValueError("Expected the verified outer envelope over the entire pilot")


def validate_exposure(audits: list[dict[str, Any]], poses: int) -> None:
    """Account for all six projections at every locked pose."""
    if len(audits) != poses:
        raise ValueError("Missing pose coverage")
    rigid = improved = rays = 0
    for audit in audits:
        views = audit["views"]
        if audit["pitch_mm"] != 8 or set(views) != {"front", "back", "+x", "-x", "top", "bottom"}:
            raise ValueError("Expected six directions on the 8 mm grid")
        guards = gained = total = 0
        for direction, sample in views.items():
            n = sample["samples"]
            first, a, b = sample["initial_rigid"], sample["before_rigid"], sample["after_rigid"]
            if (any(type(x) is not int for x in sample.values()) or n <= 0 or not 0 <= first <= a <= b <= n
                    or sample["before_exposed"] != n-a or sample["after_exposed"] != n-b
                    or sample["backed"] != n-b or sample["uncovered"] != 0):
                raise ValueError("Uncovered skin or inconsistent projected counts")
            if direction in ("+x", "-x") and (a-first)*10 < n:
                raise ValueError("Missing the #386 side guard gain over #385")
            guards += a-first
            if a == b:
                raise ValueError("No extra rigid coverage in one projection")
            rigid += b
            gained += b-a
            total += n
        if guards*20 < total or gained*20 < total:
            raise ValueError("Rigid coverage gain below 5 percentage points")
        improved += gained
        rays += total
    if rays == 0 or 2*rigid < rays or 100*improved < 12*rays:
        raise ValueError("Expected at least 50% rigid coverage and 12 points gained per pilot")
