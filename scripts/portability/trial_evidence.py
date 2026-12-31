"""Independent #124 acceptance checks on the installed assembly and moisture runs."""

from __future__ import annotations

from typing import Any

Json = dict[str, Any]


def locator_evidence(program: Json, missing: bool) -> Json:
    """Check retained stops and measured alignment throughout the proof pull."""
    assert program["protocol"] == "locator-v1"
    assert program["max_x_error_m"] == 0.0022
    assert program["step"] == program["steps"] == (13 if missing else 23)
    verdict = program["verdict"]
    assert verdict["authority"] == "forma-core/locator-v1"
    assert verdict["status"] == program["status"] == ("failed" if missing else "passed")
    assembly = verdict["assembly_evidence"]
    assert assembly["samples"] == 26 and abs(assembly["retained_s"] - 0.5) < 1e-9
    assert assembly["all_seated"] == (not missing)
    assert assembly["occupied"] == (
        {"left": "stop-A"} if missing else {"left": "stop-A", "right": "stop-B"}
    )
    assert assembly["loose"] == (["stop-B"] if missing else [])
    assert verdict["loaded_stop"] == (None if missing else "stop-B")
    ranges = verdict["ranges"]
    begin, end = ranges["time_s"]
    assert verdict["samples"] == 31 and abs(end - begin - 0.6) < 1e-9
    low, high = ranges["load_x_n"]
    assert verdict["load_in_band"] == (0.52 <= low <= high <= 0.64)
    peak_mm = 1000 * ranges["x_error_m"][1]
    assert (peak_mm > 2.2) == missing
    if missing:
        assert "x_error_m" in verdict["violations"] and not verdict["load_in_band"]
    else:
        assert verdict["load_in_band"] and not verdict["violations"]
        assert ranges["height_error_m"][1] <= 0.0005 and ranges["angle_deg"][1] <= 1
        for key in ("jaw_contact_n", "land_support_n", "deck_support_n"):
            assert ranges[key][0] >= 0.1
    return {
        "occupied": assembly["occupied"],
        "hold_samples": verdict["samples"],
        "load_x_n": [low, high],
        "peak_error_mm": peak_mm,
        "violations": verdict["violations"],
    }


def water_balance(ledger: Json, previous: float) -> float:
    """Reconcile one bed independently of EcoIR's reported residual."""
    assert ledger["start_storage_l"] == previous
    losses = ("excluded_rain_l", "overflow_l", "drainage_l", "evaporation_l")
    assert all(ledger[k] >= 0 for k in losses)
    available = previous + ledger["rainfall_l"] + ledger["irrigation_l"]
    end = ledger["end_storage_l"]
    assert 0 <= end <= 424.71 + 1e-9
    assert abs(available - end - sum(ledger[k] for k in losses)) < 1e-9
    assert abs(ledger["balance_residual_l"]) < 1e-9
    return end


def moisture_evidence(result: Json) -> Json:
    """Check paired daily inventories, cumulative gains and both adverse controls."""
    expected = {
        "nominal": 46.53,
        "less-evaporation": 61.25,
        "more-evaporation": 17.49,
        "rain-exclusion": -13.65,
        "transparent-control": 0.0,
    }
    assert result["schema_id"] == "forma.eco-result/1"
    assert result["provenance"]["evidence_status"] == "synthetic-sensitivity-scenarios"
    scenarios = result["scenarios"]
    assert [case["id"] for case in scenarios] == list(expected)
    gains = {}
    for case in scenarios:
        name, summary = case["id"], case["summary"]
        assert abs(case["medium"]["saturation_l"] - 424.71) < 1e-9
        assert len(case["daily"]) == summary["days"] == 7
        uncovered = covered = 255.0
        for i, row in enumerate(case["daily"]):
            assert row["day"] == i + 1
            assert row["uncovered"] == scenarios[0]["daily"][i]["uncovered"]
            if name == "transparent-control":
                assert row["covered"] == row["uncovered"]
            for key in ("rainfall_l", "irrigation_l"):
                assert row["uncovered"][key] == row["covered"][key]
            uncovered = water_balance(row["uncovered"], uncovered)
            covered = water_balance(row["covered"], covered)
            assert abs(row["retention_delta_l"] - (covered - uncovered)) < 1e-9
        assert water_balance(summary["uncovered"], 255.0) == uncovered
        assert water_balance(summary["covered"], 255.0) == covered
        gain = summary["retention_delta_l"]
        assert abs(gain - (covered - uncovered)) < 1e-9
        assert abs(gain - summary["avoided_losses_l"]) < 1e-9
        assert abs(summary["delta_residual_l"]) < 1e-9
        assert round(gain, 2) == expected[name]
        assert summary["required_gain_l"] == 20
        assert summary["status"] == ("passed" if gain >= 20 else "failed")
        gains[name] = gain
    assert gains["transparent-control"] == 0
    return {"days": 7, "retention_delta_l": gains}
