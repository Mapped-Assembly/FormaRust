"""Exercise multi-trip delivery in a single installed, offline browser session."""

from __future__ import annotations

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from build import compile_html
from playwright.sync_api import sync_playwright
from round_trip_fixture import generate
from verify_round_trips import verify


def run(bundle: Path, validator: Path, browser: Path, out: Path) -> None:
    """Export the three-trip workcell and a paired obstruction on the feed rail."""
    if not __debug__:
        raise RuntimeError("Verification requires Python assertions")
    out.mkdir(parents=True, exist_ok=True)
    html = out / "Truck-Round-Trips.html"
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        projects = [
            generate(root / "Three round trips"),
            generate(root / "Blocked reload", "blocked"),
        ]
        html.write_text(compile_html(bundle, validator, projects))
    check(html, browser, out)


def check(html: Path, browser: Path, out: Path) -> None:
    """Keep the scene alive across reverse, pause, reload, and final parking."""
    with sync_playwright() as pw:
        chrome = pw.chromium.launch(executable_path=str(browser))
        page = chrome.new_page(offline=True, viewport={"width": 390, "height": 844})
        page.set_default_timeout(600_000)
        page.goto(html.resolve().as_uri())
        page.wait_for_selector("#run:enabled")
        assert page.is_visible("#route")
        assert page.inner_text("#load") == "0 / 30 received"
        assert page.locator("#progress span").count() == 3
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        page.select_option("#pace", "4")
        page.click("#run")
        # Activate the visible control on the first docking frame. A delayed
        # scroll or cross-process click can otherwise land in the next trip.
        page.wait_for_function(
            """() => {
                if (report.status === 'faulted') throw Error(report.error);
                if (report.truck_dispatch.phase !== 'reverse_docking') return false;
                const pause = document.getElementById('pause');
                if (pause.disabled || !pause.offsetWidth) throw Error('Pause unavailable');
                pause.click();
                return true;
            }"""
        )
        paused = page.evaluate("report")
        assert paused["status"] == "paused"
        assert paused["truck_dispatch"]["received"] == 10
        assert paused["factory"]["return_tick"] is None
        assert len(paused["factory"]["running"]["delivery"]["locks"]) == 21
        assert paused["feedback"]["positions"]["roll1"] < 0
        history = paused["factory"]["ledger"]["history"]
        assert len(history["events"]) == 31
        page.wait_for_timeout(100)
        assert paused == page.evaluate("report")
        page.click("#run")
        page.wait_for_function(
            "report.truck_dispatch.trip===2 || report.status==='faulted'"
        )
        assert "carton11" in page.inner_text("#queue").lower()
        assert "10 / 30 received" in page.inner_text("#load")
        assert page.locator("#progress span.parked").count() == 1
        page.wait_for_function("['completed','faulted'].includes(report.status)")
        report = page.evaluate("report")
        (out / "round-trips-browser.json").write_text(json.dumps(report))
        verify(report, "open")
        final = report["factory"]["ledger"]["history"]
        assert final["initial"] == history["initial"]
        assert final["events"][:31] == history["events"]
        assert page.inner_text("#load") == "30 / 30 received"
        assert page.locator("#progress span.parked").count() == 3
        assert page.inner_text("#queue").count("RECEIVED") == 10
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        print("Offline delivery, three returns and 30 cartons verified", flush=True)
        page.select_option("#cases", "1")
        page.wait_for_selector("#run:enabled")
        page.click("#run")
        page.wait_for_function("['completed','faulted'].includes(report.status)")
        blocked = page.evaluate("report")
        (out / "round-trips-blocked.json").write_text(json.dumps(blocked))
        verify(blocked, "blocked")
        assert page.inner_text("#load") == "10 / 30 received"
        assert "Reload feeder incomplete" in page.inner_text("#note")
        assert page.locator("#progress span.parked").count() == 1
        print("Offline blocked reload held with 10 received", flush=True)
        chrome.close()


if __name__ == "__main__":
    run(*(Path(arg).resolve() for arg in sys.argv[1:]))
