"""Independently check the installed mill's material history and physical witnesses."""

from __future__ import annotations

import json
from collections import Counter
from pathlib import Path
from typing import Any

Json = dict[str, Any]


def components(entities: list[Json]) -> Counter[tuple[str, str]]:
    """Count each constituent once in its original unit, independent of packaging."""
    amounts: Counter[tuple[str, str]] = Counter()
    for entity in entities:
        for item in entity["components"]:
            assert item["quantity"] > 0
            amounts[item["material"], item["unit"]] += item["quantity"]
    return amounts


def history(recipe: Json, ledger: Json, trace: list[Json], variant: str) -> None:
    """Reconcile inputs, transformations, held work and shipment by physical identity."""
    initial = {k: recipe[k] for k in ("yarn", "core", "film", "label", "pallet", "blank")}
    lifecycle = ledger["lifecycle"]
    assert {row["entity"]["id"]: row for row in lifecycle["initial"]} == initial
    stock = {key: row["entity"] for key, row in initial.items()}
    events = lifecycle["events"]
    shipped = variant in {"clear", "recovered"}
    loaded = shipped or variant == "slip"
    assert ledger["input_ids"] == (["box"] if loaded else [])
    operations = ["cut"]
    if variant != "narrow":
        operations.append("wrap")
    if loaded:
        operations += ["label", "fold", "pack", "load"]
    if shipped:
        operations += ["transport", "ship"]
    assert [event["operation"] for event in events] == operations
    times = {row["phase"]: row["tick"] for row in trace}
    actions = {}
    for revision, event in enumerate(events):
        op, action = event["operation"], event["action"]
        phase = {"label": "pack", "fold": "pack", "transport": "ship"}.get(op, op)
        assert event["tick"] == times[phase] and event["expected_revision"] == revision
        actions[op] = action
        if action["kind"] == "transform":
            consumed = [stock.pop(item) for item in action["inputs"]]
            assert components(consumed) == components(action["outputs"])
            for item in action["outputs"]:
                assert item["id"] not in stock
                stock[item["id"]] = item
    for name, quantity in (
        ("trim", "trim_mg"), ("scrap", "scrap_mg"), ("yarn-left", "yarn_left_mg"),
        ("offcut", "film_waste_mm"), ("remainder", "film_left_mm"),
    ):
        # An untouched spool or yarn lot keeps its original identity.
        if name == "remainder" and not ledger["film_drawn_mm"]:
            name = "film"
        if name == "yarn-left" and not ledger["yarn_mg"]:
            name = "yarn"
        assert (name in stock) == bool(ledger[quantity])
        if name in stock:
            (amount,) = stock[name]["components"]
            assert amount["quantity"] == ledger[quantity]

    if loaded:
        assert actions["pack"] == {"kind": "pack", "id": "roll", "container": "box"}
        assert actions["load"] == {"kind": "pack", "id": "box", "container": "pallet"}
        assert ledger["lineage"] == sorted(set(initial) | {"cloth", "wip", "roll", "box"})
        contents = [stock[key] for key in ("roll", "box", "pallet")]
        assert components(contents) == {
            ("cotton", "mg"): ledger["cloth_mg"],
            ("polymer", "mm"): ledger["film_applied_mm"],
            ("tube", "piece"): 1,
            ("sticker", "piece"): 1,
            ("wood-pallet", "piece"): 1,
            ("cardboard", "piece"): 1,
        }
    else:
        assert ledger["lineage"] == ["pallet"]
        assert {"label", "blank", "pallet"} <= stock.keys()
        assert not stock.keys() & {"roll", "box"}
        assert ("wip" in stock) == (variant in {"missed-pack", "blocked", "wrong-stop"})
    if shipped:
        move, exit_action = actions["transport"], actions["ship"]
        assert move["id"] == exit_action["id"] == "pallet"
        assert move["carrier"] == recipe["carrier"] and move["to"] == recipe["dock"]
        assert exit_action["destination"] == recipe["destination"]
        assert exit_action["reason"] == "shipment" and exit_action["kind"] == "dispatch"
        for key in ("roll", "box", "pallet"):
            del stock[key]
    active = {key: {"at": "mill"} for key in stock}
    if variant == "slip":
        active["roll"], active["box"] = {"inside": "box"}, {"inside": "pallet"}
    assert ledger["active"] == active
    roots = {key for key, place in active.items() if "at" in place}
    reserved = roots - {"trim", "scrap", "offcut", "remainder", "yarn-left"}
    assert sorted(ledger["reservations"]) == sorted(reserved)


def balances(recipe: Json, ledger: Json, variant: str) -> None:
    """Compute yield and offcuts from measured lengths and the opening manifest."""
    yarn = recipe["yarn"]["entity"]["components"][0]["quantity"]
    film = recipe["film"]["entity"]["components"][0]["quantity"]
    consumed = ledger["feed_mm"] * recipe["linear_density_mg_per_mm"]
    assert ledger["yarn_mg"] == consumed == yarn - ledger["yarn_left_mg"]
    assert consumed == ledger["cloth_mg"] + ledger["trim_mg"] + ledger["scrap_mg"]
    assert ledger["yield_ppm"] == ledger["cloth_mg"] * 1_000_000 // consumed
    assert ledger["film_drawn_mm"] == film - ledger["film_left_mm"]
    assert ledger["film_drawn_mm"] == ledger["film_applied_mm"] + ledger["film_waste_mm"]
    assert 4980 <= ledger["feed_mm"] <= 5000
    if variant == "narrow":
        assert ledger["width_mm"] == 375 and ledger["scrap_mg"] == consumed
        assert ledger["failure"] == "UNQUALIFIED_CUT" and ledger["film_drawn_mm"] == 0
    else:
        assert ledger["width_mm"] == 392 and ledger["scrap_mg"] == 0
        raw = recipe["raw_width_mm"]
        assert ledger["cloth_mg"] == (consumed * ledger["width_mm"] + raw // 2) // raw
        assert ledger["cloth_mg"] >= recipe["min_cloth_mg"]
        assert 1990 <= ledger["film_drawn_mm"] <= 2010
        if variant == "missed-film":
            assert ledger["film_applied_mm"] == 0 and ledger["failure"] == "UNQUALIFIED_WRAP"
        else:
            assert ledger["film_applied_mm"] >= recipe["min_film_applied_mm"]
            efficiency = ledger["film_applied_mm"] * 1_000_000 // ledger["film_drawn_mm"]
            assert efficiency >= recipe["min_film_efficiency_ppm"]
    assert ledger["wrapped"] == (variant not in {"narrow", "missed-film"})
    assert ledger["shipped"] == (variant in {"clear", "recovered"})
    assert ledger["packed"] == ledger["loaded"] == (ledger["shipped"] or variant == "slip")


def verify_dwell(trace: list[Json], timestep: float, dwell_s: float) -> None:
    """Check measured endpoints independently of the controller's threshold."""
    previous = 0
    for row in trace:
        last = row["tick"]
        assert type(last) is int and last > previous
        for key, required in (("settled", row["verified"]), ("jam", row["cause"] == "GATE_JAM")):
            first = row[f"{key}_first_tick"]
            count = row[f"{key}_ticks"]
            assert type(count) is int and count >= 0
            if first is None:
                assert count == 0 and not required
                continue
            assert type(first) is int and previous < first <= last
            assert last - first + 1 == count
            if required:
                assert (last - first) * timestep >= dwell_s
        previous = last


def physical_evidence(plan: Json, variant: str, end: Json, feedback: Json) -> None:
    """Require metering under pressure, a real stall for retry and supported departure."""
    process = end["inventory"]["process"]
    trace, ledger = process["trace"], process["ledger"]
    measured, equipment = process["measurements"], plan["equipment"]
    obs = feedback["observations"]
    assert obs["contact_pairs_complete"] == obs["body_contact_pairs_complete"] == 1
    assert obs["body:skid:x_mm"] == measured["skid_x_mm"] == trace[-1]["skid_x_mm"]
    force, support = equipment["minimum_n"], equipment["support_n"]
    tolerance = equipment["tolerance_mm"]
    phases = {row["phase"]: row for row in trace}
    verify_dwell(trace, end["timestep"], equipment["dwell_s"])
    assert phases["weave"]["feed_n"] >= force and phases["cut"]["cut_n"] >= force
    for key in ("feed_mm", "width_mm", "film_drawn_mm", "film_applied_mm"):
        assert int(measured[key] + 0.5) == ledger[key]
    feed, film = measured["feed"], measured["film"]
    assert feed["wound_mm"] >= 0.95 * measured["feed_mm"]
    assert abs(feed["contact_mm"] - measured["feed_mm"]) < 1
    if variant == "narrow":
        return
    assert phases["transfer"]["push_n"] >= force
    assert abs(phases["wrap"]["skid_x_mm"] - equipment["film_x_mm"]) <= tolerance
    assert abs(film["drawn_mm"] - ledger["film_drawn_mm"]) <= 0.5
    assert measured["film_applied_mm"] == max(
        0, min(film["drawn_mm"], film["contact_mm"], film["wound_mm"])
    )
    if variant == "missed-film":
        assert phases["wrap"]["film_n"] == film["contact_mm"] == 0
        return
    assert phases["wrap"]["film_n"] >= force
    attempts = [row for row in trace if row["phase"] == "push"]
    if variant == "wrong-stop":
        # Contact with the misplaced closer must never authorize a gate lift.
        (stalled,) = attempts
        assert stalled["press_n"] >= force and stalled["push_n"] >= force
        assert stalled["obstruction_n"] == stalled["jam_ticks"] == 0
        return
    if variant in {"blocked", "recovered"}:
        stalled, retried = attempts
        assert stalled["motion"] == "timed_out" and not stalled["verified"]
        assert stalled["obstruction_n"] >= force and stalled["push_n"] >= force
        assert stalled["cause"] == "GATE_JAM" and retried["retry"]
        assert equipment["film_x_mm"] < stalled["skid_x_mm"] < equipment["load_x_mm"] - tolerance
        if variant == "blocked":
            assert retried["obstruction_n"] >= force and retried["cause"] == "GATE_JAM"
            assert abs(retried["skid_x_mm"] - stalled["skid_x_mm"]) <= tolerance
            return
    assert attempts[-1]["support_n"] >= support
    assert abs(attempts[-1]["skid_x_mm"] - equipment["load_x_mm"]) <= tolerance
    if variant == "missed-pack":
        assert phases["pack"]["press_n"] == 0
        return
    assert phases["pack"]["press_n"] >= force
    assert phases["load"]["support_n"] >= support
    assert measured["push_n"] == measured["press_n"] == measured["obstruction_n"] == 0
    # Final coordinates and contact alone cannot qualify transport. A slip
    # can recover its final pose while failing the continuous hold predicate.
    assert measured["lost_support"] == (variant == "slip")
    assert 0 <= measured["maximum_drift_mm"] <= tolerance
    if variant == "slip":
        assert measured["minimum_carriage_n"] == 0
    else:
        assert measured["minimum_carriage_n"] >= support
    assert obs['body_contact:["pallet","skid"]'] == measured["support_n"] >= support
    for body in ("pallet", "skid", "roll"):
        assert abs(obs[f"body:{body}:x_mm"] - equipment["dock_x_mm"]) <= tolerance


def mill_evidence(project: Path, variant: str, start: Json, end: Json, result: Json) -> Json:
    """Verify the ordered physical operations, recovery policy and material account."""
    plan = json.loads((project / "configuration.json").read_bytes())["live_process"]
    assert start["profile"] == end["profile"] == "interactive-process/1"
    assert start["tick"] == 0 and end["tick"] == result["tick"] > 0
    assert end["inventory"] == result["inventory"]
    before = start["inventory"]["process"]
    assert before["status"] == "running" and not before["trace"]
    assert not before["ledger"]["lifecycle"]["events"]
    assert before["ledger"]["input_ids"] == [] and before["ledger"]["lineage"] == ["pallet"]
    assert sorted(before["ledger"]["reservations"]) == ["blank", "core", "film", "label", "pallet", "yarn"]
    process = end["inventory"]["process"]
    ledger, trace = process["ledger"], process["trace"]
    success = variant in {"clear", "recovered"}
    jam = variant in {"recovered", "blocked"}
    assert process["status"] == ("completed" if success else "blocked")
    assert result["accepted"] == success and result["acceptance"] == "measured_process"
    assert result["rejection"] == (None if success else "UNCONFIRMED")
    failures = {
        "clear": [],
        "recovered": ["GATE_JAM"],
        "blocked": ["GATE_JAM", "GATE_JAM"],
        "wrong-stop": ["MOTION_TIMEOUT"],
        "narrow": ["CUT_UNQUALIFIED"],
        "missed-film": ["WRAP_UNQUALIFIED"],
        "missed-pack": ["CLOSURE_UNCONFIRMED"],
        "slip": ["CARRIAGE_LOST"],
    }
    causes = [row["cause"] for row in trace if not row["verified"]]
    assert causes == failures[variant]
    assert trace[-1]["tick"] == end["tick"] and trace[-1]["verified"] == success

    stage = 0
    for row, move in zip(trace, end["moves"], strict=True):
        assert row["stage"] == stage
        step = plan["steps"][stage]
        assert row["phase"] == step["phase"]
        assert move["request"]["parameters"] == step["clearance" if row["retry"] else "position"]
        assert row["motion"] == move["status"]
        assert abs(row["tick"] * end["timestep"] - move["time_s"]) < 1e-8
        if row["verified"]:
            assert row["motion"] == "completed" and row["cause"] is None
            stage += 1
        elif row != trace[-1]:
            assert row["phase"] == "push" and jam and not row["retry"]
    assert (stage == len(plan["steps"])) == success
    assert [row["phase"] for row in trace if row["retry"]] == (["push"] if jam else [])

    physical_evidence(plan, variant, end, result["feedback"])
    balances(plan["materials"], ledger, variant)
    history(plan["materials"], ledger, trace, variant)
    return {
        **{key: ledger[key] for key in (
            "feed_mm", "width_mm", "yarn_mg", "cloth_mg", "trim_mg", "scrap_mg",
            "yarn_left_mg", "yield_ppm", "film_drawn_mm", "film_applied_mm",
            "film_waste_mm", "film_left_mm", "shipped", "reservations",
        )},
        "pallet_input_ids": ledger["input_ids"], "pallet_lineage": ledger["lineage"],
        "boundaries": [row["tick"] for row in trace],
        "minimum_carriage_n": process["measurements"]["minimum_carriage_n"],
        "maximum_drift_mm": process["measurements"]["maximum_drift_mm"],
        "causes": causes,
        "retried": jam,
    }
