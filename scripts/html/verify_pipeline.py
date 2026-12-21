"""Build and verify a replenishing two-slot transfer line using the installed service."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from copy import deepcopy
from pathlib import Path
from typing import Any
from xml.etree import ElementTree as ET

SOURCE = Path(__file__).resolve().parents[2] / "fixtures/feedback-transfer"


def generate(
    folder: Path, count: int, jam: int | None = None, *, independent: bool = False
) -> None:
    """Index two feed combs past stocked rows. A receiver pushes each free load sideways."""
    if not 2 <= count <= 8:
        raise ValueError("Expected two to eight cartons")
    folder.mkdir(parents=True, exist_ok=True)
    package = json.loads((SOURCE / "machine-package.json").read_bytes())
    config = json.loads((SOURCE / "configuration.json").read_bytes())
    task = json.loads((SOURCE / "task.json").read_bytes())
    action = package["actions"][0]
    axis = config["definition"]["axes"][0]
    config.update(bindings={}, definition={"machine_id": "line", "axes": []})
    package.update(actions=[], definition=config["definition"])
    project = {
        "version": 1,
        "name": "Indexed transfer",
        "resources": {},
        "initial": [],
        "jobs": [],
    }
    task.update(machine_id="line", actions=[])
    model = ET.Element("mujoco", model="indexed")
    ET.SubElement(model, "option", timestep="0.002")
    world = ET.SubElement(model, "worldbody")
    deck = ET.SubElement(world, "body", name="deck")
    motors = ET.SubElement(model, "actuator")

    def drive(name: str, direction: str, position: str) -> ET.Element:
        """Define a bounded servo with one exclusive scheduler resource."""
        body = ET.SubElement(world, "body", name=name, pos=position)
        ET.SubElement(body, "inertial", pos="0 0 0", mass=".5", diaginertia=".1 .1 .1")
        ET.SubElement(
            body, "joint", name=name, type="slide", axis=direction, range="0 .45"
        )
        ET.SubElement(
            motors,
            "position",
            name=name,
            joint=name,
            kp="1600",
            kv="12",
            forcelimited="true",
            forcerange="-8 1.5",
            ctrllimited="true",
            ctrlrange="0 .45",
        )
        config["definition"]["axes"].append(
            dict(axis, axis_id=name, label=name, maximum=450)
        )
        config["bindings"][name] = {
            "joint": name,
            "actuator": name,
            "control": "position",
        }
        project["resources"][name] = 1
        return body

    def transfer(
        job: str,
        carrier: str,
        item: str,
        start: str,
        end: str,
        after: list[str],
        target: int,
        x: int,
        y: int,
    ) -> None:
        """Reuse the transfer contract with a destination window for this station."""
        spec = deepcopy(action)
        spec.update(
            action_id=job, parameter_axes={"position": carrier}, rates={carrier: 65}
        )
        spec["parameters"]["position"]["maximum"] = 450
        for condition in spec["completion"]["conditions"]:
            key = condition["observation"].replace("carton", item)
            condition["observation"] = key
            if key.endswith(":x_mm"):
                condition["value"] += x - 123
            if key.endswith(":y_mm"):
                condition["value"] += y
        package["actions"].append(spec)
        task["actions"].append({"action_id": job, "parameters": {"position": target}})
        project["jobs"].append(
            {
                "id": job,
                "resource": carrier,
                "at": start,
                "after": after,
                "duration": 0,
                "action": {
                    "kind": "transfer",
                    "id": item,
                    "carrier": carrier,
                    "to": end,
                    "evidence": "mujoco",
                },
            }
        )

    width = count if independent else 2
    feeders = [drive(f"feed{i}", "1 0 0", "0 0 .014") for i in range(width)]
    for i in range(count):
        y = i * 200
        step = i // width
        item = f"carton{i}"
        ET.SubElement(
            deck,
            "geom",
            name=f"bed{i}",
            type="box",
            pos=f".08 {(y + 45) / 1000} -.005",
            size=".15 .095 .005",
        )
        ET.SubElement(
            feeders[i % width],
            "geom",
            name=f"finger{i}",
            type="box",
            pos=f"{-step / 10} {y / 1000} 0",
            size=".008 .014 .012",
        )
        receiver = drive(f"take{i}", "0 1 0", f".1233 {(y - 28) / 1000} .014")
        ET.SubElement(
            receiver, "geom", name=f"face{i}", type="box", size=".014 .008 .012"
        )
        load = ET.SubElement(world, "body", name=item, pos=f".028 {y / 1000} .015")
        ET.SubElement(load, "freejoint")
        ET.SubElement(
            load, "geom", name=f"box{i}", type="box", size=".015 .015 .015", mass=".08"
        )
        if i == jam:
            ET.SubElement(
                world,
                "geom",
                name="stop",
                type="box",
                pos=f".123 {(y + 60) / 1000} .02",
                size=".04 .005 .02",
            )
        project["initial"].append(
            {
                "at": "stock",
                "source": f"lot{i}",
                "entity": {
                    "id": item,
                    "components": [
                        {"material": "carton", "unit": "piece", "quantity": 1}
                    ],
                },
            }
        )
        # One waiting load is allowed behind the active receiver. Reuse each
        # comb only once the corresponding previous receiver cleared its slot.
        deps = [f"load{i - 1}"] if i else []
        if i >= 2:
            deps.append(f"unload{i - 2}")
        transfer(
            f"load{i}",
            f"feed{i % width}",
            item,
            "stock",
            f"slot{i % 2}",
            deps,
            (step + 1) * 100,
            123,
            y,
        )
        deps = [f"load{i}"] + ([f"unload{i - 1}"] if i else [])
        transfer(
            f"unload{i}",
            f"take{i}",
            item,
            f"slot{i % 2}",
            "outfeed",
            deps,
            100,
            123,
            y + 95,
        )
    ids = [job["id"] for job in project["jobs"]]
    task["factory"] = {
        "job": ids[0],
        "project": project,
        "pipeline": {"following": ids[1:], "support": "deck", "minimum_support_n": 0.7},
    }
    xml = ET.tostring(model)
    (folder / "model.xml").write_bytes(xml)
    config["artifacts"][0]["sha256"] = hashlib.sha256(xml).hexdigest()
    data = json.dumps(config, sort_keys=True, separators=(",", ":")).encode()
    (folder / "configuration.json").write_bytes(data)
    task["configuration_sha256"] = package["adapter"]["configuration_sha256"] = (
        hashlib.sha256(data).hexdigest()
    )
    for name, value in (("task", task), ("machine-package", package)):
        (folder / f"{name}.json").write_text(json.dumps(value, indent=2))


def verify(report: dict[str, Any], count: int, jam: int | None) -> None:
    """Check physical continuity, ledger identity, concurrency and upstream backpressure."""
    factory = report["factory"]
    assert report["status"] == ("completed" if jam is None else "faulted")
    assert factory["status"] == (
        "complete" if jam is None else "reconciliation_required"
    )
    receipts = {r["job"]: r for r in report["receipts"]}
    events = factory["ledger"]["history"]["events"]
    transfers = {e["operation"]: e for e in events}
    assert len(events) == len(transfers) == len(receipts) == len(report["receipts"])
    assert transfers.keys() == receipts.keys()
    active = factory["ledger"]["active"]
    assert set(active) == {f"carton{i}" for i in range(count)}
    obs = report["feedback"]["observations"]
    for job, r in receipts.items():
        leg = r["leg"]
        assert leg["peak_contact_n"] > 0 and leg["displacement_mm"] >= 90
        assert leg["support_n"] >= 0.7 and r["dwell_s"] >= 0.179999
        event = transfers[job]
        assert abs(event["tick"] - r["time_s"] * 1000) < 1e-5
        assert event["action"]["evidence"] == f"mujoco/{factory['run_sha256']}/{job}"
        pair = sorted([event["action"]["id"], event["action"]["carrier"]])
        key = "body_contact:" + json.dumps(pair, separators=(",", ":"))
        assert r["observations"]["body_contact_pairs_complete"] == 1
        assert r["observations"].get(key, 0) == 0
    for i in range(count):
        load, take, item = f"load{i}", f"unload{i}", f"carton{i}"
        slot = f"slot{i % 2}"
        x, y = obs[f"body:{item}:x_mm"], obs[f"body:{item}:y_mm"] - 200 * i
        if jam is not None and i > jam + 1:
            assert active[item] == {"at": "stock"} and abs(x - 28) < 1
            assert load in factory["pending"] and take in factory["pending"]
            continue
        assert (
            transfers[load]["at"] == "stock" and transfers[load]["action"]["id"] == item
        )
        assert transfers[load]["action"]["to"] == slot
        if i:
            prior = receipts.get(f"unload{i - 1}", None)
            if prior:
                assert receipts[load]["leg"]["start_s"] < prior["time_s"]
                assert prior["leg"]["start_s"] < receipts[load]["time_s"]
        if i >= 2:
            assert (
                receipts[load]["leg"]["start_s"] >= receipts[f"unload{i - 2}"]["time_s"]
            )
        assert 120 <= x <= 126
        if jam is not None and i >= jam:
            assert active[item] == {"at": slot} and factory["gates"][take] is None
            if i == jam:
                assert factory["running"][take]["locks"] == [f"entity/{item}"]
                assert 38 < y < 42 and obs[f'contact:["box{i}","stop"]'] > 0
            else:
                assert take in factory["pending"] and abs(y) < 1
            continue
        receiver = receipts[take]["leg"]
        assert receiver["start_s"] >= receipts[load]["time_s"]
        for axis, start in zip("xyz", receiver["origin_mm"], strict=True):
            assert (
                abs(start - receipts[load]["observations"][f"body:{item}:{axis}_mm"])
                < 0.5
            )
        assert transfers[take]["at"] == slot and transfers[take]["action"]["id"] == item
        assert transfers[take]["action"]["to"] == "outfeed"
        assert active[item] == {"at": "outfeed"} and 92 <= y <= 98
    assert len(receipts) == (2 * count if jam is None else 2 * jam + 2)


def run(service: Path, out: Path) -> None:
    """Retain reproducible inputs, reports and diagnostics from the installed binary."""
    if not __debug__:
        raise RuntimeError("Verification requires assertions")
    for count, jam in ((5, None), (5, 1), (5, 2), (8, None)):
        folder = out / f"stock-{count}-jam-{jam}"
        generate(folder, count, jam)
        cmd = [
            str(service),
            "execute",
            str(folder / "machine-package.json"),
            str(folder / "task.json"),
        ]
        result = subprocess.run(cmd, capture_output=True, timeout=120, check=False)
        (folder / "report.json").write_bytes(result.stdout)
        (folder / "stderr.txt").write_bytes(result.stderr)
        assert result.returncode == (0 if jam is None else 1), result.stderr
        report = json.loads(result.stdout)
        verify(report, count, jam)
        print(
            folder.name,
            len(report["receipts"]),
            "measured transfers",
            report["feedback"]["time_s"],
            flush=True,
        )


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
