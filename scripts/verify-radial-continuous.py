#!/usr/bin/env python3
"""Run the offline drive, record drift, then resume a real file in a new page."""
import argparse
import json
import os
import time
from pathlib import Path
from typing import Any

from playwright.sync_api import Browser, Page, sync_playwright


def open_lab(browser: Browser, html: Path, errors: list[str]) -> Page:
    """Disallow external access and fail if the application attempts it."""
    page = browser.new_page(offline=True, viewport={"width": 1480, "height": 1010})
    page.set_default_timeout(90000)
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.on("request", lambda req: errors.append(req.url) if req.url.startswith("http") else None)
    page.goto(html.resolve().as_uri())
    return page


def observe(page: Page, seconds: int, banks: int) -> list[dict[str, Any]]:
    """Sample cumulative measurements with a monotonic wall clock."""
    page.wait_for_function(f"window.lastResult?.banks==={banks} && lastResult.progress?.tick>0")
    start = time.monotonic()
    samples: list[dict[str, Any]] = []
    while True:
        row = page.evaluate("""()=>({
            progress:lastResult.progress, gap:lastResult.readings.maxGap,
            clockError:lastResult.readings.seconds-lastResult.progress.tick/1000,
            heapBytes:performance.memory?.usedJSHeapSize,
            computeMs:lastResult.computeMs, render:lastResult.render
        })""")
        row["wallSeconds"] = time.monotonic()-start
        assert row["progress"]["status"] == "running", row
        assert abs(row["clockError"]) < 1e-5
        assert row["gap"] <= 0.1
        samples.append(row)
        if row["wallSeconds"] >= seconds and row["progress"]["cycle"]["count"] >= 2:
            return samples
        if row["wallSeconds"] > seconds+120:
            raise TimeoutError("Fewer than two complete cycles")
        time.sleep(max(0.5, min(10, seconds-row["wallSeconds"])))


def main() -> None:
    """Verify the UI, counters, exact next tick, live RPM and fault injection."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--seconds", type=int, default=10)
    parser.add_argument("--banks", type=int, choices=range(1, 9), default=1)
    args = parser.parse_args()
    if not __debug__ or args.seconds < 1:
        raise ValueError("Use enabled assertions and a positive test duration")
    args.output.mkdir(parents=True, exist_ok=False)
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader", "--enable-precise-memory-info"])
        page = open_lab(browser, args.html, errors)
        if args.banks != 1:
            page.select_option("#banks", str(args.banks))
            page.click("#go")
        samples = observe(page, args.seconds, args.banks)
        page.click("#pause")
        page.wait_for_function("lastResult.progress.status==='paused'")
        page.select_option("#rate", "720")
        page.select_option("#speed", "2")
        page.wait_for_function("lastResult.progress.cycle.requested===720 && lastResult.timeScale===2")
        checkpoint = args.output / "checkpoint.json"
        with page.expect_download() as download:
            page.click("#save")
        download.value.save_as(checkpoint)
        cursor = page.evaluate("lastResult.progress")
        page.screenshot(path=args.output / "paused.png")
        page.click("#singleTick")
        next_tick = f"lastResult.progress.tick==={cursor['tick']+1}"
        page.wait_for_function(next_tick)
        expected = page.evaluate("[lastResult.readings,lastResult.progress]")
        page.close()
        page = open_lab(browser, args.html, errors)
        page.set_input_files("#checkpoint", checkpoint)
        page.wait_for_function("window.lastResult?.progress?.status==='paused'")
        assert page.evaluate("lastResult.progress") == cursor
        page.click("#singleTick")
        page.wait_for_function(next_tick)
        assert page.evaluate("[lastResult.readings,lastResult.progress]") == expected
        page.click("#pause")
        page.wait_for_function("lastResult.progress.cycle.rate===720")
        page.click("#inject")
        page.wait_for_function("lastResult.progress.status==='faulted'")
        end = page.evaluate("lastResult")
        assert end["progress"]["fault"]["code"] == "projection_envelope"
        assert end["injection"]["tick"] > cursor["tick"]
        assert page.is_disabled("#pause") and page.is_disabled("#save")
        assert not errors, errors
        report = dict(chromium=browser.version, samples=samples, saved=cursor,
                      matchedTick=expected[1]["tick"], injection=end["injection"], fault=end["progress"])
        (args.output / "report.json").write_text(json.dumps(report, indent=2)+"\n")
        print("Matched tick", expected[1]["tick"], "and rejected live fault")
        browser.close()


if __name__ == "__main__":
    main()
