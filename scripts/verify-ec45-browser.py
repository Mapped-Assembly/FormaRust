#!/usr/bin/env python3
"""Offline end-to-end dynamometer, controls and export test for the EC 45 lab."""
import argparse
import hashlib
import json
import os
from pathlib import Path
from typing import Any

from playwright.sync_api import sync_playwright


def validate(rows: list[dict[str, Any]]) -> None:
    """Test the measured load steps with the model's nominal operating tolerances."""
    assert len(rows) == 5
    for i, (s, volts, load) in enumerate(zip(rows, (24, 24, 24, 24, 12),
                                               (0, 69.6, 420, 0, 0), strict=True), 1):
        assert s["ticks"] == 15000*i and abs(s["time"] - 0.3*i) < 1e-8
        assert (s["volts"], s["load"]) == (volts, load)
        assert s["mask"] == 63 and abs(sum(s["phases"])) < 1e-8
    free, loaded, stall, recovery, half = rows
    assert abs(free["rpm"]-4730) < 100 and abs(free["amps"]-0.106) < 0.02
    assert abs(loaded["rpm"]-3480) < 120 and abs(loaded["amps"]-1.41) < 0.1
    assert 23 < loaded["watts"] < 27
    assert abs(stall["rpm"]) < 0.1 and abs(stall["torque"]-402) < 3
    assert abs(stall["amps"]-8.47) < 0.1 and abs(stall["watts"]) < 1e-6
    assert abs(recovery["rpm"]-free["rpm"]) < 5 and 0.47 < half["rpm"]/free["rpm"] < 0.53


def main() -> None:
    """Operate the bundled file with Chromium networking disabled."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise ValueError("Run with assertions enabled")
    out = args.output
    out.mkdir(parents=True, exist_ok=False)
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        page = browser.new_page(offline=True, viewport={"width": 1520, "height": 1030})
        page.set_default_timeout(90000)
        page.on("pageerror", lambda exc: errors.append(str(exc)))
        page.on("request", lambda req: errors.append(req.url) if req.url.startswith("http") else None)
        page.goto(args.html.resolve().as_uri())
        page.wait_for_function("window.motor?.ticks>0 || document.querySelector('#fault').textContent")
        assert not page.inner_text("#fault"), page.inner_text("#fault")
        page.click("#sweep")
        page.wait_for_function("window.resultsLog?.length===5 || document.querySelector('#fault').textContent")
        assert not page.inner_text("#fault"), page.inner_text("#fault")
        rows = page.evaluate("resultsLog")
        validate(rows)
        assert page.inner_text("#status").lower() == "paused"
        for view in ["inside", "top", "coil", "wiring", "full", "split", "rotor"]:
            page.click("#" + view)
            page.wait_for_timeout(350)
            page.screenshot(path=out / (view + ".png"), full_page=True)
        for button, name in [("step", "assembly.step"), ("cad", "cad.json")]:
            with page.expect_download() as download:
                page.click("#" + button)
            download.value.save_as(out / name)
        sha = hashlib.sha256((out / "assembly.step").read_bytes()).hexdigest()
        cad = json.loads((out / "cad.json").read_text())
        assert len([p for p in cad["parts"] if p["role"] == "winding"]) == 12
        assert cad["wire_diameter_mm"] == 0.46 and cad["pitch_mm"] == 0.50
        inertia = page.evaluate("motorInertia")
        assert cad["assembly_sha256"] == sha and abs(cad["inertia_kg_m2"]-inertia) < 1e-12
        assert page.evaluate("motor.ticks") == 75000
        page.click("#inside")
        page.select_option("#speed", "1")
        page.click("#rated")
        page.click("#play")
        page.wait_for_function("motor.ticks>=90000")
        page.click("#play")
        page.wait_for_function("document.querySelector('#status').textContent==='Paused'")
        resumed = page.evaluate("motor")
        assert resumed["load"] == 69.6 and abs(resumed["rpm"] - rows[1]["rpm"]) < 5
        assert resumed["angle"] > rows[-1]["angle"]
        assert not errors and not page.inner_text("#fault"), errors
        report = dict(chromium=browser.version, offline=True, errors=errors, step_sha256=sha,
                      html_sha256=hashlib.sha256(args.html.read_bytes()).hexdigest(),
                      inertia_kg_m2=inertia, sweep=rows, resumed=resumed)
        browser.close()
    (out / "browser.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
