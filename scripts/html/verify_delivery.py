"""Audit dock loading, steering and physical delivery on the native MuJoCo clock."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from copy import deepcopy
from math import atan2, degrees
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from delivery_fixture import CASES, generate
from verify_truck import canonical, pin

Record = dict[str, Any]
Gates = dict[str, int]
JOBS = {f"move{i}": f"carton{i}" for i in range(1, 11)}
CANCEL_MS = 15800


def contact(obs: Record, first: str, second: str) -> float:
    """Only treat a missing sparse pair as zero when both geometries were sampled."""
    assert obs["contact_pairs_complete"] == 1
    for name in (first, second):
        assert obs[f"geom:{name}:normal_force_n"] >= 0
    pair = json.dumps(sorted([first, second]), separators=(",", ":"))
    return obs.get(f"contact:{pair}", 0)


def verify_loading(report: Record) -> tuple[Gates, Gates]:
    """Recover the dock and deck clocks before any carton's second transfer."""
    receipts = {r["job"]: r for r in report["receipts"]}
    loads = report["truck_dispatch"]["loads"]
    assert receipts.keys() == loads.keys() == JOBS.keys()
    assert len(report["receipts"]) == len(JOBS)
    dock, pack = {}, {}
    for job, item in JOBS.items():
        i = int(job.removeprefix("move"))
        y = (i - 1) * 120
        r = receipts[job]
        lane = report["machines"][job]
        assert r["action_id"] == job and r["status"] == lane["status"] == "completed"
        assert r["time_s"] == lane["time_s"] and r["dwell_s"] >= 0.179999
        dock[job] = round(r["time_s"] * 1000)
        assert abs(dock[job] - r["time_s"] * 1000) < 1e-5
        before = r["observations"]
        assert 120 <= before[f"body:{item}:x_mm"] <= 126
        assert abs(before[f"body:{item}:y_mm"] - y) <= 3
        assert contact(before, f"box{i}", f"bed{i}") >= 0.7
        assert (
            contact(before, f"box{i}", f"face{i}")
            == contact(before, f"box{i}", "deck")
            == 0
        )
        load = loads[job]
        pack[job] = load["tick"]
        assert load["deck_n"] >= 0.7 and load["dwell_ms"] >= 180
        assert (
            load["peak_pusher_n"] > 0
            and load["barrier_n"] == load["dock_n"] == load["pusher_n"] == 0
        )
        assert 0 <= load["speed_m_s"] <= 0.005 and 0 <= load["spin_rad_s"] <= 0.1
        assert abs(load["x_mm"] - 268) <= 8 and abs(load["y_mm"] - y) <= 6
        assert 13 <= load["z_mm"] <= 17 and abs(load["slide_mm"] - 100) <= 0.5
    return dock, pack


def verify_unloading(
    report: Record, delivery: Record, trial: str, affected: int
) -> Gates:
    """Match each released carton to its own fixed receiver and final free pose."""
    obs = report["feedback"]["observations"]
    unloads = report["truck_dispatch"]["unloads"]
    expected = set(JOBS) if trial in ("open", "blocked") else set()
    if trial == "blocked":
        expected.remove(f"move{affected}")
    assert set(unloads) == expected
    for job, r in unloads.items():
        bay = delivery["bays"][job]
        item = f"body:{JOBS[job]}:"
        box = job.replace("move", "box")
        assert r["dwell_ms"] >= 180 and r["peak_pusher_n"] > 0
        assert abs(r["slide_mm"]) <= 0.5
        assert abs(report["feedback"]["positions"][bay["slide"]]) <= 0.5
        assert r["pusher_x_mm"] > delivery["target_x_mm"] + 61
        assert r["receiver_n"] >= 0.7 and r["deck_n"] == r["pusher_n"] == 0
        assert 0 <= r["speed_m_s"] <= 0.005 and 0 <= r["spin_rad_s"] <= 0.1
        assert contact(obs, box, bay["bed"]) >= 0.7
        assert contact(obs, box, bay["face"]) == contact(obs, box, "deck") == 0
        assert 0 <= obs[item + "linear_speed_m_s"] <= 0.005
        assert 0 <= obs[item + "angular_speed_rad_s"] <= 0.1
        for pose, prefix in ((r, ""), (obs, item)):
            assert abs(pose[prefix + "x_mm"] - delivery["receiver_x_mm"]) <= 8
            assert abs(pose[prefix + "y_mm"] - bay["slot_y_mm"]) <= 12
            assert 12 <= pose[prefix + "z_mm"] <= 17
    if trial in ("locked", "blocked"):
        for job in JOBS.keys() - expected:
            box = job.replace("move", "box")
            assert contact(obs, box, "deck") >= 0.7
            assert contact(obs, box, delivery["bays"][job]["bed"]) == 0
    return {job: r["tick"] for job, r in unloads.items()}


def verify_ledger(
    factory: Record,
    destination: str,
    dock: Gates,
    pack: Gates,
    unpack: Gates,
    arrival: int | None,
) -> None:
    """Rebuild the whole event stream and the retained, never retired manifest."""
    ledger = factory["ledger"]
    evidence = f"mujoco/{factory['run_sha256']}/"
    complete = unpack.keys() == JOBS.keys()
    assert factory["gates"] == dock and factory["load_gates"] == pack
    assert factory["unload_gates"] == {j: unpack.get(j) for j in JOBS}
    assert factory["dispatch_tick"] is None and factory["arrival_tick"] == arrival
    assert factory["status"] == ("complete" if complete else "reconciliation_required")
    assert not factory["pending"]
    assert set(factory["completed"]) == set(JOBS) | (
        {"delivery"} if complete else set()
    )
    aboard = sorted(JOBS[j] for j in JOBS.keys() - unpack.keys())
    active = {"truck": {"at": destination if arrival is not None else "dock"}}
    for item in JOBS.values():
        active[item] = {"inside": "truck"} if item in aboard else {"at": destination}
    assert ledger["active"] == active
    assert ledger["entities"] == {
        item: {
            "created": 0,
            "retired": None,
            "contents": aboard if item == "truck" else [],
        }
        for item in active
    }
    locks = sorted(f"entity/{item}" for item in ("truck", *aboard))
    assert factory["running"] == (
        {}
        if complete
        else {"delivery": {"resource": "truck", "until": None, "locks": locks}}
    )

    events: list[Record] = []

    def event(tick: int, op: str, at: str, **action: str) -> None:
        """Append in measurement order, breaking simultaneous gates by job ID."""
        events.append(
            {
                "operation": op,
                "tick": tick,
                "at": at,
                "expected_revision": len(events),
                "action": action,
            }
        )

    for tick, job in sorted((t, j) for j, t in dock.items()):
        event(
            tick,
            job,
            "infeed",
            kind="transfer",
            id=JOBS[job],
            carrier=job.replace("move", "shuttle"),
            to="dock",
            evidence=evidence + job,
        )
    for tick, job in sorted((t, j) for j, t in pack.items()):
        event(tick, "load/" + job, "dock", kind="pack", id=JOBS[job], container="truck")
    if arrival is not None:
        event(
            arrival,
            "haul",
            "dock",
            kind="transfer",
            id="truck",
            carrier="truck",
            to=destination,
            evidence=evidence + "haul",
        )
    for tick, job in sorted((t, j) for j, t in unpack.items()):
        event(
            tick,
            "unload/" + job,
            destination,
            kind="unpack",
            id=JOBS[job],
            container="truck",
        )
    assert ledger["history"]["events"] == events
    released = [r for r in factory["receipts"] if r["event"] == "completed"]
    assert [(r["job"], r["tick"], r["inventory_revision"]) for r in released] == [
        (e["operation"], e["tick"], i) for i, e in enumerate(events[: len(dock)], 1)
    ]


def verify_trip(
    report: Record,
    delivery: Record,
    trial: str,
    dock: Gates,
    pack: Gates,
    unpack: Gates,
) -> None:
    """Require a measured turn and a parked truck before crediting any unload."""
    truck = report["truck_dispatch"]
    feedback = report["feedback"]
    obs = feedback["observations"]
    end = report["factory"]["tick"]
    assert 0 < end and abs(end - feedback["time_s"] * 1000) < 1e-5
    assert truck["truck"] == "truck" and truck["dispatch_tick"] is None
    phases = ["dock", "loading", "retracting", "driving"]
    if trial == "locked":
        phases.append("braking")
    else:
        phases.append("unloading")
        if trial != "cancel":
            phases.append("returning")
    phases.append("delivered" if trial == "open" else "held")
    assert [e["phase"] for e in truck["events"]] == phases
    ticks = {e["phase"]: e["tick"] for e in truck["events"]}
    assert (
        ticks["dock"] == 0 and truck["phase"] == phases[-1] and ticks[phases[-1]] == end
    )
    assert list(ticks.values()) == sorted(ticks.values())
    assert all(
        t % 2 == 0 and 0 <= t <= end
        for t in [*ticks.values(), *dock.values(), *pack.values(), *unpack.values()]
    )
    assert max(dock.values()) == ticks["loading"] < ticks["retracting"]
    assert ticks["retracting"] + 180 <= min(pack.values())
    assert max(pack.values()) == ticks["driving"] < end
    assert truck["minimum_deck_n_in_transit"] >= 0.7 and truck["peak_wheel_rad_s"] > 0
    x, y = obs["body:truck:x_mm"], obs["body:truck:y_mm"]
    assert abs(x - 268 - truck["lateral_mm"]) < 1e-5
    assert abs(y - 540 - truck["travel_mm"]) < 1e-5
    assert obs["body:truck:linear_speed_m_s"] < 0.005
    assert truck["arrival_tick"] == ticks.get("unloading")
    arrival = truck["arrival"]
    if trial == "locked":
        assert arrival is None
        assert truck["peak_steer_deg"] < 1 and abs(x - delivery["target_x_mm"]) > 4
        return
    assert truck["peak_steer_deg"] >= 8 and truck["peak_yaw_deg"] >= 5
    assert 0 <= truck["max_track_error_mm"] <= 45
    assert all(
        abs(feedback["positions"][a]) <= 1 for a in delivery["steering"].values()
    )
    assert arrival["tick"] == truck["arrival_tick"] and arrival["dwell_ms"] >= 180
    assert 0 <= arrival["speed_mm_s"] < 5 and abs(arrival["steer_deg"]) <= 1
    assert abs(arrival["yaw_deg"]) <= 0.25
    for px, py in ((x, y), (arrival["x_mm"], arrival["y_mm"])):
        assert (
            abs(px - delivery["target_x_mm"]) <= 4
            and abs(py - delivery["target_y_mm"]) <= 10
        )
    yaw = degrees(atan2(obs["body:truck:rotation_3"], obs["body:truck:rotation_0"]))
    assert abs(yaw) <= 0.25
    assert ticks["driving"] + 180 <= ticks["unloading"]
    if trial == "cancel":
        assert ticks["unloading"] < end == CANCEL_MS
        for bay in delivery["bays"].values():
            assert 0 < feedback["positions"][bay["slide"]] < delivery["unload_mm"]
    else:
        assert ticks["unloading"] < ticks["returning"]
        assert ticks["returning"] + 180 <= min(unpack.values())


def verify(
    report: Record, trial: str, affected: int, config: Record | None = None
) -> None:
    """Audit service output or an equivalent browser snapshot for one fixture."""
    if config is None:
        with TemporaryDirectory() as tmp:
            line = generate(Path(tmp) / "line", trial, affected)
            config = json.loads((line / "configuration.json").read_bytes())
    spec = config["truck_dispatch"]
    delivery = spec["delivery"]
    assert report["status"] == (
        "completed"
        if trial == "open"
        else "cancelled"
        if trial == "cancel"
        else "faulted"
    )
    dock, pack = verify_loading(report)
    unpack = verify_unloading(report, delivery, trial, affected)
    verify_trip(report, delivery, trial, dock, pack, unpack)
    verify_ledger(
        report["factory"],
        spec["destination"],
        dock,
        pack,
        unpack,
        report["truck_dispatch"]["arrival_tick"],
    )


def reject_corruption(report: Record, config: Record) -> None:
    """Corrupt positive evidence and require an independent audit failure."""
    for label, corrupt in {
        "no steering": lambda t, f: t.update(peak_steer_deg=0),
        "no turn": lambda t, f: t.update(peak_yaw_deg=0),
        "early arrival": lambda t, f: t["arrival"].update(tick=100),
        "moving arrival": lambda t, f: t["arrival"].update(speed_mm_s=60),
        "lost path": lambda t, f: t.update(max_track_error_mm=100),
        "extended pusher": lambda t, f: t["unloads"]["move2"].update(slide_mm=75),
        "bad heading": lambda t, f: t["arrival"].update(yaw_deg=8),
        "no push": lambda t, f: t["unloads"]["move2"].update(peak_pusher_n=0),
        "wrong bed": lambda t, f: t["unloads"]["move9"].update(
            y_mm=t["unloads"]["move2"]["y_mm"]
        ),
        "unsupported": lambda t, f: t["unloads"]["move2"].update(receiver_n=0),
        "still pushing": lambda t, f: t["unloads"]["move9"].update(pusher_n=1),
        "short dwell": lambda t, f: t["unloads"]["move9"].update(dwell_ms=2),
        "still on deck": lambda t, f: t["unloads"]["move9"].update(deck_n=1),
        "false release": lambda t, f: f["unload_gates"].update(move1=0),
        "missing stock": lambda t, f: f["ledger"]["active"].pop("carton9"),
        "duplicate event": lambda t, f: f["ledger"]["history"]["events"].append(
            f["ledger"]["history"]["events"][-1]
        ),
        "premature dispatch": lambda t, f: f.update(dispatch_tick=f["arrival_tick"]),
    }.items():
        bad = deepcopy(report)
        corrupt(bad["truck_dispatch"], bad["factory"])
        try:
            verify(bad, "open", 1, config)
        except AssertionError:
            continue
        raise AssertionError(f"Accepted corrupt delivery report with {label}")


def reject_inputs(service: Path, src: Path) -> None:
    """Reject bad physical mappings despite matching file and task hashes."""
    for fault, message in (
        ("swapped-steering", b"delivery steering"),
        ("shared-bed", b"delivery bed"),
        ("wrong-face", b"delivery pusher"),
        ("shared-slide", b"delivery pusher"),
        ("missing-bay", b"delivery bay"),
        ("virtual", b"MANIFEST"),
    ):
        config, package, task = [
            json.loads((src / f"{name}.json").read_bytes())
            for name in ("configuration", "machine-package", "task")
        ]
        route = config["truck_dispatch"]["delivery"]
        bays = route["bays"]
        if fault == "swapped-steering":
            route["steering"].update(roll5="steer6", roll6="steer5")
        elif fault == "missing-bay":
            del bays["move9"]
        elif fault == "virtual":
            project = task["factory"]["project"]
            project["resources"]["outbound"] = 1
            project["jobs"].append(
                {
                    "id": "ship9",
                    "at": "dock",
                    "resource": "outbound",
                    "duration": 350,
                    "after": ["move9"],
                    "action": {
                        "kind": "dispatch",
                        "id": "carton9",
                        "destination": "receiving",
                        "reason": "shipment",
                    },
                }
            )
        else:
            key = fault.split("-")[1]
            bays["move9"][key] = bays["move2"][key]
        bad = src.parent / fault
        bad.mkdir(exist_ok=True)
        (bad / "model.xml").write_bytes((src / "model.xml").read_bytes())
        pin(bad, config, package, task)
        result = subprocess.run(
            [service, "execute", bad / "machine-package.json", bad / "task.json"],
            check=False,
            capture_output=True,
            timeout=60,
        )
        (bad / "stderr.txt").write_bytes(result.stderr)
        assert result.returncode != 0 and not result.stdout, fault
        assert message in result.stderr, result.stderr


def run(service: Path, out: Path) -> None:
    """Keep the exact native inputs and output for each delivery trial."""
    if not __debug__:
        raise RuntimeError("Verification requires Python assertions")
    for trial, affected in CASES:
        folder = out / f"{trial}-{affected}"
        src = generate(folder / "line", trial, affected)
        cmd = [
            str(service),
            "execute",
            str(src / "machine-package.json"),
            str(src / "task.json"),
        ]
        if trial == "cancel":
            cmd.extend(["--cancel-after-ms", str(CANCEL_MS)])
        result = subprocess.run(cmd, check=False, capture_output=True, timeout=240)
        (folder / "report.json").write_bytes(result.stdout)
        (folder / "stderr.txt").write_bytes(result.stderr)
        assert result.returncode == (0 if trial == "open" else 1), result.stderr
        report = json.loads(result.stdout)
        config, package, task = [
            json.loads((src / f"{name}.json").read_bytes())
            for name in ("configuration", "machine-package", "task")
        ]
        verify(report, trial, affected, config)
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
            reject_corruption(report, config)
            reject_inputs(service, src)
        truck = report["truck_dispatch"]
        print(
            folder.name,
            len(truck["loads"]),
            "loaded",
            len(truck["unloads"]),
            "unloaded",
            truck["phase"],
            flush=True,
        )


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
