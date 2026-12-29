"""Build an offline truck dispatch page and compare its live runs to the installed service."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from build import compile_html
from playwright.sync_api import Page, sync_playwright
from verify_truck import generate, verify


def check_display(page: Page, phase: str, packed: int) -> None:
    """Cross-check the visible phase, packed count and travel at phone width."""
    assert phase.upper() in page.inner_text("#load")
    assert page.inner_text("#queue").count("PACKED") == packed
    note = page.inner_text("#note")
    assert "Dispatch is virtual" not in note and "Exit 1400 mm" in note
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")


def pause_in_transit(page: Page) -> dict[str, Any]:
    """Pause during measured travel and require the intact, unshipped manifest."""
    page.wait_for_function(
        "report.truck_dispatch.phase === 'driving' && report.truck_dispatch.travel_mm > 100",
        timeout=120_000,
    )
    page.click("#pause")
    paused = page.evaluate("report")
    truck, factory = paused["truck_dispatch"], paused["factory"]
    assert paused["status"] == "paused" and truck["phase"] == "driving"
    assert 100 < truck["travel_mm"] < 1600 and len(truck["loads"]) == 10
    assert truck["dispatch_tick"] is factory["dispatch_tick"] is None
    assert set(factory["running"]) == {"dispatch"}
    cargo = {f"carton{i}": {"inside": "truck"} for i in range(1, 11)}
    active = {"truck": {"at": "dock"}, **cargo}
    assert factory["ledger"]["active"] == active
    assert factory["running"]["dispatch"]["locks"] == sorted(
        f"entity/{item}" for item in active
    )
    assert not any(
        e["operation"] in ("haul", "dispatch")
        for e in factory["ledger"]["history"]["events"]
    )
    check_display(page, "driving", 10)
    page.wait_for_timeout(100)
    assert page.evaluate("report") == paused
    page.click("#run")
    return paused


def run(bundle: Path, validator: Path, browser: Path, out: Path) -> None:
    """Exercise dispatch and a snag in the portable viewer at phone width."""
    if not __debug__:
        raise RuntimeError("Verification requires Python assertions")
    out.mkdir(parents=True, exist_ok=True)
    cases = [("open", 1, "Truck dispatch"), ("snag", 9, "Snag on lane 9")]
    reports: dict[str, dict[str, Any]] = {}
    with TemporaryDirectory() as tmp, sync_playwright() as pw:
        folders = [
            generate(Path(tmp) / title, mode, lane) for mode, lane, title in cases
        ]
        html = out / "Truck-Dispatch.html"
        html.write_text(compile_html(bundle, validator, folders))
        chrome = pw.chromium.launch(executable_path=str(browser))
        page = chrome.new_page(offline=True, viewport={"width": 390, "height": 844})
        page.goto(html.resolve().as_uri())
        for index, (mode, lane, title) in enumerate(cases):
            folder = folders[index]
            result = subprocess.run(
                [
                    bundle / "bin/forma-service",
                    "execute",
                    folder / "machine-package.json",
                    folder / "task.json",
                ],
                capture_output=True,
                check=False,
                timeout=120,
            )
            assert result.returncode == (0 if mode == "open" else 1), result.stderr
            native = json.loads(result.stdout)
            verify(native, mode, lane)
            case = reports[f"{mode}-{lane}"] = {"native": native}
            if index:
                page.select_option("#cases", str(index))
            page.wait_for_selector("#run:enabled")
            assert page.inner_text("h1") == title
            assert page.evaluate(
                "report.truck_dispatch.phase === 'dock' && report.feedback.time_s === 0"
            )
            check_display(page, "dock", 0)
            page.click("#run")
            if mode == "open":
                case["paused"] = pause_in_transit(page)
            page.wait_for_function(
                "['completed', 'faulted'].includes(report.status)", timeout=120_000
            )
            web = case["browser"] = page.evaluate("report")
            (out / "truck-browser.json").write_text(json.dumps(reports))
            verify(web, mode, lane)
            assert web["factory"] == native["factory"]
            assert web["truck_dispatch"]["events"] == native["truck_dispatch"]["events"]
            trip = web["truck_dispatch"]
            check_display(page, trip["phase"], len(trip["loads"]))
            print(
                title,
                web["truck_dispatch"]["phase"],
                web["factory"]["tick"],
                flush=True,
            )
            page.click("#reset")
            page.wait_for_selector("#run:enabled")
            assert page.evaluate(
                "report.receipts.length === 0 && report.feedback.time_s === 0 && "
                "Object.keys(report.truck_dispatch.loads).length === 0 && "
                "report.factory.dispatch_tick === null"
            )
        chrome.close()


if __name__ == "__main__":
    run(*(Path(arg).resolve() for arg in sys.argv[1:]))
