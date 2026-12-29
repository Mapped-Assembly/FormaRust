"""Exercise real steering and carton releases in the installed offline viewer."""

from __future__ import annotations

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from build import compile_html
from delivery_fixture import generate
from playwright.sync_api import sync_playwright
from verify_delivery import verify

CASES = [
    ("open", 1, "Steer and unload"),
    ("locked", 1, "Steering failure"),
    ("blocked", 9, "Bay 9 blocked"),
]


def run(bundle: Path, validator: Path, browser: Path, out: Path) -> None:
    """Build the portable scenarios and test each in a narrow offline viewport."""
    if not __debug__:
        raise RuntimeError("Verification requires Python assertions")
    out.mkdir(parents=True, exist_ok=True)
    html = out / "Truck-Delivery.html"
    with TemporaryDirectory() as tmp:
        projects = [
            generate(Path(tmp) / title, mode, lane) for mode, lane, title in CASES
        ]
        html.write_text(compile_html(bundle, validator, projects))
    check(html, browser, out)


def check(html: Path, browser: Path, out: Path) -> None:
    """Pause mid-turn and require visible, sensor-backed outcomes in every case."""
    with sync_playwright() as pw:
        chrome = pw.chromium.launch(executable_path=str(browser))
        page = chrome.new_page(offline=True, viewport={"width": 390, "height": 844})
        page.set_default_timeout(180_000)
        page.goto(html.resolve().as_uri())
        for index, (mode, lane, title) in enumerate(CASES):
            if index:
                page.select_option("#cases", str(index))
            page.wait_for_selector("#run:enabled")
            assert page.inner_text("h1") == title
            assert page.is_visible("#route")
            assert page.evaluate(
                "report.truck_dispatch.phase === 'dock' && !report.receipts.length"
            )
            page.select_option("#pace", "4")
            page.click("#run")
            if mode == "open":
                page.wait_for_function("Math.abs(report.truck_dispatch.yaw_deg)>7")
                page.click("#pause")
                snap = page.evaluate("report")
                trip = snap["truck_dispatch"]
                assert snap["status"] == "paused" and trip["phase"] == "driving"
                assert not trip["unloads"] and trip["arrival_tick"] is None
                assert len(snap["factory"]["running"]["delivery"]["locks"]) == 11
                page.wait_for_timeout(100)
                assert page.evaluate("report") == snap
                page.click("#run")
            page.wait_for_function("['completed','faulted'].includes(report.status)")
            report = page.evaluate("report")
            (out / f"delivery-{mode}.json").write_text(json.dumps(report))
            verify(report, mode, lane)
            t = report["truck_dispatch"]
            assert t["phase"].upper() in page.inner_text("#load")
            assert page.inner_text("#queue").count("RECEIVED") == len(t["unloads"])
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
            print(title, t["phase"], len(t["unloads"]), "received", flush=True)
        chrome.close()


if __name__ == "__main__":
    run(*(Path(arg).resolve() for arg in sys.argv[1:]))
