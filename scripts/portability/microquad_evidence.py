"""Verify the installed microquad's measured assembly and inventory independently."""

from __future__ import annotations

import json
import math
from collections import Counter
from pathlib import Path
from typing import Any

Json = dict[str, Any]


def stock(plan: Json, state: Json, completed: bool, tick: int) -> None:
    """Reconcile the entire serialized kit with a single optional transformation."""
    kit = {item["id"]: item for item in plan["kit"]}
    bodies = {part["part"] for part in plan["joints"] + plan["seats"]} | {plan["frame"]}
    assert len(kit) == len(bodies) == len(plan["kit"]) == 18
    assert bodies == {item["body"] for item in kit.values()}
    assert state["kit"] == plan["kit"] and state["product"] == plan["product"]
    assert state["verified"] == (18 if completed else 0) and state["virtual"] == 0
    assert state["held"] == (0 if completed else 18)
    assert sorted(state["reservations"]) == ([] if completed else sorted(kit))
    assert sorted(state["lineage"]) == (sorted(kit) if completed else [])

    history = state["lifecycle"]
    initial = {row["entity"]["id"]: row for row in history["initial"]}
    assert initial.keys() == kit.keys() and len(history["initial"]) == 18
    for key, item in kit.items():
        assert initial[key]["source"] == item["source"]
        assert initial[key]["entity"]["components"] == [
            {"material": item["material"], "unit": "piece", "quantity": 1}
        ]
    if not completed:
        assert not history["events"]
        return
    (event,) = history["events"]
    assert event["tick"] == tick and event["expected_revision"] == 0
    action = event["action"]
    assert action["kind"] == "transform" and sorted(action["inputs"]) == sorted(kit)
    (product,) = action["outputs"]
    assert product["id"] == plan["product"] and product["id"] not in kit
    output: Counter[str] = Counter()
    for component in product["components"]:
        assert component["unit"] == "piece" and component["quantity"] > 0
        output[component["material"]] += component["quantity"]
    assert output == Counter(item["material"] for item in kit.values())


def mechanics(project: Path, state: Json, feedback: Json, *, raised: bool) -> None:
    """Measure every mounted part from raw body coordinates and contact forces."""
    plan = json.loads((project / "configuration.json").read_bytes())["live_assembly"]
    obs = feedback["observations"]
    assert obs["body_contact_pairs_complete"] == obs["contact_pairs_complete"] == 1
    force, frame, bed = plan["minimum_n"], plan["frame"], plan["bed"]

    def contact(a: str, b: str) -> float:
        """Read a symmetric force pair from the complete MuJoCo contact report."""
        key = json.dumps(sorted([a, b]), separators=(",", ":"))
        return obs.get(f"body_contact:{key}", 0)

    def aligned(spec: Json, reading: Json) -> bool:
        """Compare all three part coordinates to the moving reference frame."""
        delta = [
            obs[f"body:{spec['part']}:{axis}_mm"] - obs[f"body:{frame}:{axis}_mm"]
            for axis in "xyz"
        ]
        error = math.dist(delta, spec["seat_mm"])
        assert math.isclose(error, reading["error_mm"], abs_tol=1e-9)
        return error <= plan["alignment_mm"]

    assert len(state["joints"]) == 4 and len(state["seats"]) == 13
    for spec, seat in zip(plan["seats"], state["seats"], strict=True):
        part = seat["part"]
        assert part == spec["part"] and aligned(spec, seat) and seat["seated"]
        assert seat["drop_mm"] > plan["alignment_mm"]
        assert seat["support_n"] == contact(part, spec["support"]) >= force
        assert seat["gate_n"] == contact(part, spec["gate_axis"].removeprefix("axis-")) == 0
    lift = plan["lift_axis"].removeprefix("axis-")
    for spec, joint in zip(plan["joints"], state["joints"], strict=True):
        part = joint["part"]
        assert part == spec["part"] and aligned(spec, joint) and joint["retained"]
        assert joint["latch_n"] == contact(part, spec["latch"]) >= force
        assert joint["peak_driver_n"] >= force and joint["travel_mm"] > plan["alignment_mm"]
        assert joint["unlock_n"] == contact(spec["latch"], "unlock") == 0
        assert joint["driver_n"] == contact(part, spec["driver_axis"].removeprefix("axis-")) == 0
        if raised:
            assert contact(part, bed) == 0 and contact(part, frame) >= force
            assert joint["pad_n"] == contact(part, lift) >= plan["load_n"]
        else:
            assert contact(part, lift) == 0 and contact(part, bed) >= force
    measured = state["measurements"]
    assert measured["frame_support_n"] == contact(frame, bed)
    assert math.isclose(measured["load_n"], sum(j["pad_n"] for j in state["joints"]))
    if raised:
        assert contact(frame, bed) == 0 and measured["lift_mm"] >= plan["minimum_lift_mm"]
        assert measured["load_n"] >= len(plan["joints"]) * plan["load_n"]
    else:
        assert contact(frame, bed) >= force and abs(measured["lift_mm"]) <= plan["alignment_mm"]


def microquad_evidence(project: Path, variant: str, start: Json, end: Json, result: Json) -> Json:
    """Check the ordered controller, release, proof dwell and any adverse outcome."""
    plan = json.loads((project / "configuration.json").read_bytes())["live_assembly"]
    assert start["profile"] == end["profile"] == "interactive-assembly/1"
    assert start["tick"] == 0 and end["tick"] == result["tick"] > 0
    assert result["inventory"] == end["inventory"]
    before, state = (record["inventory"]["assembly"] for record in (start, end))
    assert before["status"] == "running" and not before["trace"]
    success = variant == "clear"
    assert result["acceptance"] == "verified_assembly" and result["accepted"] == success
    assert result["rejection"] == (None if success else "UNCONFIRMED")
    assert state["status"] == ("completed" if success else "blocked")
    stock(plan, before, False, 0)
    stock(plan, state, success, end["tick"])

    trace, measured = state["trace"], state["measurements"]
    assert trace[-1]["tick"] == end["tick"] and trace[-1]["verified"] == success
    assert state["stage_count"] == len(plan["steps"]) == 13
    # A dwell over N simulation intervals needs N + 1 consecutive samples.
    dwell = math.ceil(plan["dwell_s"] / end["timestep"]) + 1
    for stage, (row, move) in enumerate(zip(trace, end["moves"], strict=True)):
        step = plan["steps"][stage]
        assert row["stage"] == stage and row["phase"] == step["phase"]
        assert move["request"]["parameters"] == step["position"]
        assert row["motion"] == move["status"] == "completed"
        assert abs(row["tick"] * end["timestep"] - move["time_s"]) < 1e-8
        if success or stage < len(trace) - 1:
            assert row["verified"] and row["cause"] is None and row["settled_ticks"] >= dwell
        else:
            assert row["cause"] == {
                "misaligned": "header-r", "missed-drive": "mount-2",
                "missing-pin": "mount-3", "low-shoe": "mount-4",
            }[variant]
    if success:
        assert len(trace) == len(plan["steps"])
        assert [row["phase"] for row in trace[-2:]] == ["proof", "return"]
        proof = trace[-2]
        assert proof["lift_mm"] >= plan["minimum_lift_mm"] and proof["frame_support_n"] == 0
        assert proof["load_n"] >= measured["minimum_load_n"] >= len(plan["joints"]) * plan["load_n"]
        assert measured["proof_ticks"] == proof["settled_ticks"] >= dwell
        assert measured["maximum_error_mm"] <= plan["alignment_mm"]
        assert proof["aligned"] and proof["retained"] and all(s["seated"] for s in proof["seats"])
        for mount in proof["joints"]:
            assert mount["retained"] and mount["bed_n"] == 0 and mount["frame_n"] >= plan["minimum_n"]
            assert mount["pad_n"] >= plan["load_n"]
        mechanics(project, state, result["feedback"], raised=False)
    elif variant == "misaligned":
        header = next(s for s in state["seats"] if s["part"] == "header-r")
        assert trace[-1]["phase"] == "feed" and header["error_mm"] > plan["alignment_mm"]
        assert header["support_n"] >= plan["minimum_n"]
    elif variant == "missed-drive":
        mount = state["joints"][1]
        assert trace[-1]["phase"] == "insert" and mount["error_mm"] > plan["alignment_mm"]
        assert mount["driver_n"] >= plan["minimum_n"]
    elif variant == "missing-pin":
        mount = state["joints"][2]
        assert trace[-1]["phase"] == "release" and not mount["retained"] and mount["latch_n"] == 0
    else:
        assert variant == "low-shoe" and trace[-1]["phase"] == "proof"
        # Three shoes can still raise the board when the fourth misses.
        assert measured["lift_mm"] >= plan["minimum_lift_mm"] and measured["frame_support_n"] == 0
        assert state["joints"][3]["pad_n"] == 0 and all(j["pad_n"] > 0 for j in state["joints"][:3])
    return {
        "verified": state["verified"], "held": state["held"], "lineage_inputs": state["lineage"],
        "peak_lift_mm": measured["peak_lift_mm"], "minimum_load_n": measured["minimum_load_n"],
        "proof_ticks": measured["proof_ticks"], "phase": state["phase"], "cause": trace[-1]["cause"],
        "boundaries": [row["tick"] for row in trace],
    }
