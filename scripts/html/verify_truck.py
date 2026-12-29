"""Verify dock transfer, physical loading and shipment on one MuJoCo clock."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from copy import deepcopy
from pathlib import Path
from typing import Any
from xml.etree import ElementTree as ET

from verify_physical import reject_weakened_gates
from verify_workcell import generate as generate_line

CASES = (
    [("open", 1)]
    + [
        (mode, lane)
        for lane in (2, 9)
        for mode in ("clear", "jam", "miss", "cancel", "snag")
    ]
    + [(mode, 1) for mode in ("spin", "stall", "slip")]
)


def add_truck(path: Path, trial: str, affected: int) -> None:
    """Extend the ten slides across a 4 mm gap to a wheel-driven flatbed."""
    model = ET.parse(path).getroot()
    world = model.find("worldbody")
    motors = model.find("actuator")
    assert world is not None and motors is not None
    model.set("model", "dock-to-road")
    for i in range(1, 11):
        model.find(f"worldbody/body/joint[@name='slide{i}']").set("range", "0 .26")
        motors.find(f"position[@name='drive{i}']").set("ctrlrange", "0 .26")
        gate = world.find(f"body[@name='barrier{i}']")
        # Move parked gates behind the shuttle, clear of the longer stroke.
        x, y, z = gate.attrib["pos"].split()
        if float(x) > 0.16:
            gate.set("pos", f"-.12 {y} {z}")
    if trial == "snag":
        ET.SubElement(
            world,
            "geom",
            name="snag",
            type="box",
            pos=f".154 {(affected - 1) * 0.12:.3f} .022",
            size=".005 .045 .022",
            rgba=".98 .32 .12 1",
        )
    ET.SubElement(
        world,
        "geom",
        name="road",
        type="plane",
        pos="0 0 -.117",
        size="4 4 .01",
        rgba=".13 .16 .18 1",
    )
    # A straight guide leaves travel and vertical compliance free. Only the
    # wheel hinges have drive actuators. All cartons retain their free joints.
    truck = ET.SubElement(world, "body", name="truck", pos=".268 .540 0")
    ET.SubElement(truck, "joint", name="travel", type="slide", axis="0 1 0")
    ET.SubElement(truck, "joint", name="heave", type="slide", axis="0 0 1")
    ET.SubElement(
        truck,
        "geom",
        name="deck",
        type="box",
        pos="0 0 -.006",
        size=".1 .60 .006",
        mass="2.8",
        rgba=".15 .24 .28 1",
        priority="1",
        friction="1 .005 .0001",
        solref=".01 1",
    )
    ET.SubElement(
        truck,
        "geom",
        name="cab",
        type="box",
        pos="0 .704 .042",
        size=".099 .098 .082",
        mass="1.6",
        rgba=".05 .64 .62 1",
    )
    for wheel in range(1, 7):
        x = -0.083 if wheel % 2 else 0.083
        y = (-0.485, -0.362, 0.689)[(wheel - 1) // 2]
        hub = ET.SubElement(truck, "body", name=f"hub{wheel}", pos=f"{x} {y} -.076")
        ET.SubElement(
            hub,
            "joint",
            name=f"roll{wheel}",
            type="hinge",
            axis="-1 0 0",
            armature=".00045",
        )
        # Removing tangential tire forces isolates traction from motor torque.
        ET.SubElement(
            hub,
            "geom",
            name=f"tire{wheel}",
            type="cylinder",
            size=".041 .013",
            **({"condim": "1"} if trial == "spin" else {}),
            zaxis="1 0 0",
            mass=".15",
            priority="2",
            solref=".006 1",
            solimp=".98 .999 .001",
            friction="1.1 .005 .0001",
            rgba=".055 .069 .086 1",
        )
        ET.SubElement(
            motors,
            "velocity",
            name=f"wheel{wheel}",
            joint=f"roll{wheel}",
            kv=".055",
            ctrlrange="-22 22",
            forcerange="-1e-9 1e-9" if trial == "stall" else "-.092 .092",
            gear="1",
        )
    if trial == "slip":
        contacts = ET.SubElement(model, "contact")
        for i in range(1, 11):
            ET.SubElement(
                contacts,
                "pair",
                geom1="deck",
                geom2=f"box{i}",
                friction=".15 .15 .005 .0001 .0001",
                solref=".1 1",
                solimp=".3 .3 .001",
            )
    path.write_bytes(ET.tostring(model))


def generate(folder: Path, trial: str, affected: int) -> Path:
    """Pin one paired input. Only the physical fixture and cancellation vary."""
    if trial not in {case for case, _ in CASES} or not 1 <= affected <= 10:
        raise ValueError("Unknown truck intervention or lane")
    folder.mkdir(parents=True, exist_ok=True)
    modes = ["open"] * 10
    if trial in ("clear", "jam", "miss", "cancel"):
        modes[affected - 1] = "clear" if trial == "cancel" else trial
    generate_line(folder, modes, paired=True)
    model = folder / "model.xml"
    add_truck(model, trial, affected)
    config = json.loads((folder / "configuration.json").read_bytes())
    package = json.loads((folder / "machine-package.json").read_bytes())
    task = json.loads((folder / "task.json").read_bytes())
    project = task["factory"]["project"]
    project["jobs"] = [j for j in project["jobs"] if j["action"]["kind"] == "transfer"]
    del project["resources"]["outbound"]
    project["initial"].append(
        {
            "at": "dock",
            "source": "fleet01",
            "entity": {
                "id": "truck",
                "components": [{"material": "vehicle", "unit": "piece", "quantity": 1}],
            },
        }
    )
    axes = config["definition"]["axes"]
    for axis in axes:
        if axis["axis_id"].startswith("slide"):
            axis.update(maximum=260, max_rate=160)
    wheels = [f"roll{i}" for i in range(1, 7)]
    for i, wheel in enumerate(wheels, 1):
        axes.append(
            {
                "axis_id": wheel,
                "label": f"Wheel {i}",
                "unit": "rad/s",
                "neutral": 0,
                "minimum": -22,
                "maximum": 22,
                "max_rate": 40,
            }
        )
        config["bindings"][wheel] = {
            "joint": wheel,
            "actuator": f"wheel{i}",
            "control": "velocity",
        }
    config["truck_dispatch"] = {
        "truck": "truck",
        "deck": "deck",
        "road": "road",
        "destination": "outbound",
        "wheels": wheels,
        "tires": [f"tire{i}" for i in range(1, 7)],
        "wheel_radius_mm": 41,
        "rear_mm": 600,
        "deck_half_width_mm": 100,
        "exit_y_mm": 1400,
        "travel_mm": 1650,
        "dock_mm": 100,
        "stroke_mm": 245,
        "speed_mm_s": 650,
        "acceleration_mm_s2": 850,
        "lanes": {
            f"move{i}": {
                "slide": f"slide{i}",
                "pusher": f"pusher{i}",
                "barrier_geom": f"stop{i}",
                "slot_y_mm": 120 * (i - 1) - 540,
            }
            for i in range(1, 11)
        },
    }
    return pin(folder, config, package, task)


def canonical(data: Any) -> bytes:
    """Use the same compact, sorted representation as serde_json for these fixtures."""
    return json.dumps(
        data, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    ).encode()


def pin(
    folder: Path, config: dict[str, Any], package: dict[str, Any], task: dict[str, Any]
) -> Path:
    """Hash the model, canonical configuration and both references to it."""
    config["artifacts"][0]["sha256"] = hashlib.sha256(
        (folder / "model.xml").read_bytes()
    ).hexdigest()
    data = canonical(config)
    (folder / "configuration.json").write_bytes(data)
    package["definition"] = config["definition"]
    task["configuration_sha256"] = package["adapter"]["configuration_sha256"] = (
        hashlib.sha256(data).hexdigest()
    )
    for name, values in (("machine-package", package), ("task", task)):
        (folder / f"{name}.json").write_text(json.dumps(values, indent=2))
    return folder


def verify_ledger(
    report: dict[str, Any], dock: dict[str, int], load: dict[str, int], sent: bool
) -> None:
    """Rebuild the expected event stream, placements and locks from physical receipts."""
    factory = report["factory"]
    ledger = factory["ledger"]
    pin = f"mujoco/{factory['run_sha256']}/"
    jobs = {f"move{i}": f"carton{i}" for i in range(1, 11)}
    assert factory["gates"] == {j: dock.get(j) for j in jobs}
    assert factory["load_gates"] == {j: load.get(j) for j in jobs}
    assert factory["status"] == ("complete" if sent else "reconciliation_required")
    assert set(factory["completed"]) == set(dock) | ({"dispatch"} if sent else set())
    assert not factory["pending"]
    active = {"truck": {"at": "dock"}}
    for job, item in jobs.items():
        active[item] = (
            {"inside": "truck"}
            if job in load
            else {"at": "dock" if job in dock else "infeed"}
        )
    assert ledger["active"] == ({} if sent else active)
    contents = sorted(jobs[j] for j in load)
    assert ledger["entities"] == {
        item: {
            "created": 0,
            "contents": contents if item == "truck" else [],
            "retired": 22 if sent else None,
        }
        for item in active
    }
    if sent:
        assert not factory["running"]
    else:
        running = factory["running"]
        assert set(running) == {"dispatch"} | (jobs.keys() - dock.keys())
        assert running["dispatch"]["locks"] == sorted(
            ["entity/truck", *(f"entity/{jobs[j]}" for j in dock)]
        )
        for job in jobs.keys() - dock.keys():
            assert running[job]["locks"] == [f"entity/{jobs[job]}"]

    events: list[dict[str, Any]] = []

    def event(tick: int, op: str, at: str, **action: str) -> None:
        """Use scheduler tie-breaking for simultaneous measurements."""
        events.append(
            {
                "tick": tick,
                "operation": op,
                "at": at,
                "expected_revision": len(events),
                "action": action,
            }
        )

    for job in sorted(dock, key=lambda j: (dock[j], j)):
        event(
            dock[job],
            job,
            "infeed",
            kind="transfer",
            id=jobs[job],
            carrier=job.replace("move", "shuttle"),
            to="dock",
            evidence=pin + job,
        )
    for job in sorted(load, key=lambda j: (load[j], j)):
        event(
            load[job],
            f"load/{job}",
            "dock",
            kind="pack",
            id=jobs[job],
            container="truck",
        )
    if sent:
        event(
            factory["tick"],
            "haul",
            "dock",
            kind="transfer",
            id="truck",
            carrier="truck",
            to="exit",
            evidence=pin + "haul",
        )
        event(
            factory["tick"],
            "dispatch",
            "exit",
            kind="dispatch",
            id="truck",
            reason="shipment",
            destination="outbound",
        )
    assert ledger["history"]["events"] == events
    released = [r for r in factory["receipts"] if r["event"] == "completed"]
    assert [(r["job"], r["tick"], r["inventory_revision"]) for r in released] == [
        (e["operation"], e["tick"], i) for i, e in enumerate(events[: len(dock)], 1)
    ]


def verify_receipts(
    report: dict[str, Any], trial: str, affected: int
) -> tuple[dict[str, int], dict[str, int]]:
    """Recover both gate clocks independently of scheduler and inventory records."""
    truck = report["truck_dispatch"]
    obs = report["feedback"]["observations"]
    lanes = set(range(1, 11))
    docked = lanes - ({affected} if trial in ("jam", "miss", "cancel") else set())
    loaded = (
        (lanes - {affected} if trial == "snag" else lanes) if docked == lanes else set()
    )
    receipts = {r["job"]: r for r in report["receipts"]}
    assert len(receipts) == len(report["receipts"])
    assert set(receipts) == {f"move{i}" for i in docked}
    assert set(truck["loads"]) == {f"move{i}" for i in loaded}
    dock, load = {}, {}
    for i in lanes:
        job, item = f"move{i}", f"body:carton{i}:"
        lane = report["machines"][job]
        y = (i - 1) * 120
        if i == affected and trial in ("clear", "jam"):
            recovery = lane["recovery"]
            assert recovery["decision"] == "clear" and recovery["force_n"] > 0
            assert recovery["obstacle"] == f"barrier{i}"
            assert recovery["outcome"] == (
                "verified" if trial == "clear" else "escalated"
            )
        if i not in docked:
            assert lane["status"] == report["status"]
            assert abs(obs[item + "x_mm"] - (28 if trial == "miss" else 65)) < 1
            if trial == "cancel":
                assert report["factory"]["tick"] == 2400
            if trial == "miss":
                assert lane["recovery"]["reason"] == "payload_unconfirmed"
            continue
        r = receipts[job]
        dock[job] = round(r["time_s"] * 1000)
        assert abs(dock[job] - r["time_s"] * 1000) < 1e-5
        assert r["status"] == lane["status"] == "completed" and r["action_id"] == job
        assert r["time_s"] == lane["time_s"] and r["dwell_s"] >= 0.179999
        before = r["observations"]
        bed, face, deck = (
            f'contact:["bed{i}","box{i}"]',
            f'contact:["box{i}","face{i}"]',
            f'contact:["box{i}","deck"]',
        )
        assert before["contact_pairs_complete"] == 1
        assert before[bed] >= 0.7 and before.get(face, 0) == before.get(deck, 0) == 0
        assert (
            120 <= before[item + "x_mm"] <= 126 and abs(before[item + "y_mm"] - y) <= 3
        )
        assert (
            before[item + "travel_mm"] >= 90
            and before[item + "linear_speed_m_s"] <= 0.005
        )
        if i not in loaded:
            if trial == "snag":
                assert abs(obs[item + "x_mm"] - 134) < 1
            else:
                assert 120 <= obs[item + "x_mm"] <= 126
            continue
        record = truck["loads"][job]
        load[job] = record["tick"]
        assert record["dwell_ms"] >= 180 and record["peak_pusher_n"] > 0
        assert record["barrier_n"] == 0 and record["pusher_x_mm"] < 160
        assert abs(record["slide_mm"] - 100) <= 0.5
        assert 0 <= record["speed_m_s"] <= 0.005 and 0 <= record["spin_rad_s"] <= 0.1
        assert record["deck_n"] >= 0.7 and record["dock_n"] == record["pusher_n"] == 0
        assert abs(record["x_mm"] - 268) <= 8 and abs(record["y_mm"] - y) <= 6
        assert 13 <= record["z_mm"] <= 17
        if report["status"] == "completed":
            assert obs[deck] >= 0.7 and obs.get(face, 0) == obs.get(bed, 0) == 0
            assert abs(obs[item + "x_mm"] - 268) <= 8
            assert abs(obs[item + "y_mm"] - y - truck["travel_mm"]) <= 6
            assert 13 <= obs[item + "z_mm"] - obs["body:truck:z_mm"] <= 17
            assert (
                obs[item + "linear_speed_m_s"] <= 0.005
                and obs[item + "angular_speed_rad_s"] <= 0.1
            )
    return dock, load


def verify(report: dict[str, Any], trial: str, affected: int) -> None:
    """Require physical evidence at the dock, on the deck and at the exit."""
    sent = trial in ("open", "clear")
    status = "completed" if sent else "cancelled" if trial == "cancel" else "faulted"
    assert report["status"] == status
    truck = report["truck_dispatch"]
    feedback = report["feedback"]
    obs = feedback["observations"]
    assert obs["contact_pairs_complete"] == 1 and truck["truck"] == "truck"
    end = report["factory"]["tick"]
    assert 0 < end < 23000 and abs(end - feedback["time_s"] * 1000) < 1e-5
    assert (
        report["factory"]["dispatch_tick"]
        == truck["dispatch_tick"]
        == (end if sent else None)
    )

    dock, load = verify_receipts(report, trial, affected)
    verify_ledger(report, dock, load, sent)

    phases = ["dock"]
    if len(dock) == 10:
        phases.extend(["loading", "retracting"])
    if len(load) == 10:
        phases.append("driving")
        if not sent:
            phases.append("braking")
    phases.append("dispatched" if sent else "held")
    assert truck["phase"] == phases[-1]
    assert [e["phase"] for e in truck["events"]] == phases
    ticks = {e["phase"]: e["tick"] for e in truck["events"]}
    assert ticks["dock"] == 0 and ticks[phases[-1]] == end
    assert list(ticks.values()) == sorted(ticks.values())
    assert all(t % 2 == 0 for t in ticks.values())
    assert all(0 < t <= end and t % 2 == 0 for t in [*dock.values(), *load.values()])
    if load:
        assert max(dock.values()) == ticks["loading"] < ticks["retracting"]
        assert ticks["retracting"] + 180 <= min(load.values())
    if len(load) == 10:
        assert max(load.values()) == ticks["driving"] < end
        assert truck["minimum_deck_n_in_transit"] >= 0.7
    else:
        assert truck["minimum_deck_n_in_transit"] is None
    travel, wheel = truck["travel_mm"], truck["peak_wheel_rad_s"]
    assert abs(travel + 540 - obs["body:truck:y_mm"]) < 1e-5
    assert abs(truck["rear_y_mm"] + 600 - obs["body:truck:y_mm"]) < 1e-5
    assert obs["body:truck:linear_speed_m_s"] < 0.005
    if sent:
        assert travel >= 1600 and truck["rear_y_mm"] > 1400
        assert truck["max_drift_mm"] <= 6 and 600 <= truck["peak_speed_mm_s"] <= 680
        assert 14 < wheel < 22
        assert sum(obs.get(f'contact:["road","tire{i}"]', 0) for i in range(1, 7)) > 1
    elif trial == "slip":
        assert truck["max_drift_mm"] > 6 and 1 < travel < 1600
    else:
        assert abs(travel) < 1 and truck["peak_speed_mm_s"] < 1
        assert wheel > 10 if trial == "spin" else abs(wheel) < 0.01


def reject_corruption(report: dict[str, Any]) -> None:
    """Prove that matching outcomes alone cannot pass the physical audit."""
    for label, corrupt in {
        "no push": lambda r: r["truck_dispatch"]["loads"]["move9"].update(
            peak_pusher_n=0
        ),
        "short dwell": lambda r: r["truck_dispatch"]["loads"]["move1"].update(
            dwell_ms=2
        ),
        "wrong slot": lambda r: r["truck_dispatch"]["loads"]["move9"].update(y_mm=120),
        "unsupported": lambda r: r["truck_dispatch"]["loads"]["move2"].update(deck_n=0),
        "still pushing": lambda r: r["truck_dispatch"]["loads"]["move4"].update(
            pusher_n=1
        ),
        "early dispatch": lambda r: r["truck_dispatch"].update(dispatch_tick=0),
        "no wheels": lambda r: r["truck_dispatch"].update(peak_wheel_rad_s=0),
        "lost cargo": lambda r: r["factory"]["ledger"]["entities"]["truck"][
            "contents"
        ].pop(),
        "stale": lambda r: r["factory"]["ledger"]["history"]["events"][0].update(
            tick=0
        ),
        "exit": lambda r: r["feedback"]["observations"].update(
            {"body:truck:y_mm": 1500}
        ),
        "no contact": lambda r: r["feedback"]["observations"].update(
            {'contact:["box9","deck"]': 0}
        ),
    }.items():
        bad = deepcopy(report)
        corrupt(bad)
        try:
            verify(bad, "open", 1)
        except AssertionError:
            continue
        raise AssertionError(f"Accepted corrupt report with {label}")


def reject_invalid_binding(service: Path, src: Path) -> None:
    """Re-pin bad inputs so a stale digest cannot mask missing admission checks."""
    for fault, message in (
        ("swapped-tires", b"driven tire"),
        ("wrong-pusher", b"matching pusher"),
        ("wrong-payload", b"free payload"),
        ("wrong-driver", b"matching pusher"),
        ("virtual", b"MANIFEST"),
    ):
        config = json.loads((src / "configuration.json").read_bytes())
        package = json.loads((src / "machine-package.json").read_bytes())
        task = json.loads((src / "task.json").read_bytes())
        truck = config["truck_dispatch"]
        contract = config["transfer_contacts"]["move9"]
        if fault == "swapped-tires":
            truck["tires"][-2:] = ["tire6", "tire5"]
        elif fault == "wrong-pusher":
            truck["lanes"]["move9"]["pusher"] = "pusher2"
        elif fault == "wrong-payload":
            contract["payload"] = "carton2"
        elif fault == "wrong-driver":
            contract["driver_geom"] = "face2"
        else:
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
                        "destination": "truck",
                        "reason": "shipment",
                    },
                }
            )
        bad = src.parent / fault
        bad.mkdir(exist_ok=True)
        (bad / "model.xml").write_bytes((src / "model.xml").read_bytes())
        pin(bad, config, package, task)
        result = subprocess.run(
            [service, "execute", bad / "machine-package.json", bad / "task.json"],
            check=False,
            capture_output=True,
            timeout=30,
        )
        (bad / "stderr.txt").write_bytes(result.stderr)
        assert result.returncode != 0 and not result.stdout, fault
        assert message in result.stderr, result.stderr


def run(service: Path, out: Path) -> None:
    """Keep every native input and raw report, including the first failed trial."""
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
            cmd.extend(["--cancel-after-ms", "2400"])
        result = subprocess.run(cmd, check=False, capture_output=True, timeout=120)
        (folder / "report.json").write_bytes(result.stdout)
        (folder / "stderr.txt").write_bytes(result.stderr)
        assert result.returncode == (0 if trial in ("open", "clear") else 1), (
            result.stderr
        )
        report = json.loads(result.stdout)
        verify(report, trial, affected)
        task = json.loads((src / "task.json").read_bytes())
        package = json.loads((src / "machine-package.json").read_bytes())
        digest = hashlib.sha256(canonical([task, package])).hexdigest()
        assert report["factory"]["run_sha256"] == digest
        assert (
            report["factory"]["ledger"]["history"]["initial"]
            == task["factory"]["project"]["initial"]
        )
        if trial == "open":
            reject_corruption(report)
            reject_weakened_gates(service, src)
            reject_invalid_binding(service, src)
        truck = report["truck_dispatch"]
        print(
            folder.name,
            len(report["receipts"]),
            "docked",
            len(truck["loads"]),
            "loaded",
            truck["phase"],
            flush=True,
        )


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
