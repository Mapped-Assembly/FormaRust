#!/usr/bin/env python3
"""Exercise a blank Studio tab against a real local model. No fixture responses."""

import argparse
from itertools import groupby
import hashlib
import json
import math
import os
import subprocess
import time
from pathlib import Path
from typing import Any

from playwright.sync_api import Page, expect, sync_playwright

BRIEFS = {
    "linear": (
        "Design a mechanical linear positioning stage. Start with a solid steel base "
        "260 mm wide, 110 mm high and 16 mm thick. Mount an aluminum carriage "
        "100 mm wide, 80 mm high and 22 mm thick on the top face of the base with "
        "a shallow rectangular pocket. Centre the carriage on the base."
    ),
    "index": (
        "Build a small mechanical rotary indexing table. Use a stationary steel base "
        "and a smaller rectangular aluminum turntable centered on the top face of "
        "the base. Rotate the turntable around a vertical bearing."
    ),
}


def download(page: Page, selector: str, dest: Path) -> None:
    """Use the visible export control and save the actual browser download."""
    with page.expect_download() as event:
        page.locator(selector).click()
    event.value.save_as(dest)


def exercise(page: Page, url: str, out: Path, case: str) -> Path:
    """Build from scratch, wait for physics and test a second run without planning."""
    errors: list[str] = []
    page.on("pageerror", lambda err: errors.append(str(err)))
    page.on("request", lambda r: errors.append(r.url) if r.url.startswith("http")
            and not r.url.startswith(url + "/") else None)
    page.goto(url)
    expect(page.locator("#brief")).to_have_value("")
    expect(page.locator("#motion")).to_have_value("")
    expect(page.locator("#view")).to_be_hidden()
    assert page.request.post(url + "/jobs", data={"brief": "no origin"}).status == 403
    page.fill("#brief", BRIEFS[case])
    page.click("#build")
    page.wait_for_url("**/#*")
    deadline = time.monotonic() + 420
    while page.locator("#state").inner_text() != "Complete":
        if time.monotonic() > deadline or errors or page.locator("#note.error").count():
            raise RuntimeError((page.locator("#note").inner_text(), errors))
        page.wait_for_timeout(400)
    expect(page.locator("#view")).to_be_visible()
    expect(page.locator("#motion")).to_have_value(case)
    expect(page.locator("#receipt")).to_have_text("4 / 4 actions verified")
    assert page.locator("#parts button").count() == 2
    page.screenshot(path=out / "studio.png")
    download(page, "#files a[download='assembly.step']", out / "assembly.step")
    download(page, "#files a[download='cad.json']", out / "cad.json")
    download(page, "#audit", out / "simulation.json")
    job = out / "projects" / page.url.split("#")[1]
    journal = (job / "source.json").read_bytes()
    page.click("#restart")
    expect(page.locator("#time")).to_have_text("0.000 s")
    page.click("#run")
    expect(page.locator("#state")).to_have_text("Complete", timeout=60000)
    assert journal == (job / "source.json").read_bytes() and not errors, errors
    page.click("#new")
    expect(page.locator("#brief")).to_have_value("")
    expect(page.locator("#view")).to_be_hidden()
    return job


def verify(job: Path, out: Path, case: str, native: str | None) -> dict[str, Any]:
    """Compare simulated body transforms to joint targets and optional native results."""
    machine = job / "machine"
    cad = json.loads((out / "cad.json").read_bytes())
    assert cad["motion"] == case
    assert hashlib.sha256((out / "assembly.step").read_bytes()).hexdigest() == cad["assembly_sha256"]
    parts = cad["features_and_mates"]
    sizes = [p["component"]["dimensions_mm"] for p in parts]
    assert len(parts) == 2 and sizes[0][0] > sizes[1][0]
    assert "steel" in parts[0]["component"]["material"].lower()
    assert "alumin" in parts[1]["component"]["material"].lower()
    if case == "linear":
        assert sizes == [[260, 110, 16], [100, 80, 22]]
        assert [f["kind"] for f in parts[1]["features"]] == ["pocket"]
    else:
        assert all(not p["features"] for p in parts)
    browser = json.loads((out / "simulation.json").read_bytes())
    report = browser["report"]
    assert report["status"] == "completed" and len(report["receipts"]) == 4
    package = machine / "machine-package.json"
    actions = json.loads(package.read_bytes())["actions"]
    axis = "x" if case == "linear" else "yaw"
    positions = []
    for move, receipt in zip(actions, report["receipts"], strict=True):
        observed = receipt["observations"]
        assert receipt["action_id"] == move["action_id"]
        assert receipt["status"] == "completed" and receipt["dwell_s"] >= 0.199
        assert abs(observed["body:part_0:x_mm"]) < 1e-8
        assert abs(observed["body:part_0:rotation_0"] - 1) < 1e-8
        value = receipt["positions"][axis]
        assert abs(value - move["targets"][axis]) <= 0.15
        if case == "linear":
            assert abs(observed["body:part_1:x_mm"] - value) < 0.001
        else:
            assert abs(observed["body:part_1:rotation_0"] - math.cos(math.radians(value))) < 1e-5
        positions.append(value)
    assert min(positions) < -1 and max(positions) > 1 and abs(positions[-1]) < 0.15
    delta = None
    if native:
        result = json.loads(subprocess.check_output([native, "execute", package, machine / "task.json"]))
        assert result["status"] == "completed"
        delta = max(abs(r["positions"][axis] - x)
                    for r, x in zip(result["receipts"], positions, strict=True))
        assert delta < 1e-6
    source = json.loads((job / "source.json").read_bytes())
    tasks = {t["action_id"]: t["task_id"] for t in source["tasks"]}
    calls = [tasks[a["action_id"]] for a in source["continuation"]["state"]["attempts"]]
    calls += [a["task"] for a in json.loads((job / "parts/frame.json").read_bytes())["state"]["attempts"]]
    groups = [task for task, _ in groupby(calls)]
    assert len(groups) == len(set(groups)), calls
    return dict(brief=BRIEFS[case], motion=case, sizes_mm=sizes, mass_kg=cad["mass_kg"],
                assembly_sha256=cad["assembly_sha256"], journal=calls, axis=axis,
                measured=positions, max_native_delta=delta, seconds=report["feedback"]["time_s"],
                engine=browser["engine"])


def main() -> None:
    """Launch an isolated Studio server and verify a new local project."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--port", type=int, default=8080)
    parser.add_argument("--model", default="qwen-local")
    parser.add_argument("--service", default="target/debug/forma-service")
    parser.add_argument("--native", help="path to forma-service built with --features mujoco")
    parser.add_argument("--case", choices=BRIEFS, default="linear")
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    with (out / "service.log").open("w") as log:
        server = subprocess.Popen([args.service, "studio", out / "projects", str(args.port), args.model],
                                  stdout=subprocess.PIPE, stderr=log, text=True)
        try:
            assert server.stdout
            line = server.stdout.readline()
            assert line.startswith("Forma Studio  http://127.0.0.1:"), line
            with sync_playwright() as pw:
                browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"))
                page = browser.new_page(viewport={"width": 1440, "height": 1000})
                job = exercise(page, line.split()[-1], out, args.case)
                browser.close()
            result = verify(job, out, args.case, args.native)
            (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")
            print(json.dumps(result, indent=2))
        finally:
            server.terminate()
            server.wait(timeout=10)


if __name__ == "__main__":
    main()
