"""Replay every native spacer-cell command in an independent MuJoCo world."""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import subprocess
from collections import Counter
from pathlib import Path
from typing import Any

import mujoco
import numpy as np

MODEL = Path(__file__).resolve().parents[1] / "fixtures/production/locator/forming.xml"
CASES = {
    "clean": "complete", "jam": "complete", "late-jam": "complete",
    "blocked": "feed_stalled", "stuck": "gate_stuck",
    "no-press": "inspection_failed", "no-stop": "location_failed", "restored": "complete",
}
Pair = tuple[str, str]


def require(condition: bool, message: str) -> None:
    """Fail the run even when Python assertions have been disabled."""
    if not condition:
        raise ValueError(message)


def expected(case: str) -> list[Pair]:
    """Specify the allowed stock history independently of the controller."""
    result = []
    for stock in ("A", "B"):
        path = ["reserved", "indexed"]
        if (stock == "A" and case in ("jam", "blocked", "stuck")) or (
            stock == "B" and case == "late-jam"
        ):
            path.append("stall")
            if case != "blocked":
                path.append("unloaded")
            if case in ("jam", "late-jam"):
                path.append("cleared")
        if case not in ("blocked", "stuck"):
            path.append("fed")
            if case != "no-stop":
                path.append("located")
            if CASES[case] == "complete":
                path.extend(["pressed", "inspected", "ejected"])
        result.extend((stock, event) for event in path)
        if CASES[case] != "complete":
            break
    return result


def loads(model: mujoco.MjModel, data: mujoco.MjData, names: list[str]) -> Counter[Pair]:
    """Sum normal loads across contact points for each geometry pair in both orders."""
    forces: Counter[Pair] = Counter()
    wrench = np.zeros(6)
    for i, contact in enumerate(data.contact):
        a, b = contact.geom
        mujoco.mj_contactForce(model, data, i, wrench)
        forces[names[a], names[b]] += wrench[0]
        forces[names[b], names[a]] += wrench[0]
    return forces


def verify(data: mujoco.MjData, stock: str, event: str, force: Counter[Pair],
           contacts: Counter[Pair]) -> None:
    """Check present loads and the intervening loaded contacts for this stock ID."""
    base, face = "base" + stock, "face" + stock
    x, y, _ = data.body(stock).xpos * 1000
    height = (data.site("top" + stock).xpos[2] - data.site("bottom" + stock).xpos[2]) * 1000
    plastic = data.plastic["AB".index(stock)] * 1000
    gate = data.joint("gate").qpos[0] * 1000
    on_die = force[base, "die"] > .1 and abs(y) < 2
    raw = abs(height - 16) < .1 and abs(plastic) < .01
    finished = abs(height - 12) < .2 and abs(plastic - 4) < .2
    check = {
        "reserved": raw and force[base, "magazine"] > .1 and x < -30 and y < -90,
        "indexed": raw and abs(x) < 2 and y < -90 and contacts["index", "baseB"] > 10
                   and (stock == "B" or contacts["baseA", "baseB"] > 10),
        "stall": raw and y < -50 and force[base, "gate"] > .5 and force[base, "ram"] > .5
                 and contacts[base, "gate"] >= 10,
        "unloaded": gate > 18 and y < -50 and force[base, "ram"] == 0,
        "cleared": gate < .1 and y < -50 and force[base, "gate"] == 0,
        "fed": raw and on_die and contacts[base, "ram"] > 10,
        "located": on_die and abs(x) < 2.2 and force[base, "stop"] > .1,
        "pressed": on_die and force[face, "punch"] > 3 and plastic > 3.8,
        "inspected": on_die and finished and force[face, "punch"] == 0
                     and .1 < force[face, "probe"] < .4,
        "ejected": finished and y > 80 and force[base, "outfeed"] > .1
                   and contacts[base, "ram"] > 10 and force[base, "ram"] == 0,
    }
    require(check[event], f"{data.time:.3f}s: unsupported {stock} {event}")


def replay(case: str, report: dict[str, Any], trace: list[Any]) -> None:
    """Drive only controls. Compare state at each tick and independently rescore receipts."""
    model = mujoco.MjModel.from_xml_path(str(MODEL))
    data = mujoco.MjData(model)
    names = [model.geom(i).name for i in range(model.ngeom)]
    events = report["events"]
    require(report["case"] == case and report["status"] == CASES[case], "Wrong control verdict")
    require(report["model_sha256"] == hashlib.sha256(MODEL.read_bytes()).hexdigest(), "Wrong model")
    order = MODEL.with_name("forming-order.json")
    require(report["order_sha256"] == hashlib.sha256(order.read_bytes()).hexdigest(), "Wrong order")
    completed = CASES[case] == "complete"
    require(report["finished"] == (["A", "B"] if completed else [])
            and report["reserved"] == (None if completed else "A"), "Wrong output or reservation")
    require(len(trace) == report["ticks"] > 0, "Incomplete trace")
    require([(e["stock"], e["event"]) for e in events] == expected(case), "Wrong material history")
    require(report["mujoco"] == mujoco.__version__, "Engine version mismatch")
    cursor = 0
    stop_retracted = False
    penetration = 0.
    contacts: Counter[Pair] = Counter()
    for tick, (mm, qpos, plastic) in enumerate(trace, 1):
        require(len(mm) == model.nu and len(qpos) == model.nq and len(plastic) == model.nplastic,
                "Wrong state dimensions")
        data.ctrl[:] = np.asarray(mm) * .001
        require(np.all((data.ctrl >= model.actuator_ctrlrange[:, 0] - 1e-12)
                       & (data.ctrl <= model.actuator_ctrlrange[:, 1] + 1e-12)),
                "Out-of-range command")
        mujoco.mj_step(model, data)
        mujoco.mj_forward(model, data)
        require(np.max(np.abs(data.qpos - qpos)) < 1e-10 and
                np.max(np.abs(data.plastic - plastic)) < 1e-10, f"{case}: divergence at {tick}")
        forces = loads(model, data, names)
        stop_retracted |= data.joint("stop").qpos[0] > .0099
        if data.ncon:
            penetration = max(penetration, -min(data.contact.dist) * 1000)
        contacts.update(pair for pair, load in forces.items() if load > .005)
        while cursor < len(events) and events[cursor]["tick"] == tick:
            event = events[cursor]
            verify(data, event["stock"], event["event"], forces, contacts)
            point = data.body(event["stock"]).xpos[:2] * 1000
            observed = event["observed"]
            require(np.allclose(point, [observed["x_mm"], observed["y_mm"]], rtol=0, atol=1e-7),
                    "Receipt does not match replayed stock position")
            cursor += 1
            contacts.clear()
    require(cursor == len(events) and not np.any(data.warning.number), "Missed event or solver fault")
    require(penetration <= .25 and abs(penetration - report["max_penetration_mm"]) < 1e-7,
            "Contact penetration mismatch")
    require(stop_retracted == (case in ("no-stop", "restored")), "Unmatched stop control")
    if not completed:
        require(not np.any(data.plastic) and forces["baseB", "magazine"] > .1,
                "Unexpected stock change in failed trial")
    if case == "stuck":
        require(data.joint("gate").qpos[0] > .018 and forces["baseA", "ram"] == 0,
                "Stuck gate was bypassed")
    if completed:
        for stock in "AB":
            base = "base" + stock
            height = (data.site("top" + stock).xpos[2] - data.site("bottom" + stock).xpos[2]) * 1000
            require(forces[base, "outfeed"] > .15 and forces[base, "ram"] == 0
                    and abs(height - 12) <= .15
                    and abs(report["final"][stock]["height_mm"] - height) < 1e-7,
                    "Lost or out-of-tolerance finished part")
    elif case == "no-press":
        require(forces["faceA", "probe"] > .1 and abs(data.plastic[0]) < 1e-6, "No raw gauge test")
    elif case == "no-stop":
        require(data.body("A").xpos[0] > .0022 and forces["baseA", "stop"] == 0,
                "Missing stop did not cause a physical failure")


def main() -> None:
    """Archive native measurements and command traces only after a successful replay."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("service", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    require(mujoco.__version__ == "4.1.0", "Expected MuJoCo 4.1.0")
    args.output.mkdir(parents=True, exist_ok=True)
    jam_prefix = []
    first_cycle = []
    for case in CASES:
        report = json.loads(subprocess.check_output([args.service, "spacer-cell", case, "--trace"]))
        trace = report.pop("trace")
        replay(case, report, trace)
        if case == "clean":
            first_cycle = trace[:next(e["tick"] for e in report["events"] if e["event"] == "ejected")]
        if case == "late-jam":
            require(trace[:len(first_cycle)] == first_cycle, "First cycle changed before late jam")
        # Jam, stuck drive and disabled recovery share the same physical stall.
        if case in ("jam", "blocked", "stuck"):
            end = next(e["tick"] for e in report["events"] if e["event"] == "stall")
            if case == "jam":
                jam_prefix = trace[:end]
            require(trace[:end] == jam_prefix, "Unmatched obstruction controls")
        raw = json.dumps(trace, separators=(",", ":"), allow_nan=False).encode()
        report["trace_sha256"] = hashlib.sha256(raw).hexdigest()
        (args.output / f"{case}.json.gz").write_bytes(gzip.compress(raw, compresslevel=1, mtime=0))
        (args.output / f"{case}.json").write_text(json.dumps(report, indent=2) + "\n")
        print(case, report["status"], report["ticks"], "ticks verified", flush=True)


if __name__ == "__main__":
    main()
