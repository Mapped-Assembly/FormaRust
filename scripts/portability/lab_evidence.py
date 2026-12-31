"""Cross-check the installed lab against contacts, piston travel and the original dye runs."""

from __future__ import annotations

import json
import math
import statistics
from pathlib import Path
from typing import Any

Json = dict[str, Any]

# Means from Forma-Lab-Floor.html, normal batch and re-zeroed UV-02, seed 630.
NORMAL = [4.360181130233824, 2.6737007868335603, 5.125894893700353]
RECHECKED = 2.676555915929528


def optical(bench: Json, reference: float) -> None:
    """Independently fit the calibration and check control gating and repeatability."""
    readings = bench["readings"]
    if len(readings) < 4:
        assert bench["fit"] is None and bench["mean_mg_l"] is None
        return
    cal = readings[:4]
    x = [r["target"] for r in cal]
    y = [r["abs"] for r in cal]
    assert x == [0, 2, 4, 6] and all(r["kind"] == "cal" and r["passed"] for r in cal)
    slope, intercept = statistics.linear_regression(x, y)
    r2 = statistics.correlation(x, y) ** 2
    assert slope > 0 and r2 >= 0.995
    for key, expected in (("slope", slope), ("intercept", intercept), ("r2", r2)):
        assert math.isclose(bench["fit"][key], expected, abs_tol=1e-12)

    control_ok = False
    samples = []
    for row in readings[4:]:
        estimate = (row["abs"] - intercept) / slope
        assert math.isclose(estimate, row["estimate"])
        if row["kind"] == "qc":
            assert not control_ok and row["target"] == 3
            control_ok = abs(estimate / 3 - 1) <= 0.05
            assert row["passed"] == control_ok
        else:
            assert control_ok and row["kind"] == "sample" and row["passed"]
            samples.append(estimate)
    if bench["status"] == "completed":
        assert len(samples) == 3
        mean = statistics.mean(samples)
        rsd = 100 * statistics.stdev(samples) / mean
        assert math.isclose(bench["rsd_pct"], rsd, abs_tol=1e-10) and rsd <= 2
        assert math.isclose(bench["mean_mg_l"], mean)
        assert abs(mean - reference) < 1e-10
    else:
        assert not samples and bench["mean_mg_l"] is None


def balance(bench: Json, opening: list[int]) -> None:
    """Count each physical draw once, including every discarded fill or retry."""
    attempts = bench["attempts"]
    charged = [sum(a["actual_mg"][i] for a in attempts) for i in range(4)]
    assert bench["stock_mg"] == [n - c for n, c in zip(opening, charged, strict=True)]
    assert min(bench["stock_mg"]) >= 0 and bench["admitted_mg"] == sum(opening)
    assert sum(charged) == bench["cell_mg"] + bench["waste_mg"] and bench["balance_mg"] == 0
    drops = [item for a in attempts for item in a["ids"]]
    assert len(drops) == len(set(drops))
    events = bench["lifecycle"]["events"]
    cell = [e["action"]["id"] for e in events if e["action"].get("to") == "cell"]
    waste = [e["action"]["id"] for e in events if e["action"].get("to") == "waste"]
    assert sorted(drops) == sorted(cell)
    held = set(attempts[-1]["ids"]) if bench["cell_mg"] else set()
    assert sorted(waste) == sorted(set(drops) - held)
    reads = [a for a in attempts if a["reason"] != "short_fill"]
    for draw, row in zip(reads, bench["readings"], strict=True):
        assert draw["step"] == row["step"] and draw["ids"] == row["ids"]
        assert row["tick"] >= draw["tick"] and row["passed"] == (draw["reason"] is None)


def force(feedback: Json, a: str, b: str) -> float:
    """Read one contact from a complete report with sparse pairs."""
    obs = feedback["observations"]
    assert obs["body_contact_pairs_complete"] == obs["contact_pairs_complete"] == 1
    pair = json.dumps(sorted([a, b]), separators=(",", ":"))
    return obs.get(f"body_contact:{pair}", 0)


def pending_fill(mid: Json, short: Json, feedback: Json) -> None:
    """Confirm a short draw in the live cell before reporting or draining it."""
    assay = mid["inventory"]["assay"]
    assert assay["status"] == "running" and assay["phase"] == "release"
    assert assay["trace"][-1] == short and mid["tick"] == short["tick"]
    bench = assay["benches"][2]
    assert bench["sample"] == "S-19" and bench["cell_mg"] == 1_600
    assert bench["stock_mg"][-1] == 8_400 and bench["waste_mg"] == 10_000
    assert len(bench["readings"]) == 5 and short["doses_mg"][2] == [0, 0, 0, 1_600]
    assert force(feedback, "sample-3", "piston-sample-3") > 0
    stroke = 93 - feedback["observations"]["body:piston-sample-3:z_mm"]
    assert round(stroke * 100) == bench["cell_mg"]


def custody(bench: Json, trace: list[Json], lane: int) -> None:
    """Follow the same opening entity from the intake to the fork and the released seat."""
    moves = [r for r in trace if r.get("lane") == lane and r["phase"] in {
        "approach", "lift", "carry", "seat", "withdraw"
    }]
    assert [r["phase"] for r in moves] == ["approach", "lift", "carry", "seat", "withdraw"]
    for row, contact in zip(
        moves, ("source_n", "fork_n", "fork_n", "receiver_n", "receiver_n"), strict=True
    ):
        bottle = row["bottles"][lane]
        assert bottle["part"] == bench["sample"]
        assert bottle[contact] > 0.2
        assert all(bottle[k] == 0 for k in ("source_n", "fork_n", "receiver_n") if k != contact)
        if contact == "fork_n":
            assert bottle["lift_mm"] > 9
        elif contact == "receiver_n":
            assert bottle["error_mm"] <= 1
    pickup, delivery = bench["lifecycle"]["events"][:2]
    assert pickup["at"] == "Intake" and pickup["tick"] == moves[1]["tick"]
    assert pickup["action"]["to"] == delivery["at"] == "AMR-01"
    assert delivery["action"]["to"] == bench["id"]
    assert delivery["tick"] == moves[3]["tick"]
    assert pickup["action"]["id"] == delivery["action"]["id"] == bench["sample"] + "-0"


def metering(bench: Json, trace: list[Json], lane: int) -> None:
    """Derive each charge from passive piston displacement and each drain from its own contact."""
    fills = [r for r in trace if r["phase"] == "dispense" and r["doses_mg"][lane] is not None]
    drains = {r["round"]: r for r in trace if r["phase"] == "drain"}
    for draw, fill in zip(bench["attempts"], fills, strict=True):
        assert draw["tick"] == fill["tick"]
        assert draw["actual_mg"] == fill["doses_mg"][lane]
        meters = {m["axis"]: m for m in fill["meters"]}
        for key, amount in zip(("water", "reference", "control", "sample"), draw["actual_mg"], strict=True):
            piston = meters[f"axis-{key}-{lane+1}"]
            assert round(piston["stroke_mm"] * 100) == amount
            assert (piston["force_n"] > 0) == (amount > 0)
        drain = drains[fill["round"]]
        (valve,) = [m for m in drain["meters"] if m["axis"] == f"axis-drain-{lane+1}"]
        if draw["drain_tick"] is None:
            assert valve["force_n"] == 0 and bench["cell_mg"] == sum(draw["actual_mg"])
        else:
            assert draw["drain_tick"] == drain["tick"] > draw["tick"]
            assert valve["force_n"] > 0 and valve["stroke_mm"] > 19


def lab_evidence(project: Path, variant: str, start: Json, end: Json, result: Json) -> Json:
    """Check all three chains of custody, quantities and independent bench outcomes."""
    plan = json.loads((project / "configuration.json").read_bytes())["live_assay"]
    assert start["profile"] == end["profile"] == "interactive-assay/1"
    assert start["tick"] == 0 and end["tick"] == result["tick"] > 0
    assert result["inventory"] == end["inventory"] and result["acceptance"] == "measured_assay"
    before, assay = (s["inventory"]["assay"] for s in (start, end))
    assert before["held"] == 3 and not before["trace"] and before["status"] == "running"
    held = {
        "clear": [], "mixed": [], "mixed-held": ["S-18", "S-19"],
        "missed-pickup": ["S-17", "S-18", "S-19"],
        "missing-control": ["S-17"], "blocked-drain": ["S-17"],
    }[variant]
    assert result["accepted"] == (not held)
    assert result["rejection"] == ("UNCONFIRMED" if held else None)
    assert assay["status"] == ("blocked" if held else "completed")
    assert assay["virtual"] == 0 and assay["verified"] == 3 - len(held)
    assert assay["held"] == len(held) and sorted(assay["reservations"]) == held
    trace = assay["trace"]
    assert trace[-1]["tick"] == end["tick"] and len(assay["benches"]) == 3
    missed = variant == "missed-pickup"
    dwell = math.ceil(plan["dwell_s"] / end["timestep"]) + 1
    sample_goals = []
    for stage, (row, move) in enumerate(zip(trace, end["moves"], strict=True)):
        assert row["stage"] == stage and row["motion"] == move["status"] == "completed"
        assert abs(row["tick"] * end["timestep"] - move["time_s"]) < 1e-8
        drain_missed = variant == "blocked-drain" and row["phase"] == "drain" and row["round"] == 0
        if missed and row is trace[-1]:
            assert not row["verified"] and row["cause"] == "S-17" and row["settled_ticks"] == 0
        elif drain_missed:
            assert not row["verified"] and row["cause"] == "drain" and row["settled_ticks"] >= dwell
        else:
            assert row["verified"] and row["cause"] is None and row["settled_ticks"] >= dwell
        for i, ticks in enumerate(row.get("meter_ticks", [])):
            assert (ticks < dwell) == (drain_missed and i == 0)
        if row["phase"] == "dispense" and row["round"] >= 5:
            sample_goals.append(move["request"]["parameters"]["axis-sample-3"])
    if variant == "mixed":
        assert sample_goals == [22, 26, 26, 26]
    assert trace[-1]["phase"] == ("lift" if missed else "reset")
    summaries = []
    for i, bench in enumerate(assay["benches"]):
        sample = bench["sample"]
        assert sample == f"S-{17+i}" and bench["id"] == f"UV-0{i+1}"
        settings = plan["benches"][i]["settings"]
        opening = [10_000, 6_000, settings["control_mg"], 10_000]
        assert before["benches"][i]["stock_mg"] == opening
        assert (bench["status"] == "completed") == (sample not in held)
        balance(bench, opening)
        optical(bench, RECHECKED if variant == "mixed" and i == 1 else NORMAL[i])
        feedback = result["feedback"]
        assert force(feedback, sample, "fork") == 0
        assert (force(feedback, sample, f"intake-{i+1}") > 0) == missed
        assert (force(feedback, sample, f"bench-{i+1}") > 0) != missed
        if missed:
            assert not bench["lifecycle"]["events"] and not bench["attempts"]
        else:
            custody(bench, trace, i)
            metering(bench, trace, i)
        if i == 0 and variant == "missing-control":
            assert bench["reason"] == "stock" and not bench["attempts"] and opening[2] == 0
        if i == 0 and variant == "blocked-drain":
            assert bench["reason"] == "drain" and bench["cell_mg"] == 2000 and not bench["waste_mg"]
            assert len(bench["attempts"]) == 1
        if variant in {"mixed", "mixed-held"} and i > 0:
            failures = [a for a in bench["attempts"] if a["reason"]]
            (failed,) = failures
            assert failed["retry"] == (variant == "mixed")
            assert failed["reason"] == ("control" if i == 1 else "short_fill")
            assert sum(failed["actual_mg"]) == (2000 if i == 1 else 1600)
            assert bench["waste_mg"] == {
                "mixed": [16_000, 18_000, 17_600],
                "mixed-held": [16_000, 10_000, 11_600],
            }[variant][i]
        elif sample not in held:
            assert len(bench["attempts"]) == 8 and bench["waste_mg"] == 16_000
        summaries.append({
            key: bench[key] for key in ("sample", "status", "reason", "stock_mg", "cell_mg",
                                        "waste_mg", "mean_mg_l", "rsd_pct")
        })
    return {
        "verified": assay["verified"], "held": assay["held"], "assays": summaries,
        "waste_mg": sum(s["waste_mg"] for s in summaries),
        "cell_mg": sum(s["cell_mg"] for s in summaries),
    }
