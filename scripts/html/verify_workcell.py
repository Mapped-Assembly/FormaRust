"""Exercise concurrent physical transfers on one MuJoCo clock."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any
from xml.etree import ElementTree as ET

from verify_transfer import SOURCE, scenario


def generate(folder: Path, modes: list[str], *, paired: bool = False) -> Path:
    """Assemble independently named shuttles into one model and one inventory."""
    folder.mkdir(exist_ok=True)
    package = json.loads((SOURCE / "machine-package.json").read_bytes())
    config = json.loads((SOURCE / "configuration.json").read_bytes())
    task = json.loads((SOURCE / "task.json").read_bytes())
    project = task["factory"]["project"]
    project.update(name=folder.name, resources={"outbound": 1}, initial=[], jobs=[])
    config.update(bindings={}, transfer_clearances=[])
    if paired:
        config["transfer_contacts"] = {}
    config["definition"].update(machine_id="line", axes=[])
    package.update(definition=config["definition"], actions=[])
    task.update(machine_id="line", actions=[])
    task["factory"].update(
        job="move1", parallel=[f"move{i}" for i in range(2, len(modes) + 1)]
    )
    model = ET.Element("mujoco", model="line")
    ET.SubElement(model, "option", timestep="0.002")
    world = ET.SubElement(model, "worldbody")
    motors = ET.SubElement(model, "actuator")
    for i, mode in enumerate(modes, 1):
        with TemporaryDirectory() as tmp:
            src = scenario(
                Path(tmp) / "lane",
                gate=paired or mode != "open",
                stuck=mode == "jam",
                raised=mode == "miss",
            )
            local = json.loads((src / "configuration.json").read_bytes())
            action = json.loads((src / "machine-package.json").read_bytes())["actions"][
                0
            ]
            tree = ET.parse(src / "model.xml")
        if paired:
            # Limit thrust while retaining braking authority. The free carton
            # coasts away from the face and settles on the bed.
            tree.find("actuator/position[@name='drive']").attrib.update(
                kv="12", forcerange="-8 1.5"
            )
        if paired and mode in ("open", "miss"):
            # Keep the same actuator and clearance policy, outside the stroke.
            tree.find("worldbody/body[@name='barrier']").set("pos", ".20 0 .021")
        offset = (i - 1) * 120
        job, resource, item = f"move{i}", f"shuttle{i}", f"carton{i}"
        for node in tree.iter():
            for attr in ("name", "joint"):
                if attr in node.attrib:
                    node.attrib[attr] += str(i)
        for node in tree.findall("worldbody/*"):
            pos = node.attrib["pos"].split()
            pos[1] = str(offset / 1000)
            node.set("pos", " ".join(pos))
            world.append(node)
        motors.extend(tree.findall("actuator/*"))
        for axis in local["definition"]["axes"]:
            key = axis["axis_id"]
            axis.update(axis_id=key + str(i), label=f"{i} · " + axis["label"])
            config["definition"]["axes"].append(axis)
            binding = local["bindings"][key]
            for attr in ("joint", "actuator"):
                binding[attr] += str(i)
            config["bindings"][axis["axis_id"]] = binding
        for option in local.get("transfer_clearances", []):
            if paired and option["target"] != 50:
                continue
            option.update(job=job, axis=f"lift{i}", obstacle=f"barrier{i}")
            config["transfer_clearances"].append(option)
        action.update(
            action_id=job,
            parameter_axes={"position": f"slide{i}"},
            rates={f"slide{i}": 65},
        )
        for condition in action["completion"]["conditions"]:
            key = condition["observation"].replace("carton", item)
            condition["observation"] = key
            if key.endswith(":y_mm"):
                condition["value"] += offset
        if paired:
            # Bind the required measurements to the same pin as the MuJoCo model.
            config["transfer_contacts"][job] = {
                "payload": item,
                "payload_geom": f"box{i}",
                "support_geom": f"bed{i}",
                "driver_geom": f"face{i}",
                "minimum_support_n": 0.7,
                "minimum_dwell_s": 0.18,
            }
            action["completion"]["conditions"].append(
                {"observation": "contact_pairs_complete", "operator": "eq", "value": 1}
            )
            action["completion"]["conditions"].append(
                {
                    "observation": f'contact:["box{i}","face{i}"]',
                    "operator": "eq",
                    "value": 0,
                }
            )
            action["completion"]["conditions"].append(
                {
                    "observation": f'contact:["bed{i}","box{i}"]',
                    "operator": "gte",
                    "value": 0.7,
                }
            )
            # Keep the controller and all motion limits under the model pin.
            config["transfer_contacts"][job]["dock"] = {
                "pusher": f"pusher{i}",
                "slide": f"slide{i}",
                "barrier_geom": f"stop{i}",
                "target_mm": 100,
                "rate_mm_s": 65,
                "completion": action["completion"],
            }
        package["actions"].append(action)
        task["actions"].append({"action_id": job, "parameters": {"position": 100}})
        project["resources"][resource] = 1
        project["initial"].append(
            {
                "at": "infeed",
                "source": f"lot{i}",
                "entity": {
                    "id": item,
                    "components": [
                        {"material": "carton", "unit": "piece", "quantity": 1}
                    ],
                },
            }
        )
        project["jobs"].extend(
            [
                {
                    "id": job,
                    "at": "infeed",
                    "resource": resource,
                    "duration": 0,
                    "action": {
                        "kind": "transfer",
                        "id": item,
                        "to": "dock",
                        "carrier": resource,
                        "evidence": "mujoco",
                    },
                },
                {
                    "id": f"ship{i}",
                    "at": "dock",
                    "resource": "outbound",
                    "duration": 350,
                    "after": [job],
                    "action": {
                        "kind": "dispatch",
                        "id": item,
                        "destination": "truck",
                        "reason": "shipment",
                    },
                },
            ]
        )
    xml = ET.tostring(model)
    (folder / "model.xml").write_bytes(xml)
    config["artifacts"][0]["sha256"] = hashlib.sha256(xml).hexdigest()
    data = json.dumps(
        config, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    ).encode()
    (folder / "configuration.json").write_bytes(data)
    pin = hashlib.sha256(data).hexdigest()
    task["configuration_sha256"] = package["adapter"]["configuration_sha256"] = pin
    for name, value in [("machine-package", package), ("task", task)]:
        (folder / f"{name}.json").write_text(json.dumps(value, indent=2))
    return folder


def check(report: dict[str, Any], modes: list[str]) -> None:
    """Check every world-space payload, reservation and downstream operation."""
    factory = report["factory"]
    failed = "jam" in modes
    assert report["status"] == ("faulted" if failed else "completed")
    assert factory["status"] == ("reconciliation_required" if failed else "complete")
    assert len(report["receipts"]) == len(modes) - modes.count("jam")
    assert len(factory["ledger"]["history"]["events"]) == 2 * len(report["receipts"])
    for i, mode in enumerate(modes, 1):
        job, item = f"move{i}", f"carton{i}"
        lane = report["machines"][job]
        x = report["feedback"]["observations"][f"body:{item}:x_mm"]
        if mode == "jam":
            assert (
                lane["status"] == "faulted"
                and lane["recovery"]["outcome"] == "escalated"
            )
            assert 64 < x < 66 and factory["running"][job]["locks"] == [
                f"entity/{item}"
            ]
            assert factory["gates"][job] is None and f"ship{i}" in factory["pending"]
            assert factory["ledger"]["active"][item] == {"at": "infeed"}
            continue
        assert 120 <= x <= 126 and lane["status"] == "completed"
        assert (
            f"ship{i}" in factory["completed"]
            and item not in factory["ledger"]["active"]
        )
        receipt = next(r for r in report["receipts"] if r["job"] == job)
        assert (
            receipt["dwell_s"] >= 0.1799
            and abs(factory["gates"][job] - receipt["time_s"] * 1000) < 1e-5
        )
        if mode == "clear":
            assert lane["recovery"]["outcome"] == "verified"
            assert lane["recovery"]["axis"] == f"lift{i}" and lane["time_s"] > 3.5
        else:
            assert lane["recovery"] is None and lane["time_s"] < 2


def reject_conflicts(bundle: Path, folder: Path) -> None:
    """Prove that a second controller cannot claim a busy actuator or carton."""
    pkg = folder / "machine-package.json"
    task = folder / "task.json"
    for mode in ("control", "payload", "order"):
        package = json.loads(pkg.read_bytes())
        value = json.loads(task.read_bytes())
        if mode == "control":
            package["actions"][1]["parameter_axes"]["position"] = "slide1"
        elif mode == "payload":
            value["factory"]["project"]["jobs"][2]["action"]["id"] = "carton1"
        else:
            value["actions"].reverse()
        bad = folder / "invalid.json"
        bad.write_text(json.dumps(package if mode == "control" else value))
        result = subprocess.run(
            [
                bundle / "bin/forma-service",
                "execute",
                bad if mode == "control" else pkg,
                task if mode == "control" else bad,
            ],
            capture_output=True,
            check=False,
            timeout=15,
        )
        assert result.returncode and not result.stdout
        reason = {
            "control": "independent position actuators",
            "payload": "BINDING",
            "order": "payload destination bounds",
        }[mode]
        assert reason in result.stderr.decode(), result.stderr
        bad.unlink()


def verify(bundle: Path, validator: Path, browser: Path, out: Path) -> None:
    """Compare native execution and a real offline browser with shared-clock checks."""
    from build import compile_html
    from playwright.sync_api import sync_playwright

    out.mkdir(parents=True, exist_ok=True)
    scenarios = {
        "Three shuttles": ["open", "clear", "clear"],
        "Isolated jam": ["open", "clear", "jam"],
        "Ten cartons": ["open", "open", "clear"] + ["open"] * 7,
    }
    reports = {}
    with TemporaryDirectory() as tmp, sync_playwright() as pw:
        folders = [
            generate(Path(tmp) / name, modes) for name, modes in scenarios.items()
        ]
        reject_conflicts(bundle, folders[0])
        html = out / "Shared-Workcell.html"
        html.write_text(compile_html(bundle, validator, folders))
        chrome = pw.chromium.launch(executable_path=str(browser))
        page = chrome.new_page(offline=True, viewport={"width": 390, "height": 844})
        page.goto(html.resolve().as_uri())
        for i, folder in enumerate(folders):
            modes = scenarios[folder.name]
            result = subprocess.run(
                [
                    bundle / "bin/forma-service",
                    "execute",
                    folder / "machine-package.json",
                    folder / "task.json",
                ],
                capture_output=True,
                check=False,
                timeout=60,
            )
            native = json.loads(result.stdout)
            check(native, modes)
            if i:
                page.select_option("#cases", str(i))
            page.wait_for_selector("#run:enabled")
            assert len(page.evaluate("report.factory.running")) == len(modes)
            page.click("#run")
            page.wait_for_function("report.feedback.time_s>=.65")
            page.click("#pause")
            mid = page.evaluate("report")
            assert mid["status"] == "paused"
            assert all(
                mid["feedback"]["observations"][f"body:carton{n}:x_mm"] > 32
                for n in range(1, len(modes) + 1)
            )
            page.wait_for_timeout(80)
            assert page.evaluate("report") == mid
            page.click("#run")
            page.wait_for_function("report.feedback.time_s>=2.5")
            assert page.evaluate(
                "report.factory.completed.includes('ship1') && !report.factory.completed.includes('move3')"
            )
            page.wait_for_function(
                "['completed','faulted'].includes(report.status)", timeout=60000
            )
            web = page.evaluate("report")
            check(web, modes)
            assert web["factory"] == native["factory"]
            assert page.evaluate("document.documentElement.scrollWidth<=innerWidth")
            reports[folder.name] = {"native": native, "browser": web}
            print(folder.name, web["factory"]["gates"], flush=True)
            page.click("#reset")
            page.wait_for_selector("#run:enabled")
            assert page.evaluate(
                "report.receipts.length===0 && report.feedback.time_s===0"
            )
        chrome.close()
    (out / "workcell-results.json").write_text(json.dumps(reports))


if __name__ == "__main__":
    verify(*(Path(arg).resolve() for arg in sys.argv[1:]))
