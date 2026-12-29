"""Check the ten-carton trials against the installed Rust/MuJoCo service."""

from __future__ import annotations

import json
import subprocess
import sys
from copy import deepcopy
from pathlib import Path
from typing import Any

from verify_workcell import generate


def verify(report: dict[str, Any], trial: str, affected: int) -> list[dict[str, Any]]:
    """Audit Rust receipts against independent inventory and observation invariants."""
    factory = report["factory"]
    failed = trial in ("miss", "jam", "cancel")
    expected = (
        "cancelled" if trial == "cancel" else "faulted" if failed else "completed"
    )
    assert report["status"] == expected
    assert factory["status"] == ("reconciliation_required" if failed else "complete")
    events = factory["ledger"]["history"]["events"]
    receipts = {r["job"]: r for r in report["receipts"]}
    operations = {e["operation"]: e for e in events}
    assert len(receipts) == len(report["receipts"]) == 10 - int(failed)
    assert len(operations) == len(events) == 2 * len(receipts)
    feedback = report["feedback"]
    rows = []
    for i in range(1, 11):
        job, item, ship = f"move{i}", f"carton{i}", f"ship{i}"
        lane = report["machines"][job]
        recovery = lane["recovery"]
        x = feedback["observations"][f"body:{item}:x_mm"]
        mode = trial if i == affected else "open"
        row = {"entity": item, "job": job, "final_x_mm": x, "status": lane["status"]}
        rows.append(row)
        if mode in ("clear", "jam"):
            assert recovery["decision"] == "clear" and recovery["force_n"] > 0
            assert recovery["axis"] == f"lift{i}" and recovery["target"] == 50
            assert recovery["obstacle"] == f"barrier{i}"
            before = recovery["feedback"]
            assert 64 < before["observations"][f"body:{item}:x_mm"] < 66
            assert 3.49 <= before["time_s"] <= 3.51
            assert before["time_s"] < lane["time_s"] <= 7.01
            assert recovery["outcome"] == (
                "verified" if mode == "clear" else "escalated"
            )
        elif mode == "miss":
            assert recovery["decision"] == "escalate"
            assert recovery["reason"] == "payload_unconfirmed"
            assert abs(feedback["positions"][f"slide{i}"] - 100) <= 0.25
            assert abs(feedback["positions"][f"lift{i}"]) < 0.25
            assert abs(x - 28) < 1
        else:
            assert recovery is None
        if mode in ("jam", "miss", "cancel"):
            assert lane["status"] == expected
            assert (
                job not in receipts and job not in operations and ship not in operations
            )
            assert factory["gates"][job] is None and ship in factory["pending"]
            assert factory["running"][job]["locks"] == [f"entity/{item}"]
            assert factory["ledger"]["active"][item] == {"at": "infeed"}
            if mode != "miss":
                assert 64 < x < 66
            if mode == "cancel":
                assert abs(feedback["time_s"] - 2.4) < 1e-6
            continue
        r = receipts[job]
        assert lane["status"] == r["status"] == "completed"
        assert r["action_id"] == job and r["time_s"] == lane["time_s"]
        assert 0 < r["time_s"] <= feedback["time_s"] and r["dwell_s"] >= 0.179999
        obs = r["observations"]
        support = f'contact:["bed{i}","box{i}"]'
        for sample in (obs, feedback["observations"]):
            assert sample["contact_pairs_complete"] == 1
            assert sample.get(f'contact:["box{i}","face{i}"]', 0) == 0
            assert sample[f"body:pusher{i}:x_mm"] + 23 < sample[f"body:{item}:x_mm"]
        assert obs[support] >= 0.7 and feedback["observations"][support] >= 0.7
        assert 120 <= obs[f"body:{item}:x_mm"] <= 126 and 120 <= x <= 126
        assert obs[f"body:{item}:travel_mm"] >= 90
        event = operations[job]
        assert event["tick"] == factory["gates"][job]
        assert abs(event["tick"] - r["time_s"] * 1000) < 1e-5
        assert event["action"]["evidence"] == f"mujoco/{factory['run_sha256']}/{job}"
        assert operations[ship]["action"]["id"] == event["action"]["id"] == item
        assert operations[ship]["tick"] > event["tick"]
        assert item not in factory["ledger"]["active"]
        row.update(dwell_s=r["dwell_s"], support_n=obs[support], tick=event["tick"])
    return rows


def reject_corruption(report: dict[str, Any]) -> None:
    """Prove that corrupting an otherwise successful report fails the audit."""
    for fault in (
        "missing",
        "duplicate",
        "stale",
        "unsupported",
        "loaded",
        "wrong_item",
    ):
        bad = deepcopy(report)
        receipts = bad["receipts"]
        first = receipts[0]
        i = first["job"].removeprefix("move")
        if fault == "missing":
            receipts.pop()
        elif fault == "duplicate":
            receipts.append(first)
        elif fault == "stale":
            first["time_s"] -= 0.02
        elif fault == "unsupported":
            first["observations"][f'contact:["bed{i}","box{i}"]'] = 0
        elif fault == "loaded":
            first["observations"][f'contact:["box{i}","face{i}"]'] = 1
        else:
            bad["factory"]["ledger"]["history"]["events"][0]["action"]["id"] = "other"
        try:
            verify(bad, "open", 1)
        except AssertionError:
            continue
        raise AssertionError(f"Audit accepted {fault} evidence")


def reject_weakened_gates(service: Path, src: Path) -> None:
    """Keep the task and model pins fixed while changing only the action package."""
    original = json.loads((src / "machine-package.json").read_bytes())
    # Change a non-leading action so validating only the first lane cannot pass.
    for fault in (
        "missing_support",
        "weak_support",
        "wrong_pair",
        "no_release",
        "incomplete",
        "short_dwell",
    ):
        package = deepcopy(original)
        completion = package["actions"][8]["completion"]
        conditions = completion["conditions"]
        support = next(
            p for p in conditions if p["observation"] == 'contact:["bed9","box9"]'
        )
        if fault == "missing_support":
            conditions.remove(support)
        elif fault == "weak_support":
            support["value"] = 0.01
        elif fault == "wrong_pair":
            support["observation"] = 'contact:["bed2","box2"]'
        elif fault == "short_dwell":
            completion["dwell_s"] = 0.002
        else:
            remove = (
                'contact:["box9","face9"]'
                if fault == "no_release"
                else "contact_pairs_complete"
            )
            completion["conditions"] = [
                p for p in conditions if p["observation"] != remove
            ]
        altered = src / f"invalid-{fault}.json"
        altered.write_text(json.dumps(package))
        result = subprocess.run(
            [service, "execute", altered, src / "task.json"],
            check=False,
            capture_output=True,
            timeout=30,
        )
        altered.with_suffix(".stderr").write_bytes(result.stderr)
        assert result.returncode != 0 and not result.stdout, fault
        assert b"transfer contact" in result.stderr and b"move9" in result.stderr, (
            result.stderr
        )
    print("Rejected six altered action packages before execution", flush=True)


def run(service: Path, out: Path) -> None:
    """Keep inputs and raw reports even when an acceptance assertion fails."""
    if not __debug__:
        raise RuntimeError("Verification requires Python assertions")
    for trial, lane in [("open", 1)] + [
        (mode, i) for i in (2, 9) for mode in ("clear", "jam", "miss", "cancel")
    ]:
        modes = ["open"] * 10
        modes[lane - 1] = "clear" if trial == "cancel" else trial
        folder = out / f"{trial}-{lane}"
        folder.mkdir(parents=True, exist_ok=True)
        src = generate(folder / "line", modes, paired=True)
        cmd = [
            str(service),
            "execute",
            str(src / "machine-package.json"),
            str(src / "task.json"),
        ]
        if trial == "cancel":
            cmd.extend(["--cancel-after-ms", "2400"])
        result = subprocess.run(cmd, capture_output=True, timeout=90, check=False)
        (folder / "report.json").write_bytes(result.stdout)
        (folder / "stderr.txt").write_bytes(result.stderr)
        assert result.returncode == (0 if trial in ("open", "clear") else 1), (
            result.stderr
        )
        report = json.loads(result.stdout)
        rows = verify(report, trial, lane)
        if trial == "open":
            reject_corruption(report)
            reject_weakened_gates(service, src)
        (folder / "cartons.json").write_text(json.dumps(rows, indent=2))
        print(
            folder.name,
            sum("tick" in row for row in rows),
            "verified transfers",
            flush=True,
        )


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
