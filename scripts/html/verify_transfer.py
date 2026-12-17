"""Run a free-body transfer, blocked path and missed pickup in native and offline WASM."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from typing import Any

from playwright.sync_api import sync_playwright
from build import compile_html

SOURCE = Path(__file__).resolve().parents[2] / "fixtures/feedback-transfer"


def scenario(folder: Path, obstacle: bool = False, raised: bool = False) -> Path:
    """Vary geometry alone and repin the exact model. Preserve all action gates."""
    shutil.copytree(SOURCE, folder)
    model = folder / "model.xml"
    xml = model.read_text()
    if obstacle:
        xml = xml.replace("<worldbody>", '<worldbody><geom name="stop" type="box" pos=".085 0 .02" size=".005 .05 .02" rgba=".96 .28 .24 1"/>')
    if raised:
        xml = xml.replace('pos="0 0 .014"', 'pos="0 0 .06"')
    model.write_text(xml)
    path = folder / "configuration.json"
    cfg = json.loads(path.read_bytes())
    cfg["artifacts"][0]["sha256"] = hashlib.sha256(model.read_bytes()).hexdigest()
    path.write_text(json.dumps(cfg, sort_keys=True, separators=(",", ":")))
    pin = hashlib.sha256(path.read_bytes()).hexdigest()
    for name in ("task.json", "machine-package.json"):
        path = folder / name
        value = json.loads(path.read_bytes())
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
    if index == 0:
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
        assert state["completed"] == ["prepare"] and state["pending"] == ["dispatch"]
        assert state["running"]["transfer"]["locks"] == ["entity/carton"]
        assert state["ledger"]["active"]["carton"] == {"at":"infeed"}
        assert len(events) == 1 and x < 120
        if index == 2:
            assert abs(report["feedback"]["positions"]["slide"] - 100) < .25
            assert abs(x - 28) < 1e-4


def verify(bundle: Path, validator: Path, browser: Path, out: Path) -> None:
    """Rebuild the live artifact and compare canonical Rust results on both hosts."""
    out.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory() as tmp, sync_playwright() as pw:
        root = Path(tmp)
        cases = [SOURCE, scenario(root / "blocked-path", obstacle=True),
                 scenario(root / "missed-carton", raised=True)]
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
                folder / "machine-package.json", folder / "task.json"], capture_output=True, timeout=30).stdout)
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
            page.wait_for_function("['completed','faulted'].includes(report.status)",timeout=10000)
            web = page.evaluate("report")
            check(web, i)
            assert web["factory"] == native["factory"]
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
