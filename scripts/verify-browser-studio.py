#!/usr/bin/env python3
"""Prove local inference, CAD authoring, recovery and simulation in an offline Chromium tab."""

import argparse
import hashlib
import json
import os
import time
from pathlib import Path
from typing import Any

from playwright.sync_api import Page, expect, sync_playwright

BRIEF = (
    "Design a mechanical linear positioning stage. Start with a solid steel base "
    "260 mm wide, 110 mm high and 16 mm thick. Mount an aluminum carriage "
    "100 mm wide, 80 mm high and 22 mm thick on the top face of the base with "
    "a shallow rectangular pocket. Centre the carriage on the base."
)


def checkpoint(page: Page) -> dict[str, Any]:
    """Read only the checkpoint committed to IndexedDB before the current request."""
    raw = page.evaluate("""async () => {
      const db=await new Promise(r=>indexedDB.open('forma-studio-v1').onsuccess=e=>r(e.target.result));
      const row=await new Promise(r=>db.transaction('projects').objectStore('projects')
        .get(location.hash.slice(1)).onsuccess=e=>r(e.target.result));
      db.close();
      return row.checkpoint;
    }""")
    return json.loads(raw)["state"]


def download(page: Page, selector: str, output: Path) -> None:
    """Use the same export buttons available during ordinary interactive use."""
    with page.expect_download() as dl:
        page.locator(selector).click()
    dl.value.save_as(output)


def exercise(page: Page, app: Path, weights: Path, out: Path, interrupt: bool) -> None:
    """Start with an empty profile, optionally reload during feature two and finish twice."""
    page.goto(app.as_uri())
    expect(page.locator("#engine")).to_contain_text("Browser WASM")
    expect(page.locator("#brief")).to_have_value("")
    expect(page.locator("#projects option")).to_have_count(1)
    expect(page.locator("#view")).to_be_hidden()
    page.set_input_files("#gguf", weights)
    page.fill("#brief", BRIEF)
    page.click("#build")
    page.wait_for_url("**#*")
    deadline = time.monotonic() + 1200
    prior = None
    last = ""
    while page.inner_text("#state") != "Complete":
        status = page.inner_text("#hint")
        if (key := (page.inner_text('#calls'), status.split(' · ')[0])) != last:
            print(page.inner_text("#calls"), status, flush=True)
            last = key
        if page.locator("#note.error").count() or time.monotonic() > deadline:
            (out / "stopped.json").write_text(json.dumps(checkpoint(page)))
            raise AssertionError(page.inner_text("#note"))
        if interrupt and prior is None and status.startswith("feature/"):
            row = checkpoint(page)
            if len(row["solids"]) == 1 and len(row["cad"]["state"]["attempts"]) >= 2:
                prior = row
                page.reload()
                expect(page.locator("#resume")).to_be_visible()
                page.set_input_files("#gguf", weights)
                page.click("#resume")
                expect(page.locator("#note.error")).to_have_count(0)
        page.wait_for_timeout(300)
    assert prior or not interrupt
    saved = checkpoint(page)
    if prior:
        assert prior["source"] == saved["source"]
        assert prior["solids"][0] == saved["solids"][0]
        before = prior["cad"]["state"]["attempts"]
        after = saved["cad"]["state"]["attempts"]
        assert before[-1]["outcome"] == "interrupted"
        assert before == after[:len(before)] and len(after) > len(before)
        assert all(a["task"] == before[-1]["task"] for a in after[len(before):])
    expect(page.locator("#receipt")).to_have_text("4 / 4 actions verified")
    page.screenshot(path=out / "studio.png")
    for name in ("cad.json", "assembly.step", "source.json", "frame.json", "model.xml"):
        download(page, f'a[download="{name}"]', out / name)
    download(page, "#audit", out / "simulation.json")
    page.reload()
    expect(page.locator("#state")).to_have_text("Complete", timeout=90000)
    expect(page.locator("#gguf")).to_have_value("")
    assert checkpoint(page) == saved
    page.click("#new")
    expect(page.locator("#brief")).to_have_value("")
    expect(page.locator("#view")).to_be_hidden()


def verify(out: Path) -> dict[str, Any]:
    """Verify cut geometry, parent pose, measured carriage movement and dwell checks."""
    cad = json.loads((out / "cad.json").read_bytes())
    step = (out / "assembly.step").read_bytes()
    assert step.startswith(b"ISO-10303-21;")
    assert hashlib.sha256(step).hexdigest() == cad["assembly_sha256"]
    assert cad["motion"] == "linear"
    base, carriage = cad["features_and_mates"]
    assert base["component"]["dimensions_mm"] == [260, 110, 16]
    assert "steel" in base["component"]["material"].lower() and not base["features"]
    assert carriage["component"]["dimensions_mm"] == [100, 80, 22]
    assert "alumin" in carriage["component"]["material"].lower()
    assert [f["kind"] for f in carriage["features"]] == ["pocket"]
    assert carriage["volume_mm3"] < 100 * 80 * 22
    assert carriage["mates"][base["component"]["id"]]["parent_face"] == "top"
    sim = json.loads((out / "simulation.json").read_bytes())
    assert sim["report"]["status"] == "completed"
    positions = []
    for receipt, target in zip(sim["report"]["receipts"], [64, 0, -64, 0], strict=True):
        obs = receipt["observations"]
        assert abs(obs["body:part_0:x_mm"]) < 1e-9
        assert abs(obs["body:part_1:x_mm"] - target) < 0.15
        assert receipt["status"] == "completed" and receipt["dwell_s"] >= 0.199
        positions.append(obs["body:part_1:x_mm"])
    frame = json.loads((out / "frame.json").read_bytes())
    assert frame["complete"] and frame["state"]["assembly_sha256"] == cad["assembly_sha256"]
    return dict(brief=BRIEF, assembly_sha256=cad["assembly_sha256"], engine=sim["engine"],
                mass_kg=cad["mass_kg"], observed_x_mm=positions, pocket=carriage["features"][0],
                seconds=sim["report"]["feedback"]["time_s"],
                feature_attempts=frame["state"]["attempts"])


def main() -> None:
    """Run without a web server, native model process or network access."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("gguf", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--interrupt", action="store_true")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    requests: list[str] = []
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        context = browser.new_context(offline=True, service_workers="block",
                                      viewport={"width": 1440, "height": 1024})
        context.on("request", lambda r: requests.append(r.url))
        page = context.new_page()
        page.on("pageerror", lambda e: errors.append(str(e)))
        exercise(page, args.html.resolve(), args.gguf.resolve(), args.output, args.interrupt)
        version = browser.version
        browser.close()
    assert not errors, errors
    external = [r for r in requests if not (r.startswith("blob:") or
                r.split("#")[0] == args.html.resolve().as_uri())]
    assert not external, external
    result = verify(args.output)
    with args.gguf.open("rb") as f:
        result.update(model_sha256=hashlib.file_digest(f, "sha256").hexdigest(),
                      chromium=version, offline=True, external_requests=external,
                      interrupted=args.interrupt, reloaded_without_model=True)
    (args.output / "results.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
