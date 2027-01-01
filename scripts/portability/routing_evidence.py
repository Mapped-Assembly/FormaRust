"""Check the installed warehouse and shared-stock workcells against solver and journal evidence."""
from __future__ import annotations

import json
import math
from pathlib import Path
from typing import Any

from evidence import body_force

Json = dict[str, Any]
HOUSINGS = {"material": "housing", "unit": "piece", "quantity": 8}
PORTIONS = {"plate": 600, "washer": 250, "ring": 150}


def steel(mg: int) -> Json:
    """Express an original contention-fixture quantity in the ledger's units."""
    return {"material": "steel", "unit": "mg", "quantity": mg}


def load(row: Json, payload: str) -> Json:
    """Find exactly one instance of this physical payload at the boundary."""
    (item,) = [item for item in row["loads"] if item["payload"] == payload]
    return item


def contact_position(feedback: Json, payload: str, position: list[float]) -> None:
    """Compare a witness to the solver coordinates independently returned by the host."""
    obs = feedback["observations"]
    assert [obs[f"body:{payload}:{axis}_mm"] for axis in "xyz"] == position


def jam_evidence(project: Path, mid: Json, end: Json, feedback: Json) -> None:
    """Observe the actual obstruction and held stock before a single retry."""
    route = mid["inventory"]["routing"]
    trace = route["trace"]
    assert route["status"] == "running" and route["retry"]
    assert route["verified"] == 0 and route["held"] == 3
    assert trace == end["inventory"]["routing"]["trace"][:len(trace)]
    jam = trace[-1]
    assert jam["tick"] == mid["tick"] and jam["cause"] == "obstruction"
    stock = route["stock"]
    if project.name == "warehouse":
        payload, reservation, lot = "pallet-express", "hold-express", "express"
        assert stock["lots"] == {"express": HOUSINGS, "north": HOUSINGS}
        assert stock["warehouse"]["receiving"] == 2
        assert body_force(feedback, payload, "fork") > 0.3
    else:
        payload, reservation, lot = "steel-plate", "a", "blank"
        assert stock["lots"] == {"blank": steel(1000)}
        assert stock["revision"] == 1 and stock["reservations"]["a"]["owner"] == "east"
        assert body_force(feedback, "clamp", "shoe") > 0
    assert list(stock["reservations"]) == [reservation]
    assert stock["reservations"][reservation]["lot"] == lot
    assert body_force(feedback, payload, "gate") > 0
    contact_position(feedback, payload, load(jam, payload)["position_mm"])


def warehouse(plan: Json, route: Json, variant: str, feedback: Json) -> Json:
    """Reconcile two receiving slots, a single fork and every released shipment."""
    stock, trace = route["stock"], route["trace"]
    loads = {item["lot"]: item for item in plan["transport"]["loads"]}
    order = ["north", "express", "west"] if variant == "priority" else ["express", "north", "west"]
    assert set(loads) == set(order)
    assert not stock["history"]["initial"]
    assert stock["warehouse"]["limits"] == {"dock": "dock", "receiving_slots": 2, "dispatch_per_tick": 1}
    assert stock["warehouse"]["storage_slots"] == 1
    # One exclusive fork claim from the dock until a supported release.
    claimed = None
    for receipt in stock["receipts"]:
        command = receipt["command"]
        assert command["owner"] == "forklift"
        action = command["action"]
        if action["kind"] == "reserve":
            assert claimed is None and action["amount"] == HOUSINGS and action["tool"] == "forklift"
            claimed = action["lot"]
            assert command["operation"] == "hold-" + claimed
            assert command["tick"] < next(
                r["tick"] for r in trace if r["phase"] == "index" and r["lot"] == claimed
            )
        elif action["kind"] == "store":
            assert action["lot"] == claimed
        elif action["kind"] == "dispatch":
            assert action["shipment"] == claimed and action["reservation"] == "hold-" + claimed
            claimed = None
        else:
            assert action["kind"] == "receive"
    assert claimed == ("express" if route["held"] else None)
    active, shipped, received = {}, [], []
    for event in stock["history"]["events"]:
        action, tick = event["action"], event["tick"]
        (row,) = [r for r in trace if r["tick"] == tick]
        assert row["verified"]
        if action["kind"] == "receive":
            lot = action["entity"]["id"]
            assert lot not in received and action["delivery"] == "truck/" + lot
            assert action["entity"]["components"] == [HOUSINGS]
            assert row["phase"] == "release"
            item = load(row, loads[lot]["payload"])
            assert math.dist(item["position_mm"], loads[lot]["dock_mm"]) <= 1.5
            assert item["dock_n"] > 0.3 and item["driver_n"] == item["feed_n"] == 0
            assert item["peak_n"] >= plan["minimum_n"]
            received.append(lot)
            active[lot] = "dock"
        elif action["kind"] == "transfer":
            lot = action["id"]
            assert row["phase"] == "seat" and row["lot"] == lot
            assert active[lot] == "dock" and action["to"] == "bay"
            assert action["carrier"] == "forklift" and action["evidence"] == "simulated/store-" + lot
            active[lot] = "bay"
        else:
            lot = action["id"]
            assert row["phase"] == "withdraw" and row["lot"] == lot
            assert action["kind"] == "dispatch" and action["reason"] == "shipment"
            assert action["destination"] == "order/" + lot and active.pop(lot) == "bay"
            shipped.append(lot)
        assert list(active.values()).count("dock") <= 2 and list(active.values()).count("bay") <= 1
    assert stock["lots"] == {lot: HOUSINGS for lot in active}
    assert stock["warehouse"]["locations"] == {lot: {"at": at} for lot, at in active.items()}
    assert set(received[:2]) == {"express", "north"}
    assert [r["lot"] for r in trace if r["phase"] == "approach"] == order[:max(1, len(shipped))]
    if route["held"]:
        assert len(received) == 2 and not shipped
        assert list(stock["reservations"]) == ["hold-express"]
        claim = stock["reservations"]["hold-express"]
        assert claim["lot"] == "express" and claim["amount"] == HOUSINGS
        if variant == "missed-pickup":
            assert trace[-1]["phase"] == "lift" and trace[-1]["cause"] == "pallet-express"
            assert body_force(feedback, "pallet-express", "dock-express") > 0.3
            assert body_force(feedback, "pallet-express", "fork") == 0
    else:
        assert shipped == order and received[2:] == ["west"] and not active
        assert not stock["reservations"]
        for lot in shipped:
            spec = loads[lot]
            payload = spec["payload"]
            for phase, target, support in (
                ("approach", "dock_mm", "dock_n"), ("lift", "dock_mm", "driver_n"),
                ("carry", "bay_mm", "driver_n"), ("seat", "bay_mm", "support_n"),
                ("withdraw", "bay_mm", "support_n"),
            ):
                (row,) = [r for r in trace if r["phase"] == phase and r["lot"] == lot and r["verified"]]
                item = load(row, payload)
                goal = list(spec[target])
                if support == "driver_n":
                    goal[2] += 10
                assert math.dist(item["position_mm"], goal) <= 1.5
                assert item[support] > 0.3 and not item["lost_support"]
                assert all(item[k] == 0 for k in ("source_n", "dock_n", "driver_n", "support_n") if k != support)
            assert body_force(feedback, payload, spec["bay"]) > 0.3
            assert body_force(feedback, payload, "fork") == 0
    return {"received": received, "dispatched": shipped, "routed_pieces": len(shipped) * 8}


def contention(plan: Json, route: Json, variant: str, end: Json, feedback: Json) -> Json:
    """Require one winning owner, exclusive clamp use, supported outputs and exact lineage."""
    stock, trace = route["stock"], route["trace"]
    winner, rival = ("west", "east") if variant == "reversed" else ("east", "west")
    (opening,) = stock["history"]["initial"]
    assert opening["source"] == "delivery-17" and opening["entity"] == {
        "id": "blank", "components": [steel(1000)]
    }
    assert sum(amount["quantity"] for amount in stock["lots"].values()) == 1000
    calls = [r["command"] for r in stock["receipts"]]
    conflicts = [c["code"] for c in route["conflicts"]]
    assert conflicts == (["REVISION", "RESERVED"] if route["held"] else ["REVISION", "RESERVED", "BUSY"])
    stale, denied = route["conflicts"][:2]
    assert stale["owner"] == denied["owner"] == rival
    assert stale["revision"] == denied["revision"] == 1
    assert stale["request"]["expected_revision"] == 0 and denied["request"]["expected_revision"] == 1
    assert stale["tick"] == denied["tick"] == calls[0]["tick"] == trace[0]["tick"]
    assert calls[0]["owner"] == winner and calls[0]["action"]["tool"] == "clamp"
    for row, move in zip(trace, end["moves"], strict=True):
        if row["phase"] == "push":
            owner = rival if row["lot"] == "ring" else winner
            assert row["operator"] == owner and row["clamp_n"] >= plan["minimum_n"]
            active = [axis for axis, value in move["request"]["parameters"].items()
                      if axis.startswith(("axis-east-", "axis-west-")) and value]
            assert active == [f"axis-{owner}-{row['lot']}"]
    if route["held"]:
        assert stock["lots"] == {"blank": steel(1000)} and stock["revision"] == 1
        assert stock["reservations"] == {
            "a": {"lot": "blank", "amount": steel(1000), "owner": winner, "tool": "clamp"}
        }
        assert not stock["history"]["events"]
        if variant == "missing-clamp":
            assert trace[-1]["phase"] == trace[-1]["cause"] == "clamp" and not trace[-1]["clamp_n"]
            assert not any(r["phase"] == "push" for r in trace)
    else:
        assert [c["operation"] for c in calls] == [
            "a", "cut", "hold", "cancel", "left", "right", "second", "handover", "grip", "last"
        ]
        assert [c["owner"] for c in calls] == [
            winner, winner, rival, rival, winner, rival, winner, rival, rival, rival
        ]
        busy = route["conflicts"][-1]
        assert busy["owner"] == winner and busy["revision"] == 3 and busy["tick"] == calls[2]["tick"]
        assert calls[5]["action"]["lot"] == "offcut" and calls[5]["action"]["tool"] is None
        assert calls[6]["tick"] == calls[7]["tick"] == calls[8]["tick"]
        assert calls[7]["action"] == {"kind": "release", "reservation": "right"}
        assert calls[8]["action"] == {
            "kind": "reserve", "lot": "tail", "amount": steel(150), "tool": "clamp"
        }
        assert calls[-1]["action"]["reservation"] == "grip"
        assert not stock["reservations"]
        assert stock["lots"] == {name: steel(mg) for name, mg in PORTIONS.items()}
        source, remaining = "blank", 1000
        for spec, event in zip(plan["separation"]["sections"], stock["history"]["events"], strict=True):
            name, payload = spec["product"], spec["payload"]
            owner = rival if name == "ring" else winner
            action = event["action"]
            assert action["kind"] == "transform" and action["process"] == owner
            assert action["inputs"] == [source]
            remaining -= PORTIONS[name]
            outputs = [{"id": name, "components": [steel(PORTIONS[name])]}]
            if remaining:
                source = spec["remainder"]
                outputs.append({"id": source, "components": [steel(remaining)]})
            assert action["outputs"] == outputs
            (drive,) = [d for d in spec["drives"] if d["operator"] == owner]
            (row,) = [r for r in trace if r["phase"] == "withdraw" and r["lot"] == name]
            item = load(row, payload)
            assert item["driver_n"] == 0 and item["support_n"] >= plan["minimum_n"]
            assert math.dist(item["position_mm"], drive["destination_mm"]) <= plan["tolerance_mm"]
            (reset,) = [r for r in trace if r["phase"] == "reset" and r["lot"] == name]
            assert event["tick"] == reset["tick"] > row["tick"]
            assert reset["clamp_n"] == 0 and body_force(feedback, payload, drive["support"]) > 0
    return {"winner": winner, "committed_mg": 0 if route["held"] else 1000, "conflicts": conflicts}


def routing_evidence(project: Path, variant: str, start: Json, end: Json, result: Json) -> Json:
    """Audit a single uninterrupted shared routing sequence, including at most one retry."""
    plan = json.loads((project / "configuration.json").read_bytes())["live_routing"]
    assert start["profile"] == end["profile"] == "interactive-routing/1"
    assert result["inventory"] == end["inventory"] and result["acceptance"] == "verified_routing"
    assert start["tick"] == 0 and end["tick"] == result["tick"] > 0
    before, route = (s["inventory"]["routing"] for s in (start, end))
    assert before["held"] == 3 and not before["trace"] and before["status"] == "running"
    failed = variant in {"blocked", "missing-clamp", "missed-pickup"}
    assert result["accepted"] == (not failed)
    assert result["rejection"] == ("UNCONFIRMED" if failed else None)
    assert route["status"] == ("blocked" if failed else "completed")
    assert route["virtual"] == 0 and route["verified"] == (0 if failed else 3)
    assert route["held"] == 3 - route["verified"]
    stock, trace = route["stock"], route["trace"]
    assert stock["revision"] == len(stock["receipts"])
    evidence = {
        "reserve": "reservation", "release": "reservation_release",
        "receive": "verified_release", "store": "verified_seat",
        "dispatch": "verified_withdraw", "commit": "verified_reset",
    }
    for i, receipt in enumerate(stock["receipts"]):
        assert receipt["engine"] == "mujoco"
        assert receipt["evidence"] == evidence[receipt["command"]["action"]["kind"]]
        assert receipt["mode"] == "simulated" and receipt["revision"] == i + 1
        assert receipt["command"]["expected_revision"] == i
    assert trace[-1]["tick"] == end["tick"]
    dwell = math.ceil(plan["dwell_s"] / end["timestep"]) + 1
    assert route["required_ticks"] == dwell
    stage, tick = -1, 0
    for row, move in zip(trace, end["moves"], strict=True):
        if not row["retry"]:
            stage += 1
        assert row["stage"] == stage and row["tick"] > tick
        tick = row["tick"]
        assert row["motion"] == move["status"]
        assert abs(row["tick"] * end["timestep"] - move["time_s"]) < 1e-8
        if row["phase"] != "stage":
            assert all(item["minimum_support_n"] >= plan["minimum_n"] for item in row["loads"])
        if row["verified"]:
            assert row["cause"] is None and row["settled_ticks"] >= dwell
            for item in row["loads"]:
                assert not item["lost_support"] and item["other_n"] == 0
                assert item["speed_m_s"] <= plan["max_speed_m_s"]
        else:
            assert row["cause"] and (row["cause"] == "obstruction" or row is trace[-1])
    feedback = result["feedback"]
    for item in trace[-1]["loads"]:
        contact_position(feedback, item["payload"], item["position_mm"])
    jams = [r for r in trace if r["cause"] == "obstruction"]
    assert len(jams) == {"blocked": 2, "recovered": 1}.get(variant, 0)
    assert sum(row["retry"] for row in trace) == int(bool(jams))
    if jams:
        assert all(r["obstruction_n"] >= plan["minimum_n"] and r["motion"] == "timed_out" for r in jams)
        step = jams[0]["stage"]
        initial, retry = [m["request"]["parameters"] for m in end["moves"][step:step+2]]
        assert [axis for axis in initial if initial[axis] != retry[axis]] == ["axis-gate"]
        assert retry["axis-gate"] > initial["axis-gate"]
    if project.name == "warehouse":
        values = warehouse(plan, route, variant, feedback)
    else:
        values = contention(plan, route, variant, end, feedback)
    return {
        **values, "reserved": sorted(stock["reservations"]), "verified": route["verified"],
        "held": route["held"], "jam_tick": jams[0]["tick"] if jams else None,
    }
