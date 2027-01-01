"""Reconcile production receipts against the original orders and measured MuJoCo contacts."""

from __future__ import annotations

import json
import math
from collections import Counter
from pathlib import Path
from typing import Any

from evidence import body_force

Json = dict[str, Any]
PRODUCTION = {
    "brackets": {
        "weak-press": [(".//position[@name='servo-jig-press']", "forcerange", "-.18 .18")],
        "weak-quill": [(".//position[@name='servo-quill']", "forcerange", "-.12 .12")],
        "no-spin": [(".//position[@name='servo-spindle']", "forcerange", "-.00001 .00001")],
        "missing-lock": [(".//geom[@name='toe-2']", "size", ".002 .002 .001")],
    },
    "gantry-shelter": {"missed-grip": [(".//geom[@name='shell-anchor-2']", "size", ".012 .015 .015")]},
    "gantry-brackets": {"slip": [(".//default/geom", "friction", ".001 .005 .0001")]},
    "gantry-freight": {"low-stack": [(".//geom[@name='shell-parcel-1']", "size", ".015 .015 .012")]},
}
RESUME_PRODUCTION = {"brackets-clear", "gantry-freight-clear"}
ROUTES = {
    "brackets": ["assemble-jig", "drill", "drill", "fasten", "fasten"],
    "shelter": ["secure", "lift", "cover"],
    "freight": ["weigh", "weigh", "weigh", "wrap", "release"],
}


def ledger(order: Json, before: Json, state: Json, boundaries: list[int]) -> None:
    """Rebuild active units and tools from the stock, admitting one batch per physical boundary."""
    lots = before["lots"].copy()
    assert before["stock"] == order["stock"] == dict(Counter(l["resource"] for l in lots.values()))
    assert not before["receipts"] and not before["scrap"]
    identities = set(lots)
    parts = [body for lot in lots.values() for body in lot["bodies"]]
    assert len(parts) == len(set(parts)) and all(k in lot["bodies"] for k, lot in lots.items())
    catalog = {op["id"]: op for op in order["operations"]}
    scrap = []

    def eligible(batch: Json) -> Json:
        """Count each distinct input and tool in the live, pre-consumption inventory."""
        op = catalog[batch["operation"]]
        assert batch["machine"] == op["machine"] and op["machine"] in order["machines"]
        ids = batch["inputs"] + batch["tools"]
        assert len(ids) == len(set(ids)) and batch["output"] not in identities
        for kind in ("inputs", "tools"):
            assert dict(Counter(lots[k]["resource"] for k in batch[kind])) == op.get(kind, {})
        return op

    for receipt, tick in zip(state["receipts"], boundaries, strict=True):
        assert receipt["tick"] == tick
        op = eligible(receipt)
        bodies = [body for key in receipt["inputs"] for body in lots.pop(key)["bodies"]]
        assert op["outputs"] == {receipt["resource"]: 1}
        core = None
        if state["kind"] == "machining" and op["id"] == "drill":
            (core,) = [body for body in bodies if body.startswith("core-")]
            bodies.remove(core)
            scrap.append(core)
        assert receipt["scrap"] == core and sorted(receipt["bodies"]) == sorted(bodies)
        lots[receipt["output"]] = {"resource": receipt["resource"], "bodies": receipt["bodies"]}
        identities.add(receipt["output"])
    assert lots == state["lots"] and state["scrap"] == scrap
    assert state["stock"] == dict(Counter(l["resource"] for l in lots.values()))
    assert state["verified"] == len(boundaries)
    if state["held"]:
        assert eligible(state["reservation"])["id"] == state["operation"]
    else:
        assert state["reservation"] is None
    assert all(state["stock"].get(k) == n for k, n in order["goal"].items()) == (state["held"] == 0)


def position(feedback: Json, body: str) -> list[float]:
    """Read the independently reported body origin in millimetres."""
    return [feedback["observations"][f"body:{body}:{axis}_mm"] for axis in "xyz"]


def stacks(
    hardware: Json,
    row: Json,
    cells: dict[tuple[int, int], list[str]],
    feedback: Json | None = None,
) -> None:
    """Independently reconstruct every support chain using the original sandbox thresholds."""
    readings = {item["body"]: item for item in row["stacks"]}
    assert len(readings) == len(row["stacks"]) == len(hardware["units"])
    for cell, bodies in cells.items():
        support = hardware["floor"]
        for index, body in enumerate(bodies):
            read = readings.pop(body)
            target = [*cell, 15 + 30 * index]
            assert read["goal_mm"] == target and math.dist(read["position_mm"], target) < 5
            assert read["support"] == support
            weight = 0.025 * 9.81 * (len(bodies) - index)
            assert math.isclose(read["expected_n"], weight)
            assert abs(read["support_n"] - weight) < 0.02
            assert max(read["left_n"], read["right_n"]) < 0.01
            assert read["speed_m_s"] < 0.01 and read["angular_speed_rad_s"] < 0.1
            if feedback:
                assert read["position_mm"] == position(feedback, body)
                assert read["support_n"] == body_force(feedback, body, support)
                for jaw in ("left", "right"):
                    assert read[jaw + "_n"] == body_force(feedback, body, hardware[jaw])
            support = body
    assert not readings


def gantry(plan: Json, before: Json, state: Json, result: Json, dt: float, variant: str) -> Json:
    """Check actual top-down transfers and release dwells before each lot transformation."""
    g = plan["gantry"]
    locations = {unit["body"]: tuple(unit["cell_mm"]) for unit in g["units"]}
    assert before["lots"] == {
        u["body"]: {"resource": u["resource"], "bodies": [u["body"]]} for u in g["units"]
    }
    cells = {cell: [body] for body, cell in locations.items()}
    assert len(cells) == len(g["units"])
    trace = state["trace"]
    home = trace[0]
    assert home["phase"] == "home" and home["verified"]
    stacks(g, home, cells)
    cursor = 1
    boundaries: list[int] = []
    transfers = []
    for batch in g["batches"]:
        sources = [locations.pop(lot) for lot in batch["inputs"]]
        target = tuple(batch["target_mm"])
        if len(sources) > 1:
            assert sources.pop(0) == target
        else:
            assert target not in cells
        dest = cells.setdefault(target, [])
        for source in sources:
            while cells[source]:
                body = cells[source].pop()
                start_z = 15 + 30 * len(cells[source])
                dest.append(body)
                for phase in ("index", "descend", "grip", "lift", "carry", "place", "release", "retract"):
                    row = trace[cursor]
                    cursor += 1
                    assert row["phase"] == phase and row["payload"] == body
                    assert row["operation"] == batch["operation"]
                    if not row["verified"]:
                        assert cursor == len(trace) and variant != "clear"
                        assert (phase, body) == {
                            "missed-grip": ("grip", "anchor-2"),
                            "slip": ("lift", "bushing-1"),
                            "low-stack": ("retract", "parcel-2"),
                        }[variant]
                        assert row["position_mm"] == position(result["feedback"], body)
                        if variant == "low-stack":
                            # The low parcel still carries the correct weight. Reject the
                            # bad stack height without crediting the partially moved wrap.
                            assert len(transfers) == 4 and row["settle_ticks"] == 0
                            assert row["position_mm"][2] < 70
                            assert abs(body_force(result["feedback"], body, "parcel-1") - 0.025 * 9.81) < 0.02
                        else:
                            assert min(row["left_n"], row["right_n"]) < 0.01
                            assert row["position_mm"][2] < start_z + 35
                        assert state["reservation"]["inputs"] == batch["inputs"]
                        ledger(plan["order"], before, state, boundaries)
                        return {"transfers": len(transfers), "payload": body, "phase": phase}
                    if phase in ("grip", "lift", "carry", "place"):
                        assert min(row["left_n"], row["right_n"]) >= 0.01
                    if phase in ("lift", "carry"):
                        xy = target if phase == "carry" else source
                        assert math.dist(row["position_mm"], [*xy, g["height_mm"]]) < 5
                        assert row["position_mm"][2] >= start_z + 35
                assert row["minimum_grip_n"] >= 0.01
                assert (min(row["lift_ticks"], row["settle_ticks"]) - 1) * dt >= 0.5
                stacks(g, row, cells, result["feedback"] if cursor == len(trace) else None)
                transfers.append(body)
            del cells[source]
        receipt = state["receipts"][len(boundaries)]
        assert receipt["inputs"] == batch["inputs"] and receipt["output"] == batch["output"]
        assert receipt["bodies"] == dest
        boundaries.append(trace[cursor - 1]["tick"])
        locations[batch["output"]] = target
    assert variant == "clear" and cursor == len(trace)
    ledger(plan["order"], before, state, boundaries)
    return {
        "transfers": len(transfers), "payloads": transfers,
        "minimum_grip_n": min(r["minimum_grip_n"] for r in trace if r["phase"] == "retract"),
    }


def tooling(row: Json, feedback: Json) -> None:
    """Cross-check measured contacts and displacements with the solver at a motion boundary."""
    assert row["spindle_deg"] == feedback["positions"]["axis-spindle"]
    assert row["quill_mm"] == feedback["positions"]["axis-quill"]
    assert row["bushing_mm"] == position(feedback, "bushing")
    assert row["press_n"] == body_force(feedback, "jig-press", "bushing")
    assert row["bushing_n"] == body_force(feedback, "fixture-plate", "bushing")
    for index, part in enumerate(row["parts"], 1):
        blank, core, bolt = (f"{name}-{index}" for name in ("blank", "core", "bolt"))
        for name, body in (("blank", blank), ("core", core), ("bolt", bolt)):
            assert part[name + "_mm"] == position(feedback, body)
        for key, a, b in (
            ("bed", blank, "bed"), ("feed", blank, "feed"), ("tool", core, "spindle"),
            ("tray", core, "tray"), ("collar", bolt, f"collar-{index}"),
            ("key", bolt, f"key-{index}"), ("bolt", bolt, blank),
        ):
            assert part[key + "_n"] == body_force(feedback, a, b)


def machining(plan: Json, before: Json, state: Json, result: Json, variant: str, end: Json) -> Json:
    """Count a drilled blank only after ejection, and a keyed bolt only after a loaded proof."""
    trace = state["trace"]
    steps = plan["machining"]["steps"]
    dwell = math.ceil(plan["machining"]["dwell_s"] / end["timestep"]) + 1
    assert len(steps) == 19
    boundaries = []
    proof = []
    for row, step, move in zip(trace, steps[:len(trace)], end["moves"], strict=True):
        phase, lane = step["phase"], step["lane"]
        assert row["phase"] == phase and row["lane"] == lane
        assert move["request"]["parameters"] == step["position"]
        assert row["operation"] == ROUTES["brackets"][len(boundaries)]
        x = -60 if lane == 0 else 60
        part = row["parts"][lane]
        if not row["verified"]:
            assert (phase, lane) == {
                "weak-press": ("assemble", 0),
                "weak-quill": ("bore", 0),
                "no-spin": ("bore", 0),
                "missing-lock": ("proof", 1),
            }[variant]
            if variant == "weak-press":
                assert row["bushing_n"] == 0
            elif variant == "weak-quill":
                assert part["tray_n"] == 0
            elif variant == "no-spin":
                # Even a separated core cannot earn credit without spindle travel.
                assert part["tray_n"] > 0 and part["tool_n"] > 0
                assert abs(row["spindle_deg"]) < 10 and row["cutting_ticks"] == 0
            else:
                assert part["bed_n"] > 0 and part["bolt_n"] == 0
                assert part["bolt_mm"][2] > 25 and part["blank_mm"][2] < 1
            break
        assert row["settled_ticks"] >= row["required_ticks"] == dwell
        if phase == "stage":
            assert row["bushing_mm"][2] > 33
        elif phase == "assemble":
            assert row["press_n"] > 0 and row["bushing_n"] > 0
            assert math.dist(row["bushing_mm"], [x, 0, 23]) < 1
        elif phase in ("feed", "transfer"):
            for load in row["parts"]:
                assert load["bed_n"] > 0 and load["peak_feed_n"] > 0.01
                assert abs(load["blank_mm"][1] - (96 if phase == "transfer" else 0)) < 1
        elif phase in ("bore", "retract"):
            assert row["bushing_n"] > 0 and math.dist(row["bushing_mm"], [x, 0, 23]) < 1
            assert abs(row["spindle_deg"] - 1080 * (lane + 1)) < 1
            assert math.dist(part["core_mm"], [x, 0, -12]) < 1 and part["tray_n"] > 0
            if phase == "bore":
                assert row["quill_mm"] > 51 and row["peak_tool_n"] > 0.3
                assert row["cutting_ticks"] >= dwell and row["cutting_deg"] >= 90
            else:
                assert row["quill_mm"] < 1 and part["tool_n"] == 0
        elif phase == "seat":
            assert part["collar_n"] > 0 and part["bolt_n"] > 0
            assert math.dist(part["bolt_mm"], [x, 96, 8]) < 1
        elif phase == "lock":
            assert part["peak_key_n"] > 0.01 and abs(part["bolt_mm"][0] - x - 14) < 1
        elif phase == "release":
            assert part["key_n"] == 0 and math.dist(part["bolt_mm"], [x + 14, 96, 8]) < 1
        elif phase == "proof":
            assert row["proof_ticks"] >= dwell and row["minimum_proof_n"] > 0.3
            assert part["bed_n"] == 0 and part["collar_n"] > 0.4 and part["bolt_n"] > 0.35
            assert part["blank_mm"][2] > 15 and part["key_n"] == 0
            proof.append(row)
        elif phase == "set":
            assert proof[-1]["lane"] == lane and proof[-1]["tick"] < row["tick"]
            assert part["bed_n"] > 0.4 and part["bolt_n"] > 0.05 and part["collar_n"] == 0
            assert math.dist(part["blank_mm"], [x, 96, 0]) < 1
            assert math.dist(part["bolt_mm"], [x + 14, 96, 8]) < 1
        if phase in ("assemble", "retract", "set"):
            boundaries.append(row["tick"])
    ledger(plan["order"], before, state, boundaries)
    tooling(trace[-1], result["feedback"])
    assert state["stock"].get("bracket", 0) == len(proof)
    assert len(proof) == {"clear": 2, "weak-press": 0, "weak-quill": 0, "no-spin": 0, "missing-lock": 1}[variant]
    return {
        "brackets": len(proof), "scrap": state["scrap"],
        "proof_loads_n": [row["minimum_proof_n"] for row in proof],
        "cutting_ticks": [row["cutting_ticks"] for row in trace if row["phase"] == "bore"],
    }


def production_evidence(project: Path, variant: str, start: Json, end: Json, result: Json) -> Json:
    """Compare an installed project to the source order, receipts and adverse case under test."""
    plan = json.loads((project / "configuration.json").read_bytes())["live_production"]
    source = project.name.removeprefix("gantry-")
    reference = Path(__file__).resolve().parents[2] / "fixtures/production" / f"{source}.json"
    assert plan["order"] == json.loads(reference.read_bytes())
    assert start["profile"] == end["profile"] == "interactive-production/1"
    assert start["tick"] == 0 and end["tick"] == result["tick"] > 0
    assert result["inventory"] == end["inventory"] and result["acceptance"] == "verified_production"
    before, state = (s["inventory"]["production"] for s in (start, end))
    assert before["status"] == "running" and not before["trace"]
    assert before["verified"] == 0 and before["held"] == len(ROUTES[source])
    assert state["virtual"] == 0 and state["held"] + state["verified"] == before["held"]
    success = variant == "clear"
    assert result["accepted"] == success == (state["held"] == 0)
    assert result["rejection"] == (None if success else "UNCONFIRMED")
    assert state["status"] == ("completed" if success else "blocked")
    trace = state["trace"]
    assert trace[-1]["tick"] == end["tick"]
    for stage, (row, move) in enumerate(zip(trace, end["moves"], strict=True)):
        assert row["stage"] == stage and row["motion"] == move["status"]
        assert abs(row["tick"] * end["timestep"] - move["time_s"]) < 1e-8
        assert row["verified"] == (row["cause"] is None) == (success or stage < len(trace) - 1)
    operations = [r["operation"] for r in state["receipts"]]
    assert operations == ROUTES[source][:state["verified"]]
    if project.name == "brackets":
        assert state["kind"] == "machining"
        counts = machining(plan, before, state, result, variant, end)
    else:
        assert state["kind"] == "gantry"
        counts = gantry(plan, before, state, result, end["timestep"], variant)
    if f"{project.name}-{variant}" in RESUME_PRODUCTION:
        if project.name == "brackets":
            counts["resume_tick"] = next(r["tick"] for r in reversed(trace) if r["phase"] == "proof")
        else:
            counts["resume_tick"] = next(r["tick"] for r in trace if r["phase"] == "carry")
    return {
        "operations": operations, "verified": state["verified"], "held": state["held"],
        "stock": state["stock"], "cause": trace[-1]["cause"], **counts,
    }


def pending_production(project: Path, mid: Json, end: Json, feedback: Json) -> None:
    """Do not award a receipt to a part held under load before its release and support check."""
    state = mid["inventory"]["production"]
    final = end["inventory"]["production"]
    trace = state["trace"]
    row = trace[-1]
    assert state["status"] == "running" and mid["tick"] == row["tick"]
    assert trace == final["trace"][:len(trace)] and state["receipts"] == final["receipts"][:state["verified"]]
    assert state["reservation"]["output"] not in state["lots"]
    if project.name == "brackets":
        assert row["phase"] == "proof" and row["lane"] == 1 and state["phase"] == "set"
        assert state["stock"] == {"jig": 1, "bracket": 1, "drilled-blank": 1, "bolt": 1}
        assert state["verified"] == 4 and state["held"] == 1
        tooling(row, feedback)
    else:
        assert project.name == "gantry-freight" and state["verified"] == 0 and state["held"] == 5
        assert row["phase"] == "carry" and state["phase"] == "place"
        assert state["stock"] == {"pallet": 1, "parcel": 3, "seal": 1, "manifest": 1}
        assert row["position_mm"] == position(feedback, row["payload"])
        assert body_force(feedback, row["payload"], "floor") == 0
        for jaw in ("left", "right"):
            assert row[jaw + "_n"] == body_force(feedback, row["payload"], jaw) >= 0.01
