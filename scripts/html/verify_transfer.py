"""Verify transfer, recovery and escalation in native and offline WASM."""
from __future__ import annotations

import hashlib
import json
import shutil
import subprocess
import sys
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

SOURCE = Path(__file__).resolve().parents[2] / "fixtures/feedback-transfer"


def scenario(folder: Path, obstacle: bool = False, raised: bool = False, gate: bool = False, stuck: bool = False) -> Path:
    """Repin each model and optional clearance policy while preserving the payload gates."""
    # Installed fixtures can be read-only. Make writable copies for each intervention.
    shutil.copytree(SOURCE, folder, copy_function=shutil.copyfile)
    model = folder / "model.xml"
    xml = model.read_text()
    if obstacle:
        xml = xml.replace("<worldbody>", '<worldbody><geom name="stop" type="box" pos=".085 0 .02" size=".005 .05 .02" rgba=".96 .28 .24 1"/>')
    if raised:
        xml = xml.replace('pos="0 0 .014"', 'pos="0 0 .06"')
    if gate:
        xml = xml.replace("<worldbody>", """<worldbody>
    <body name="barrier" pos=".085 0 .021" gravcomp="1">
      <joint name="lift" type="slide" axis="0 0 1" range="0 .08"/>
      <geom name="stop" type="box" size=".005 .045 .02" priority="2"
        friction=".001 .0001 .0001" mass=".2" rgba=".96 .28 .24 1"/>
    </body>""")
        force = ".001" if stuck else "16"
        xml = xml.replace("</actuator>", f"""<position name="clear" joint="lift" kp="3000" kv="50"
            forcelimited="true" forcerange="-{force} {force}" ctrllimited="true" ctrlrange="0 .08"/></actuator>""")
    model.write_text(xml)
    path = folder / "configuration.json"
    cfg = json.loads(path.read_bytes())
    if gate:
        cfg["definition"]["axes"].append({"axis_id": "lift", "label": "Barrier", "unit": "mm",
            "minimum": 0, "maximum": 80, "neutral": 0, "max_rate": 80})
        cfg["bindings"]["lift"] = {"joint": "lift", "actuator": "clear", "control": "position"}
        cfg["transfer_clearances"] = [{"obstacle": "barrier", "axis": "lift", "target": v} for v in (75, 50)]
    cfg["artifacts"][0]["sha256"] = hashlib.sha256(model.read_bytes()).hexdigest()
    path.write_text(json.dumps(cfg, sort_keys=True, separators=(",", ":")))
    pin = hashlib.sha256(path.read_bytes()).hexdigest()
    for name in ("task.json", "machine-package.json"):
        path = folder / name
        value = json.loads(path.read_bytes())
        if gate and "factory" in value:
            project = value["factory"]["project"]
            project["name"] = folder.name.replace("-", " ").title()
            project["resources"]["bypass"] = 1
            for number in range(1, 11):
                if number == 3:
                    continue  # The third carton uses the physical shuttle.
                item = deepcopy(project["initial"][0])
                carton_id = f"carton-{number}"
                item["entity"]["id"] = carton_id
                item["source"] = f"lot-{number}"
                project["initial"].append(item)
                project["jobs"].append({"id": f"ship-{number}", "resource": "bypass",
                    "arrival": 1200 + number * 300, "at": "infeed", "duration": 200,
                    "action": {"kind": "dispatch", "id": carton_id, "destination": "truck-3", "reason": "shipment"}})
            project["initial"].insert(2, project["initial"].pop(0))
        if "definition" in value:
            value["definition"] = cfg["definition"]
        value.get("adapter", value)["configuration_sha256"] = pin
        path.write_text(json.dumps(value))
    return folder


def check(report: dict[str, Any], index: int) -> None:
    """Check provenance, independent work, final payload and virtual dispatch."""
    state = report["factory"]
    assert report["engine_version"] == "4.1.0"
    assert state["mode"] == "mujoco_transfer"
    assert state["gate"]["machine_status"] == report["status"]
    events = state["ledger"]["history"]["events"]
    assert events[0]["operation"] == "prepare" and events[0]["tick"] == 850
    assert state["ledger"]["active"]["spare"] == {"at": "infeed"}
    x = report["feedback"]["observations"]["body:carton:x_mm"]
    if index == 5:
        assert report["recovery"]["decision"] == "escalate"
        assert report["recovery"]["reason"] == "payload_unconfirmed"
        assert abs(report["feedback"]["positions"]["lift"]) < .25
        assert report["feedback"]["time_s"] < 3.51
    if index in (3, 4):
        decision = report["recovery"]
        assert decision["decision"] == "clear" and decision["target"] == 50
        assert decision["obstacle"] == "barrier" and decision["force_n"] > 0
        before = decision["feedback"]
        assert 64 < before["observations"]["body:carton:x_mm"] < 66
        assert 3.49 < before["time_s"] < 3.51 and report["feedback"]["time_s"] < 7.01
        assert decision["outcome"] == ("verified" if index == 3 else "escalated")
    if index >= 3:
        shipped = [e for e in events if e["operation"].startswith("ship-")]
        assert len(shipped) == 9 and len({e["action"]["id"] for e in shipped}) == 9
        assert shipped[0]["tick"] < report["recovery"]["feedback"]["time_s"] * 1000 < shipped[-1]["tick"]
        assert set(state["ledger"]["active"]) == ({"spare"} if index == 3 else {"spare", "carton"})
        events = [e for e in events if not e["operation"].startswith("ship-")]
    if index in (0, 3):
        assert report["status"] == "completed" and state["status"] == "complete"
        assert [e["operation"] for e in events] == ["prepare","transfer","dispatch"]
        assert events[1]["action"]["evidence"] == "mujoco/" + state["gate"]["run_sha256"] + "/transfer"
        assert state["gate"]["receipt_index"] == 0
        assert 120 <= x <= 126 and report["receipts"][0]["dwell_s"] >= .1799
        assert abs(events[1]["tick"] - report["receipts"][0]["time_s"] * 1000) < 1e-6
        assert events[2]["tick"] == events[1]["tick"] + 350
        assert "carton" not in state["ledger"]["active"]
    else:
        assert report["status"] == "faulted" and not report["receipts"]
        assert state["status"] == "reconciliation_required" and state["gate"]["receipt_index"] is None
        assert "prepare" in state["completed"] and len(state["completed"]) == (10 if index >= 4 else 1) and state["pending"] == ["dispatch"]
        assert state["running"]["transfer"]["locks"] == ["entity/carton"]
        assert state["ledger"]["active"]["carton"] == {"at":"infeed"}
        assert len(events) == 1 and x < 120
        if index in (2, 5):
            assert abs(report["feedback"]["positions"]["slide"] - 100) < .25
            assert abs(x - 28) < 1e-4


def verify(bundle: Path, validator: Path, browser: Path, out: Path) -> None:
    """Rebuild the live artifact and compare canonical Rust results on both hosts."""
    from build import compile_html
    from playwright.sync_api import sync_playwright

    out.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory() as tmp, sync_playwright() as pw:
        root = Path(tmp)
        cases = [SOURCE, scenario(root / "blocked-path", obstacle=True),
                 scenario(root / "missed-carton", raised=True),
                 scenario(root / "recoverable-barrier", gate=True),
                 scenario(root / "jammed-barrier", gate=True, stuck=True),
                 scenario(root / "missed-with-barrier", gate=True, raised=True)]
        html = out / "Factory-Transfer.html"
        html.write_text(compile_html(bundle, validator, cases))
        chrome = pw.chromium.launch(executable_path=str(browser))
        page = chrome.new_page(offline=True, viewport={"width":390,"height":844}, has_touch=True)
        network = []
        page.on("request", lambda r: network.append(r.url) if r.url.startswith("http") else None)
        page.goto(html.resolve().as_uri())
        reports = {}
        for i, folder in enumerate(cases):
            native = json.loads(subprocess.run([bundle / "bin/forma-service", "execute",
                folder / "machine-package.json", folder / "task.json"], check=False, capture_output=True, timeout=30).stdout)
            check(native, i)
            if i:
                page.select_option("#cases", str(i))
            page.wait_for_selector("#run:enabled",timeout=8000)
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
            initial = page.evaluate("report.factory")
            assert initial["completed"] == [] and initial["running"]["transfer"]["until"] is None
            page.click("#run")
            page.wait_for_function("report.feedback.time_s >= 0.9",timeout=6000)
            page.click("#pause")
            mid = page.evaluate("report")
            assert mid["factory"]["completed"] == ["prepare"]
            assert mid["factory"]["ledger"]["active"]["carton"] == {"at":"infeed"}
            page.wait_for_timeout(100)
            assert page.evaluate("report") == mid
            page.click("#run")
            page.wait_for_function("['completed','faulted'].includes(report.status)",timeout=25000)
            web = page.evaluate("report")
            check(web, i)
            assert web["factory"] == native["factory"]
            if i >= 3:
                for key in (("reason", "decision", "outcome") if i == 5 else ("axis", "target", "outcome", "decision", "obstacle")):
                    assert web["recovery"][key] == native["recovery"][key]
            assert web["factory"]["receipts"][:2] == initial["receipts"]
            for key in ("body:carton:x_mm","body:carton:y_mm","body:carton:z_mm"):
                assert abs(web["feedback"]["observations"][key]-native["feedback"]["observations"][key]) < .2
            reports[folder.name] = {"native":native,"browser":web}
            print(folder.name,web["status"],web["feedback"]["observations"]["body:carton:x_mm"],flush=True)
            page.click("#reset")
            page.wait_for_selector("#run:enabled")
            assert page.evaluate("report.factory") == initial
        assert not network
        chrome.close()
        (out / "transfer-results.json").write_text(json.dumps(reports, indent=2))


if __name__ == "__main__":
    verify(*(Path(arg).resolve() for arg in sys.argv[1:]))
