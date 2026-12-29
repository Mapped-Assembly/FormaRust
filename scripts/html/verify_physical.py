"""Check the ten-carton trials against the installed Rust/MuJoCo service."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from copy import deepcopy
from pathlib import Path
from typing import Any

import physical_benchmark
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
    evidence = report["transfer_evidence"]
    assert evidence["scope"] == "dock" and len(evidence["jobs"]) == 10
    assert evidence["verified"] == evidence["virtual"] == len(receipts)
    assert evidence["failed"] == int(trial in ("miss", "jam"))
    assert evidence["unresolved"] == int(trial == "cancel")
    feedback = report["feedback"]
    rows = []
    for i in range(1, 11):
        job, item, ship = f"move{i}", f"carton{i}", f"ship{i}"
        lane = report["machines"][job]
        recovery = lane["recovery"]
        x = feedback["observations"][f"body:{item}:x_mm"]
        mode = trial if i == affected else "open"
        row = {"entity": item, "job": job, "final_x_mm": x, "status": lane["status"]}
        proof = evidence["jobs"][job]
        assert proof["entity"] == item and proof["tick"] == factory["gates"][job]
        row["verdict"] = proof["verdict"]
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
            assert proof["verdict"] == ("unresolved" if mode == "cancel" else "failed")
            assert proof["receipt_index"] is None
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
        assert proof["verdict"] == "verified"
        index = proof["receipt_index"]
        assert type(index) is int and 0 <= index < len(receipts)
        assert report["receipts"][index] is r
        assert r["entity"] == item and r["peak_push_n"] > 0
        assert lane["status"] == r["status"] == "completed"
        assert r["action_id"] == job and r["time_s"] == lane["time_s"]
        assert 0 < r["time_s"] <= feedback["time_s"] and r["dwell_s"] >= 0.179999
        obs = r["observations"]
        support = f'contact:["bed{i}","box{i}"]'
        for sample in (obs, feedback["observations"]):
            assert sample["contact_pairs_complete"] == 1
            assert sample.get(f'contact:["box{i}","face{i}"]', 0) == 0
            assert sample[f"body:pusher{i}:x_mm"] + 23 < sample[f"body:{item}:x_mm"]
            assert sample[support] >= 0.7
            assert 120 <= sample[f"body:{item}:x_mm"] <= 126
            assert abs(sample[f"body:{item}:y_mm"] - (i - 1) * 120) <= 3
            assert 13 <= sample[f"body:{item}:z_mm"] <= 17
            assert sample[f"body:{item}:travel_mm"] >= 90
            assert 0 <= sample[f"body:{item}:linear_speed_m_s"] <= 0.005
            assert 0 <= sample[f"body:{item}:angular_speed_rad_s"] <= 0.1
        event = operations[job]
        assert event["tick"] == factory["gates"][job]
        assert abs(event["tick"] - r["time_s"] * 1000) < 1e-5
        assert event["action"]["evidence"] == f"mujoco/{factory['run_sha256']}/{job}"
        assert r["evidence"] == event["action"]["evidence"]
        assert operations[ship]["action"]["id"] == event["action"]["id"] == item
        assert operations[ship]["tick"] > event["tick"]
        assert item not in factory["ledger"]["active"]
        row.update(
            dwell_s=r["dwell_s"],
            support_n=obs[support],
            peak_push_n=r["peak_push_n"],
            tick=event["tick"],
            evidence=r["evidence"],
        )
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
        "other_run",
        "no_push",
        "bad_count",
        "stale_terminal",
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
        elif fault == "other_run":
            first["evidence"] = "mujoco/unrelated/move1"
        elif fault == "no_push":
            first["peak_push_n"] = 0
        elif fault == "bad_count":
            bad["transfer_evidence"]["verified"] -= 1
        elif fault == "stale_terminal":
            bad["feedback"]["observations"][f'contact:["bed{i}","box{i}"]'] = 0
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
        "travel_mm",
        "x_mm",
        "angular_speed_rad_s",
        "linear_speed_m_s",
        "tolerance",
        "timeout_s",
        "rate",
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
    print(
        "Rejected altered contact, motion and time limits before execution", flush=True
    )


def reject_substitution(service: Path, src: Path) -> None:
    """Change the compiled participants with valid hashes to exercise Rust binding."""
    for name, field, replacement, message in (
        ("wrong-payload", "payload_geom", "box2", b"free payload"),
        ("wrong-driver", "driver_geom", "face2", b"matching pusher"),
        ("wrong-bed", "support_geom", "bed2", b"fixed bed"),
        ("wrong-barrier", "barrier_geom", "stop2", b"barrier"),
    ):
        bad = src.parent / name
        bad.mkdir(exist_ok=True)
        (bad / "model.xml").write_bytes((src / "model.xml").read_bytes())
        config = json.loads((src / "configuration.json").read_bytes())
        spec = config["transfer_contacts"]["move9"]
        target = spec["dock"] if field == "barrier_geom" else spec
        target[field] = replacement
        data = json.dumps(
            config, ensure_ascii=False, sort_keys=True, separators=(",", ":")
        ).encode()
        (bad / "configuration.json").write_bytes(data)
        for filename in ("machine-package.json", "task.json"):
            obj = json.loads((src / filename).read_bytes())
            obj.get("adapter", obj)["configuration_sha256"] = hashlib.sha256(
                data
            ).hexdigest()
            (bad / filename).write_text(json.dumps(obj))
        result = subprocess.run(
            [service, "execute", bad / "machine-package.json", bad / "task.json"],
            capture_output=True,
            timeout=30,
            check=False,
        )
        (bad / "stderr.txt").write_bytes(result.stderr)
        assert (
            result.returncode != 0 and not result.stdout and message in result.stderr
        ), result.stderr


def run(service: Path, out: Path) -> None:
    """Keep inputs and raw reports even when an acceptance assertion fails."""
    if not __debug__:
        raise RuntimeError("Verification requires Python assertions")
    benchmarks = []
    for trial, lane in [("open", 1)] + [
        (mode, i) for i in (2, 9) for mode in ("clear", "jam", "miss", "cancel")
    ]:
        modes = ["open"] * 10
        modes[lane - 1] = "clear" if trial == "cancel" else trial
        folder = out / f"{trial}-{lane}"
        folder.mkdir(parents=True, exist_ok=True)
        src = generate(folder / "line", modes, paired=True)
        physical_benchmark.check_pair(out / "open-1/line", src, trial, lane)
        metrics = folder / "benchmark.json"
        metrics.unlink(missing_ok=True)
        cmd = [
            str(service),
            "execute",
            str(src / "machine-package.json"),
            str(src / "task.json"),
            "--benchmark-out",
            str(metrics),
        ]
        cancel_ms = 2400 if trial == "cancel" else None
        if cancel_ms is not None:
            cmd.extend(["--cancel-after-ms", str(cancel_ms)])
        result = subprocess.run(cmd, capture_output=True, timeout=90, check=False)
        (folder / "report.json").write_bytes(result.stdout)
        (folder / "stderr.txt").write_bytes(result.stderr)
        assert result.returncode == (0 if trial in ("open", "clear") else 1), (
            result.stderr
        )
        report = json.loads(result.stdout)
        task = json.loads((src / "task.json").read_bytes())
        package = json.loads((src / "machine-package.json").read_bytes())
        inputs = json.dumps(
            [task, package], sort_keys=True, ensure_ascii=False, separators=(",", ":")
        ).encode()
        assert report["factory"]["run_sha256"] == hashlib.sha256(inputs).hexdigest()
        assert (
            report["factory"]["ledger"]["history"]["initial"]
            == task["factory"]["project"]["initial"]
        )
        rows = verify(report, trial, lane)
        benchmarks.append(physical_benchmark.record(folder, result.stdout, cancel_ms))
        if trial == "open":
            reject_substitution(service, src)
            reject_corruption(report)
            reject_weakened_gates(service, src)
        (folder / "cartons.json").write_text(json.dumps(rows, indent=2))
        print(
            folder.name,
            sum("tick" in row for row in rows),
            "verified transfers",
            flush=True,
        )
    physical_benchmark.publish(out, service, benchmarks)


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
