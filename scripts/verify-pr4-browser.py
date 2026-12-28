#!/usr/bin/env python3
"""Run the real offline PR4 lab and download the unmodified browser exports."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
from typing import Any

from playwright.sync_api import sync_playwright


def verify(row: dict[str, Any]) -> None:
    """Check physical feedback independently of the dashboard formatting."""
    assert row["turns"] >= 10 and row["unloaded"] == 0
    assert -0.04 < row["minGap"] <= row["maxGap"] <= 0.02
    assert abs(row["cc"] - 0.63) < 0.002
    assert abs(row["lpm"] - 0.63 * 1450 / 1000) < 0.003
    assert abs(row["seconds"] - row["ticks"] * 0.000125) < 1e-7
    assert len(row["cams"]) == 3
    for cam in row["cams"]:
        assert abs(cam["travel"] - 210 / (16 * math.pi)) < 0.02
        assert abs(cam["cc"] - 0.21) < 0.001


def main() -> None:
    """Exercise pause, view controls, export, resume and optional full run."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--full", action="store_true")
    args = parser.parse_args()
    if not __debug__:
        raise ValueError("Run with assertions enabled")
    out = args.output
    out.mkdir(parents=True, exist_ok=False)
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        page = browser.new_page(offline=True, viewport={"width": 1480, "height": 1000})
        page.set_default_timeout(90000)
        page.on("pageerror", lambda exc: errors.append(str(exc)))
        page.on("request", lambda req: errors.append(req.url) if req.url.startswith("http") else None)
        page.goto(args.html.resolve().as_uri())
        page.wait_for_function("window.summary?.ticks>0 || document.querySelector('#fault').textContent")
        assert not page.inner_text("#fault"), page.inner_text("#fault")
        page.select_option("#speed", "0.1")
        page.wait_for_function("summary.turns>=10")
        page.click("#play")
        page.wait_for_selector('#status[data-state="paused"]')
        reading = page.evaluate("summary")
        verify(reading)
        assert abs(reading["rpm"] - 1450) < 2
        page.wait_for_timeout(300)
        assert page.evaluate("summary") == reading
        for view in ["cut", "outer", "core", "iso"]:
            page.click("#" + view)
            page.wait_for_timeout(220)
            page.screenshot(path=out / (view + ".png"), full_page=True)
        for button, name in [("step", "assembly.step"), ("cad", "cad.json")]:
            with page.expect_download() as download:
                page.click("#" + button)
            download.value.save_as(out / name)
        sha = hashlib.sha256((out / "assembly.step").read_bytes()).hexdigest()
        assert json.loads((out / "cad.json").read_text())["assembly_sha256"] == sha
        page.click("#cut")
        page.select_option("#speed", "1")
        page.click("#play")
        page.wait_for_function(f"summary.ticks>{reading['ticks']+1000}")
        report = dict(chromium=browser.version, offline=True, errors=errors, step_sha256=sha,
                      paused=reading, resumed_tick=page.evaluate("summary.ticks"),
                      html_sha256=hashlib.sha256(args.html.read_bytes()).hexdigest())
        if args.full:
            page.wait_for_function("""document.querySelector('#status').textContent==='completed' ||
                !!document.querySelector('#fault').textContent""", timeout=600000)
            assert not page.inner_text("#fault"), page.inner_text("#fault")
            final = page.evaluate("summary")
            verify(final)
            assert final["turns"] == 1447 and abs(final["angle"] - 522000) < 0.2
            report["completed"] = final
        assert not errors, errors
        browser.close()
    (out / "browser.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
