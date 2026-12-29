"""Reconcile the six #123 transfer reports by stock identity, on both hosts."""

from __future__ import annotations

import csv
import gzip
import hashlib
import json
import sys
from pathlib import Path
from typing import Any

from verify_transfer import check

CASES = (
    "feedback-transfer",
    "blocked-path",
    "missed-carton",
    "recoverable-barrier",
    "jammed-barrier",
    "missed-with-barrier",
)


def rows(name: str, pair: dict[str, Any]) -> list[dict[str, Any]]:
    """Count each opening carton once and distinguish motion from virtual dispatch."""
    index = CASES.index(name)
    native, browser = pair["native"], pair["browser"]
    for report in (native, browser):
        check(report, index)
    factory = native["factory"]
    assert browser["factory"] == factory
    x_key = "body:carton:x_mm"
    obs = native["feedback"]["observations"]
    web_obs = browser["feedback"]["observations"]
    for axis in "xyz":
        key = f"body:carton:{axis}_mm"
        assert abs(obs[key] - web_obs[key]) < 0.2
    history = factory["ledger"]["history"]
    stock = [
        s
        for s in history["initial"]
        if s["entity"]["components"]
        == [{"material": "carton", "unit": "piece", "quantity": 1}]
    ]
    ids = {s["entity"]["id"] for s in stock}
    assert len(ids) == len(stock) == (10 if index >= 3 else 1)
    expected = {"carton": "lot-carton"}
    if index >= 3:
        expected.update({f"carton-{i}": f"lot-{i}" for i in range(1, 11) if i != 3})
    assert {s["entity"]["id"]: s["source"] for s in stock} == expected
    assert all(s["at"] == "infeed" for s in stock)
    events = history["events"]
    by_job = {event["operation"]: event for event in events}
    assert len(by_job) == len(events)
    assert [event["expected_revision"] for event in events] == list(range(len(events)))
    dispatches = [e for e in events if e["action"]["kind"] == "dispatch"]
    shipped = {e["action"]["id"]: e for e in dispatches}
    ok = native["status"] == "completed"
    assert len(shipped) == len(dispatches)
    assert set(shipped) == (ids if ok else ids - {"carton"})
    assert len(events) == 1 + len(shipped) + int(ok)
    for host in (native, browser):
        sample = host["feedback"]["observations"]
        assert sample["contact_pairs_complete"] == 1
        assert all(
            f"geom:{name}:normal_force_n" in sample for name in ("box", "face", "bed")
        )
        assert len(host["receipts"]) == int(ok)
        if ok:
            receipt = host["receipts"][0]
            assert receipt["action_id"] == "move" and receipt["status"] == "completed"
            assert receipt["time_s"] == host["feedback"]["time_s"]
            assert receipt["observations"] == sample
            assert receipt["positions"] == host["feedback"]["positions"]
            assert abs(receipt["positions"]["slide"] - 100) <= 0.25
            assert abs(sample["body:carton:y_mm"]) <= 3
            assert 13 <= sample["body:carton:z_mm"] <= 17
            assert sample["body:carton:travel_mm"] >= 90
            assert sample["body:carton:linear_speed_m_s"] <= 0.005
            assert sample["body:carton:angular_speed_rad_s"] <= 0.1
    if ok:
        move = by_job["transfer"]
        assert move["action"]["id"] == "carton" and move["action"]["kind"] == "transfer"
        assert move["at"] == "infeed" and move["action"]["to"] == "dock"
    result = []
    for opening in stock:
        item = opening["entity"]["id"]
        measured = item == "carton"
        sent = shipped.get(item)
        if sent is not None:
            assert sent["action"]["destination"] == "truck-3"
            assert sent["at"] == ("dock" if measured else "infeed")
            assert sent["operation"] == (
                "dispatch" if measured else "ship-" + item.removeprefix("carton-")
            )
        row = {
            "case": name,
            "lot": opening["source"],
            "entity": item,
            "motion": ("settled" if ok else "failed") if measured else "virtual",
            "inventory": "virtual_dispatch" if sent else "held",
            "dispatch_job": sent["operation"] if sent else "",
            "dispatch_ms": sent["tick"] if sent else "",
            "transfer_ms": by_job["transfer"]["tick"] if measured and ok else "",
            "dwell_ms": round(native["receipts"][0]["dwell_s"] * 1000, 6)
            if measured and ok
            else "",
            "native_x_mm": round(obs[x_key], 6) if measured else "",
            "browser_x_mm": round(web_obs[x_key], 6) if measured else "",
            "terminal_pusher_n": round(obs.get('contact:["box","face"]', 0.0), 6)
            if measured
            else "",
            "terminal_bed_n": round(obs.get('contact:["bed","box"]', 0.0), 6)
            if measured
            else "",
            "run_sha256": factory["gate"]["run_sha256"],
        }
        result.append(row)
    return result


def audit(source: Path, destination: Path) -> None:
    """Publish the per-carton table only after the complete matrix passes."""
    if not __debug__:
        raise RuntimeError("Verification requires Python assertions")
    raw = source.read_bytes()
    if source.suffix == ".gz":
        raw = gzip.decompress(raw)
        provenance = json.loads(source.with_name("source.json").read_bytes())
        assert hashlib.sha256(raw).hexdigest() == provenance["report_sha256"]
    reports = json.loads(raw)
    assert set(reports) == set(CASES)
    records = [row for case in CASES for row in rows(case, reports[case])]
    with destination.open("w", newline="", encoding="utf-8") as output:
        writer = csv.DictWriter(
            output, fieldnames=list(records[0]), lineterminator="\n"
        )
        writer.writeheader()
        writer.writerows(records)
    print(f"Audited {len(records)} opening cartons across {len(CASES)} paired runs")


if __name__ == "__main__":
    audit(Path(sys.argv[1]), Path(sys.argv[2]))
