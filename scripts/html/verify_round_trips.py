"""Reconcile every physical handoff and return against one continuous ledger."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from copy import deepcopy
from math import atan2, degrees
from pathlib import Path
from typing import Any

from round_trip_fixture import generate
from verify_delivery import JOBS, contact, verify_loading
from verify_truck import canonical, pin

Record = dict[str, Any]
Gates = dict[str, int]
CANCEL_MS = 24000
CASES = {"open": "completed", "blocked": "faulted", "cancel": "cancelled"}


def payloads(index: int) -> dict[str, str]:
    """Compute the expected identities independently of both executors."""
    return {f"move{i}": f"carton{index * 10 + i}" for i in range(1, 11)}


def clocks(samples: dict[str, Record]) -> Gates:
    """Require a complete set of distinct, released and settled cartons."""
    assert samples.keys() == JOBS.keys()
    for sample in samples.values():
        assert sample["dwell_ms"] >= 180 and sample["peak_pusher_n"] > 0
        assert sample["pusher_n"] == 0 and 0 <= sample["speed_m_s"] <= 0.005
        assert 0 <= sample["spin_rad_s"] <= 0.1
    return {job: sample["tick"] for job, sample in samples.items()}


def transfers(report: Record, index: int) -> Record:
    """Check both sides of each transfer and recover the trip's measured gates."""
    trip = report["truck_dispatch"]["trips"][index]
    batch = payloads(index)
    assert trip["payloads"] == batch
    if index:
        dock = clocks(trip["staging"])
    else:
        assert not trip["staging"]
        dock, _ = verify_loading({**report, "truck_dispatch": trip})
    loads = clocks(trip["loads"])
    unloads = clocks(trip["unloads"])
    for lane in range(1, 11):
        job, y = f"move{lane}", (lane - 1) * 120
        if index:
            stage = trip["staging"][job]
            assert stage["peak_feed_n"] > 0 and abs(stage["feed_mm"]) <= 0.5
            assert abs(stage["slide_mm"] - 100) <= 0.5
            assert 120 <= stage["x_mm"] <= 126 and abs(stage["y_mm"] - y) <= 3
            assert 13 <= stage["z_mm"] <= 17 and stage["dock_n"] >= 0.7
            assert stage["deck_n"] == stage["barrier_n"] == 0
        load = trip["loads"][job]
        assert load["deck_n"] >= 0.7 and load["barrier_n"] == load["dock_n"] == 0
        assert abs(load["x_mm"] - 268) <= 8 and abs(load["y_mm"] - y) <= 6
        assert 13 <= load["z_mm"] <= 17 and abs(load["slide_mm"] - 100) <= 0.5
        unload = trip["unloads"][job]
        assert unload["receiver_n"] >= 0.7 and unload["deck_n"] == 0
        assert abs(unload["slide_mm"]) <= 0.5 and unload["pusher_x_mm"] > 689
        assert abs(unload["x_mm"] - (395 + 45 * index)) <= 8
        assert abs(unload["y_mm"] - (5400 + y)) <= 12 and 12 <= unload["z_mm"] <= 17
    assert trip["minimum_deck_n_in_transit"] >= 0.7
    assert trip["peak_steer_deg"] >= 8 and trip["peak_yaw_deg"] >= 5
    arrival = trip["arrival"]
    assert arrival["dwell_ms"] >= 180 and 0 <= arrival["speed_mm_s"] < 5
    assert abs(arrival["yaw_deg"]) <= 0.25 and abs(arrival["steer_deg"]) <= 1
    assert abs(arrival["x_mm"] - 628) <= 4 and abs(arrival["y_mm"] - 5940) <= 10
    return {
        "payloads": batch,
        "dock": dock,
        "loads": loads,
        "arrival": arrival["tick"],
        "unloads": unloads,
        "returned": None,
    }


def verify_return(home: Record, arrival: Record) -> None:
    """Prove wheel reversal, the turn back, and a stationary aligned deck."""
    assert home["minimum_wheel_rad_s"] < -0.1 and home["peak_steer_deg"] >= 8
    assert home["peak_yaw_deg"] >= 5 and 0 <= home["max_track_error_mm"] <= 45
    assert 5388 <= home["reverse_mm"] <= 5412
    assert abs(arrival["y_mm"] - home["y_mm"] - home["reverse_mm"]) < 2
    assert abs(home["x_mm"] - 268) < 1.5 and abs(home["y_mm"] - 540) < 1
    assert home["dwell_ms"] >= 180 and abs(home["yaw_deg"]) <= 0.1
    assert abs(home["steer_deg"]) <= 1 and 0 <= home["speed_mm_s"] < 1
    assert 0 <= home["wheel_speed_rad_s"] < 0.05


def timeline(report: Record, trial: str, trips: int) -> list[Record]:
    """Match the observed phase sequence to the same uninterrupted 2 ms clock."""
    truck = report["truck_dispatch"]
    end = report["factory"]["tick"]
    assert 0 < end and abs(report["feedback"]["time_s"] * 1000 - end) < 1e-5
    assert truck["truck"] == "truck" and truck["dispatch_tick"] is None
    assert truck["trip_count"] == trips
    assert (
        truck["trip"]
        == len(truck["trips"])
        == (trips if trial == "open" else 2 if trial == "blocked" else 1)
    )
    assert truck["received"] == (trips * 10 if trial == "open" else 10)
    current = truck["trips"][-1]
    for key in ("loads", "unloads", "arrival", "minimum_deck_n_in_transit"):
        assert truck[key] == current[key]
    assert truck["arrival_tick"] == (
        current["arrival"]["tick"] if current["arrival"] else None
    )
    events = iter(truck["events"])
    last = -1

    def phase(name: str) -> int:
        """Require each transition once, in order, including the final hold."""
        nonlocal last
        event = next(events, None)
        assert event and event["phase"] == name, (name, event)
        t = event["tick"]
        assert last < t <= end and t % 2 == 0
        last = t
        return t

    assert phase("dock") == 0
    observed: list[Record] = []
    for index in range(trips):
        gates = {
            "payloads": payloads(index),
            "dock": {},
            "loads": {},
            "arrival": None,
            "unloads": {},
            "returned": None,
        }
        observed.append(gates)
        if index >= truck["trip"]:
            continue
        trip = truck["trips"][index]
        if index:
            assert phase("resetting_slides") == observed[index - 1]["returned"]
            feeding = phase("feeding")
            if trial == "blocked":
                assert "Reload feeder incomplete" in report["error"]
                assert trip["payloads"] == gates["payloads"]
                assert not trip["staging"] and not trip["loads"] and not trip["unloads"]
                assert trip["arrival"] is trip["return"] is None
                continue
            assert phase("withdrawing") >= feeding + 180
            stage = phase("staging")
        gates.update(transfers(report, index))
        dock, pack, unpack = gates["dock"], gates["loads"], gates["unloads"]
        assert all(
            t > 0 and t % 2 == 0
            for t in (*dock.values(), *pack.values(), *unpack.values())
        )
        if index:
            assert min(dock.values()) >= stage + 180
        assert phase("loading") == max(dock.values())
        assert phase("retracting") + 180 <= min(pack.values())
        assert phase("driving") == max(pack.values())
        assert phase("unloading") == gates["arrival"] >= max(pack.values()) + 180
        assert phase("returning") + 180 <= min(unpack.values())
        assert phase("returning_empty") == max(unpack.values())
        if trial == "cancel":
            assert end == CANCEL_MS and trip["return"] is None
            continue
        home = trip["return"]
        verify_return(home, trip["arrival"])
        assert phase("reverse_docking") == home["docking_tick"] <= home["tick"] - 180
        gates["returned"] = home["tick"]
    assert truck["phase"] == ("delivered" if trial == "open" else "held")
    assert phase(truck["phase"]) == end and next(events, None) is None
    if trial == "open":
        assert observed[-1]["returned"] == end
    return observed


def verify_ledger(factory: Record, observed: list[Record], trial: str) -> None:
    """Reconstruct all ordered revisions, retained stock and outstanding locks."""
    assert factory["trips"] == observed and factory["dispatch_tick"] is None
    current = observed[-1 if trial == "open" else 1 if trial == "blocked" else 0]
    for key, field in (
        ("dock", "gates"),
        ("loads", "load_gates"),
        ("unloads", "unload_gates"),
    ):
        assert factory[field] == {job: current[key].get(job) for job in JOBS}
    assert (
        factory["arrival_tick"] == current["arrival"]
        and factory["return_tick"] == current["returned"]
    )
    events: list[Record] = []
    active = {"truck": {"at": "dock"}}
    locks = ["entity/truck"]

    def event(tick: int, op: str, at: str, **action: str) -> None:
        """Bind each transfer to its own digest and trip-scoped operation."""
        if action["kind"] == "transfer":
            action["evidence"] = f"mujoco/{factory['run_sha256']}/{op}"
        events.append(
            {
                "operation": op,
                "tick": tick,
                "at": at,
                "expected_revision": len(events),
                "action": action,
            }
        )

    for index, trip in enumerate(observed):
        prefix = f"trip/{index + 1}/" if index else ""
        batch = trip["payloads"]
        for job, item in batch.items():
            active[item] = {"at": "receiving" if job in trip["unloads"] else "infeed"}
            if job not in trip["unloads"]:
                locks.append(f"entity/{item}")
        for t, j in sorted((t, j) for j, t in trip["dock"].items()):
            event(
                t,
                prefix + j,
                "infeed",
                kind="transfer",
                id=batch[j],
                carrier=j.replace("move", "shuttle"),
                to="dock",
            )
        for t, j in sorted((t, j) for j, t in trip["loads"].items()):
            event(
                t,
                prefix + "load/" + j,
                "dock",
                kind="pack",
                id=batch[j],
                container="truck",
            )
        if trip["arrival"] is not None:
            event(
                trip["arrival"],
                prefix + "haul",
                "dock",
                kind="transfer",
                id="truck",
                carrier="truck",
                to="receiving",
            )
            active["truck"] = {"at": "receiving"}
        for t, j in sorted((t, j) for j, t in trip["unloads"].items()):
            event(
                t,
                prefix + "unload/" + j,
                "receiving",
                kind="unpack",
                id=batch[j],
                container="truck",
            )
        if trip["returned"] is not None:
            event(
                trip["returned"],
                prefix + "return",
                "receiving",
                kind="transfer",
                id="truck",
                carrier="truck",
                to="dock",
            )
            active["truck"] = {"at": "dock"}
    ledger = factory["ledger"]
    assert ledger["history"]["events"] == events
    completed = [r for r in factory["receipts"] if r["event"] == "completed"]
    assert [(r["job"], r["tick"], r["inventory_revision"]) for r in completed] == [
        (e["operation"], e["tick"], i) for i, e in enumerate(events[: len(JOBS)], 1)
    ]
    opening = ledger["history"]["initial"]
    assert len(opening) == len(active)
    assert {s["entity"]["id"]: s["at"] for s in opening} == {
        i: "dock" if i == "truck" else "infeed" for i in active
    }
    assert ledger["active"] == active
    assert ledger["entities"] == {
        i: {"created": 0, "retired": None, "contents": []} for i in active
    }
    complete = trial == "open"
    assert factory["status"] == ("complete" if complete else "reconciliation_required")
    assert not factory["pending"]
    assert factory["completed"] == sorted(JOBS) + (["delivery"] if complete else [])
    assert factory["running"] == (
        {}
        if complete
        else {"delivery": {"resource": "truck", "until": None, "locks": sorted(locks)}}
    )


def verify_world(feedback: Record, trial: str, trips: int) -> None:
    """Locate all opening free bodies, including earlier deliveries and waiting stock."""
    obs, axes = feedback["observations"], feedback["positions"]
    assert obs["geom:deck:normal_force_n"] == 0
    rates = [axes[f"roll{i}"] for i in range(1, 7)]
    assert sum(contact(obs, f"tire{i}", "road") for i in range(1, 7)) > 1
    if trial == "cancel":
        assert max(rates) < -0.1 and 540 < obs["body:truck:y_mm"] < 5930
        assert obs["body:truck:linear_speed_m_s"] > 0.05
    else:
        assert max(abs(axes[s]) for s in ("steer5", "steer6")) <= 1
        assert (
            max(map(abs, rates)) < 0.05 and obs["body:truck:linear_speed_m_s"] < 0.001
        )
        assert (
            abs(obs["body:truck:x_mm"] - 268) < 1.5
            and abs(obs["body:truck:y_mm"] - 540) < 1
        )
        yaw = degrees(atan2(obs["body:truck:rotation_3"], obs["body:truck:rotation_0"]))
        assert abs(yaw) <= 0.1
    if trial == "blocked":
        assert contact(obs, "rail", "feed_stop") > 0 and axes["feed"] < 35
    else:
        assert abs(axes["feed"]) <= 0.5
    for index in range(trips):
        for i in range(1, 11):
            number = 10 * index + i
            item, box = f"body:carton{number}:", f"box{number}"
            assert contact(obs, box, "deck") == contact(obs, box, f"shoe{i}") == 0
            assert abs(axes[f"unload{i}"]) <= 0.5
            if trial != "open" and index:
                assert contact(obs, box, f"bed{i}") >= 0.7
                assert abs(obs[item + "x_mm"] - 65) <= 2
                continue
            assert contact(obs, box, f"receive{i}") >= 0.7
            assert abs(obs[item + "x_mm"] - (395 + 45 * index)) <= 8
            assert abs(obs[item + "y_mm"] - (5400 + 120 * (i - 1))) <= 12
            assert 12 <= obs[item + "z_mm"] <= 17
            assert 0 <= obs[item + "linear_speed_m_s"] <= 0.005
            assert 0 <= obs[item + "angular_speed_rad_s"] <= 0.1


def verify(report: Record, trial: str, trips: int = 3) -> None:
    """Apply the same independent audit to a native or offline browser report."""
    if not __debug__:
        raise RuntimeError("Verification requires Python assertions")
    assert trips in (2, 3) and report["status"] == CASES[trial], report.get("error")
    observed = timeline(report, trial, trips)
    verify_ledger(report["factory"], observed, trial)
    verify_world(report["feedback"], trial, trips)
    truck = report["truck_dispatch"]
    obs = report["feedback"]["observations"]
    assert abs(obs["body:truck:x_mm"] - 268 - truck["lateral_mm"]) < 1e-5
    assert abs(obs["body:truck:y_mm"] - 540 - truck["travel_mm"]) < 1e-5


def reject_corruption(report: Record) -> None:
    """Prove the audit rejects invented returns, recycled stock and stale evidence."""
    for label, corrupt in {
        "forward wheels": lambda t, f: t[0]["return"].update(minimum_wheel_rad_s=2),
        "missed dock": lambda t, f: t[0]["return"].update(x_mm=300),
        "moving return": lambda t, f: t[1]["return"].update(speed_mm_s=6),
        "early return": lambda t, f: t[0]["return"].update(tick=90),
        "missing turn": lambda t, f: t[0]["return"].update(peak_yaw_deg=0),
        "short dwell": lambda t, f: t[1]["return"].update(dwell_ms=12),
        "reused carton": lambda t, f: t[1]["payloads"].update(move2="carton2"),
        "no feed contact": lambda t, f: t[1]["staging"]["move9"].update(peak_feed_n=0),
        "no deck support": lambda t, f: t[1]["loads"]["move2"].update(deck_n=0),
        "occupied slot": lambda t, f: t[1]["unloads"]["move2"].update(x_mm=395),
        "stale gate": lambda t, f: f["trips"][1]["dock"].update(move2=100),
        "duplicate credit": lambda t, f: f["ledger"]["history"]["events"].append(
            f["ledger"]["history"]["events"][0]
        ),
        "lost stock": lambda t, f: f["ledger"]["active"].pop("carton9"),
    }.items():
        bad = deepcopy(report)
        corrupt(bad["truck_dispatch"]["trips"], bad["factory"])
        try:
            verify(bad, "open")
        except AssertionError:
            continue
        raise AssertionError(f"Accepted corrupt truck report with {label}")


def reject_inputs(service: Path, line: Path) -> None:
    """Re-pin invalid physical bindings so only the intended contract can reject them."""
    for fault, reason in (
        ("wrong-finger", b"reload finger"),
        ("reused-stock", b"reload carton"),
        ("wrong-comb", b"reload comb"),
        ("short-bed", b"reload bed capacity"),
        ("missing-stock", b"MANIFEST"),
        ("forward-only", b"cannot reverse"),
    ):
        config, package, task = [
            json.loads((line / f"{name}.json").read_bytes())
            for name in ("configuration", "machine-package", "task")
        ]
        plan = config["truck_dispatch"]["round_trips"]
        first, second = plan["reloads"]
        if fault == "wrong-finger":
            first["fingers"]["move2"] = first["fingers"]["move9"]
        elif fault == "reused-stock":
            second["stock"]["move9"] = first["stock"]["move9"]
        elif fault == "wrong-comb":
            plan["feeder"] = "slide1"
        elif fault == "short-bed":
            plan["pitch_mm"] = 62
        elif fault == "missing-stock":
            task["factory"]["project"]["initial"].pop()
        elif fault == "forward-only":
            wheel = next(
                a for a in config["definition"]["axes"] if a["axis_id"] == "roll2"
            )
            wheel["minimum"] = -0.1
        folder = line.parent / fault
        folder.mkdir(exist_ok=True)
        (folder / "model.xml").write_bytes((line / "model.xml").read_bytes())
        pin(folder, config, package, task)
        result = subprocess.run(
            [service, "execute", folder / "machine-package.json", folder / "task.json"],
            capture_output=True,
            check=False,
            timeout=60,
        )
        (folder / "stderr.txt").write_bytes(result.stderr)
        assert result.returncode and not result.stdout and reason in result.stderr, (
            fault,
            result.stderr,
        )


def run(service: Path, out: Path) -> None:
    """Retain the three reproducible model packages and native clock histories."""
    if not __debug__:
        raise RuntimeError("Verification requires Python assertions")
    for trial in CASES:
        folder = out / trial
        line = generate(folder / "line", trial)
        cmd = [
            str(service),
            "execute",
            str(line / "machine-package.json"),
            str(line / "task.json"),
        ]
        if trial == "cancel":
            cmd.extend(["--cancel-after-ms", str(CANCEL_MS)])
        result = subprocess.run(cmd, check=False, capture_output=True, timeout=900)
        (folder / "report.json").write_bytes(result.stdout)
        (folder / "stderr.txt").write_bytes(result.stderr)
        assert result.returncode == (0 if trial == "open" else 1), result.stderr
        report = json.loads(result.stdout)
        verify(report, trial)
        package, task = [
            json.loads((line / f"{name}.json").read_bytes())
            for name in ("machine-package", "task")
        ]
        factory = report["factory"]
        assert (
            factory["run_sha256"]
            == hashlib.sha256(canonical([task, package])).hexdigest()
        )
        assert (
            factory["ledger"]["history"]["initial"]
            == task["factory"]["project"]["initial"]
        )
        if trial == "open":
            reject_corruption(report)
            reject_inputs(service, line)
        print(
            trial,
            report["truck_dispatch"]["received"],
            "received",
            len(factory["ledger"]["history"]["events"]),
            "events",
            factory["tick"],
            "ms",
            flush=True,
        )


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
