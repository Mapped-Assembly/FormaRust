"""Check native sweep reports through the same offline and hosted inspection controls."""
from __future__ import annotations

import argparse
import json
import math
import os
import re
import subprocess
import tempfile
from pathlib import Path
from typing import Any

from playwright.sync_api import Browser, Page, expect, sync_playwright

ROOT = Path(__file__).resolve().parents[2]
SERVICE = Path(os.getenv("FORMA_NATIVE_BIN", ROOT / "target/debug/forma-service")).resolve()
MESH = ROOT / "fixtures/non-penetration"
BOUNDS = json.loads((MESH / "replay-policy.json").read_bytes())["absolute"]
Json = dict[str, Any]


def native(path: Path) -> Json:
    """Obtain the Rust reference, including structured evidence from rejected commands."""
    run = subprocess.run([SERVICE, "verify-sweep"], input=path.read_bytes(),
                         capture_output=True, timeout=60)
    assert run.stdout, run.stderr.decode()
    result = json.loads(run.stdout)
    assert (run.returncode == 0) == result["path_verified"], (path, run.stderr)
    return result


def compare(expected: Any, actual: Any, key: str = "") -> None:
    """Apply the replay bounds to geometry and fractions only. IDs and work stay exact."""
    if isinstance(expected, dict):
        assert isinstance(actual, dict) and actual.keys() == expected.keys(), (key, actual)
        for field, value in expected.items():
            compare(value, actual[field], field)
    elif isinstance(expected, list):
        assert isinstance(actual, list) and len(actual) == len(expected), (key, actual)
        for left, right in zip(expected, actual):
            compare(left, right, key)
    elif isinstance(expected, float):
        unit = "mm" if key.endswith("_mm") else "fraction"
        assert type(actual) in (int, float) and math.isclose(
            expected, actual, rel_tol=0, abs_tol=BOUNDS[unit]), (key, expected, actual)
    else:
        assert type(expected) is type(actual) and actual == expected, (key, expected, actual)


def download(page: Page) -> Json:
    """Read the report a reviewer obtains through the visible export button."""
    with page.expect_download() as pending:
        page.locator("#report-json").click()
    return json.loads(pending.value.path().read_bytes())


def inspect(page: Page, trial: Path, report: Json) -> None:
    """Check labels, exact witness coordinates and the authored direction of each pair."""
    loc = page.locator
    expect(loc("#decision")).to_have_text(re.compile(report["decision"], re.I), timeout=30000)
    expect(loc("#interval")).to_be_visible()
    if report["reason"]:
        expect(loc("#reason")).to_have_attribute("data-reason", report["reason"])
        assert loc("#reason").inner_text().strip()
    if report["decision"] == "unresolved":
        expect(loc("#focus")).to_be_disabled()
        expect(loc("#pair-heading")).to_contain_text("Unresolved")
        assert not loc("#gap").get_attribute("data-mm")
        assert not loc("#surface-a").get_attribute("data-point-mm")
        assert not loc("#surface-b").get_attribute("data-point-mm")
    if report["decision"] == "verified":
        expect(loc("#pair-heading")).to_contain_text("endpoint")
        expect(loc("#pose")).to_have_text("Verified endpoint")
    if report["decision"] != "blocked":
        # A static fit at an endpoint cannot establish a limiting time bracket.
        assert not loc("#interval").get_attribute("data-hi")
        return
    rules = json.loads(trial.read_bytes())["scene"]["non_penetration"]["rules"]
    rule = next(r for r in rules if r["id"] == report["rule_id"])
    # Consecutive inputs can both block. Wait for the actual input to replace its predecessor.
    expect(loc("#surface-a")).to_contain_text(rule["a"]["surface_id"], timeout=30000)
    for attr, value in zip(("lo", "hi"), report["bracket"]):
        compare(value, float(loc("#interval").get_attribute(f"data-{attr}")), "bracket")
    witness = report["witness"]
    for field, key in (("gap", "gap_mm"), ("required", "required_gap_mm")):
        expect(loc("#" + field)).to_be_visible()
        compare(witness[key], float(loc("#" + field).get_attribute("data-mm")), key)
    # Lexical surface_ids order can be the opposite of authored A/B order.
    for side in ("a", "b"):
        button = loc("#surface-" + side)
        expect(button).to_contain_text(rule[side]["surface_id"])
        expect(button).to_contain_text(witness[f"{side}_feature"])
        key = f"point_{side}_mm"
        compare(witness[key], json.loads(button.get_attribute("data-point-mm")), key)
        coords = [float(v) for v in button.locator("code").inner_text().split()]
        assert len(coords) == 3 and all(abs(x-y) <= 0.000051 for x, y in zip(coords, witness[key]))
        button.click()
        expect(loc("#picked")).to_have_text(rule[side]["surface_id"])
    loc("#focus").click()
    loc("#fit").click()


def exported_panel(browser: Browser, studio: Page, trial: Path, expected: Json, backend: str) -> Json:
    """Export the open assembly and reopen it in a fresh disconnected context."""
    with studio.expect_download(timeout=90000) as pending:
        studio.locator("#export-html").click()
    with tempfile.TemporaryDirectory() as folder:
        html = Path(folder) / "export.html"
        pending.value.save_as(html)
        fresh = browser.new_page(offline=True)
        errors: list[str] = []
        fresh.on("pageerror", lambda error: errors.append(str(error)))
        fresh.on("request", lambda r: errors.append(r.url) if r.url.startswith(("http:", "https:")) else None)
        try:
            fresh.goto(html.as_uri())
            assert not fresh.evaluate("navigator.onLine")
            inspect(fresh, trial, expected)
            expect(fresh.locator("#overlay")).to_have_attribute("data-renderer", backend)
            result = download(fresh)
            compare(expected, result)
            assert not errors, errors
            return result
        finally:
            fresh.close()


def stale_input(page: Page, trial: Path) -> None:
    """A stale scene revision must invalidate the previous downloadable result."""
    value = json.loads(trial.read_bytes())
    value["request"]["scene_revision"] += 1
    page.locator("#open-file").set_input_files(dict(
        name="stale.json", mimeType="application/json", buffer=json.dumps(value).encode()))
    expect(page.locator("#error")).to_be_visible()
    expect(page.locator("#report-json")).to_be_disabled()


def exercise(browser: Browser, url: str, layout: str, backend: str, cases: dict[Path, Json],
             output: Path) -> None:
    """Load local data through the UI and check that display changes preserve the decision."""
    offline = layout != "hosted"
    tag = f"{layout}-{backend}"
    page = browser.new_page(offline=offline, viewport={"width": 1360, "height": 860})
    errors: list[str] = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.on("request", lambda r: errors.append(r.url) if r.url.startswith(("http:", "https:"))
            and (offline or not r.url.startswith(url + "/")) else None)
    page.set_default_timeout(30000)
    records: Json = {}
    try:
        page.goto(url)
        if offline:
            assert not page.evaluate("navigator.onLine")
        if layout != "standalone":
            page.locator("#clearance").click()
        overlay = page.locator("#overlay")
        expect(overlay).to_have_attribute("data-renderer", backend, timeout=30000)
        for trial, reference in cases.items():
            if trial.name != "rotating-plate.json":
                page.locator("#open-file").set_input_files(trial)
                expect(page.locator("#case option:checked")).to_have_text(trial.name)
            inspect(page, trial, reference)
            expect(overlay).to_have_attribute("data-renderer", backend)
            if trial.stem in ("rotating-plate", "panel"):
                page.screenshot(path=output / f"{tag}-{trial.stem}.png")
            if trial.stem == "panel":
                if layout == "studio":
                    records["reopened-export"] = exported_panel(browser, page, trial, reference, backend)
                # Scrubbing is diagnostic and must not replace the original sweep report.
                scrub = page.locator("#scrub")
                scrub.press("Home")
                expect(page.locator("#pose")).to_have_text("Verified prefix")
                start = overlay.screenshot()
                scrub.press("End")
                expect(page.locator("#pose")).to_have_text("Unverified sample")
                assert overlay.screenshot() != start, "Scrubbing did not change the rendered assembly"
                page.locator("#safe-pose").click()
                expect(page.locator("#pose")).to_have_text("Verified prefix")
                page.locator("#sample").click()
                expect(page.locator("#pose")).to_have_text("Blocked witness")
            records[trial.stem] = download(page)
            compare(reference, records[trial.stem])
            print(tag, trial.stem, reference["decision"], flush=True)
        panel = next(path for path in cases if path.stem == "panel")
        if backend == "webgl2":
            page.locator("#open-file").set_input_files(panel)
            inspect(page, panel, cases[panel])
            page.locator("#mesh").evaluate("""c => c.getContext('webgl2')
                .getExtension('WEBGL_lose_context').loseContext()""")
            expect(overlay).to_have_attribute("data-renderer", "software")
            expect(page.locator("#renderer")).to_have_text("Software")
            assert overlay.evaluate("""c => {
                const pixels = c.getContext('2d').getImageData(0,0,c.width,c.height).data;
                let count = 0;
                for (let i = 3; i < pixels.length; i += 4) if (pixels[i]) count++;
                return count;
            }""") > 5000
            records["after-context-loss"] = download(page)
            compare(cases[panel], records["after-context-loss"])
        if layout == "standalone" and backend == "software":
            page.set_viewport_size({"width": 390, "height": 844})
            page.locator("#open-file").set_input_files(panel)
            inspect(page, panel, cases[panel])
            page.locator("#fit").scroll_into_view_if_needed()
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth + 1")
            assert page.locator("#shell").evaluate("e => e.scrollWidth <= e.clientWidth + 1")
            page.screenshot(path=output / "mobile.png", full_page=True)
            compare(cases[panel], download(page))
        stale_input(page, panel)
        if layout != "standalone":
            page.locator("#leave").click()
            expect(overlay).not_to_be_visible()
            expect(page.locator("#clearance")).to_be_visible()
        if layout == "studio" and backend == "software":
            page.locator("#workbench").click()
            page.locator("#wb-linkage").click()
            expect(page.locator("#wb-tree [data-id]").first).to_be_visible()
            tree = page.locator("#wb-tree").inner_text()
            previous = page.locator("#wb-report").inner_text()
            page.locator("#wb-clearance").click()
            expect(page.locator("#decision")).to_have_text("Blocked")
            page.locator("#leave").click()
            expect(overlay).not_to_be_visible()
            assert tree == page.locator("#wb-tree").inner_text()
            assert previous == page.locator("#wb-report").inner_text()
        assert not errors, errors
    except Exception:
        page.screenshot(path=output / f"{tag}-failure.png")
        print(tag, errors, flush=True)
        raise
    finally:
        (output / f"{tag}.json").write_text(json.dumps(records, indent=2) + "\n")
        page.close()


def hosted(browser: Browser, cases: dict[Path, Json], output: Path) -> None:
    """Check actual loopback routes, MIME types and CSP without requesting an LLM."""
    with tempfile.TemporaryDirectory() as workspace:
        command = [SERVICE, "studio", workspace, "8080", "test", "0", ROOT / "bindings/browser"]
        with subprocess.Popen(command, stdout=subprocess.PIPE, text=True) as server:
            try:
                assert server.stdout
                line = server.stdout.readline()
                assert line.startswith("Forma Studio  http://127.0.0.1:"), line
                exercise(browser, line.split()[-1], "hosted", "software", cases, output)
            finally:
                server.terminate()
                server.wait(timeout=10)


def main() -> None:
    """Exercise both render paths on the initial assembly and all panel permutations."""
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("studio", "standalone", "panel", "output"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--aegis", type=Path, help="Source-face inputs from the replay_inputs regression")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    paths = [MESH / "rotating-plate.json"]
    for name in ("panel", "panel-renamed"):
        paths.extend(args.panel / f"{name}{suffix}.json" for suffix in ("", "-clear", "-unresolved"))
    expected = ["blocked"] + ["blocked", "verified", "unresolved"] * 2
    if args.aegis:
        paths.extend(args.aegis / f"pilot-{number}.json" for number in ("01", "02"))
        expected.extend(["blocked", "blocked"])
    cases = {path: native(path) for path in paths}
    assert [r["decision"] for r in cases.values()] == expected
    with sync_playwright() as pw:
        for backend, flag in (("webgl2", "--enable-unsafe-swiftshader"), ("software", "--disable-webgl")):
            browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM") or os.getenv("CHROME_PATH"),
                                         args=[flag])
            try:
                for layout in ("standalone", "studio"):
                    exercise(browser, getattr(args, layout).resolve().as_uri(), layout, backend, cases, args.output)
                if backend == "software":
                    hosted(browser, dict(list(cases.items())[:2]), args.output)
            finally:
                browser.close()


if __name__ == "__main__":
    main()
