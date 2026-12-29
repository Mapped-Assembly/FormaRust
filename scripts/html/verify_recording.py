"""Qualify installed reference runs and their recorded-only HTML export offline."""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import shutil
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from playwright.sync_api import Page

Json = dict[str, Any]
HTML = "FormaRust-Evidence.html"


def sha(data: bytes) -> str:
    """Return the content pin used by the Rust exporter."""
    return hashlib.sha256(data).hexdigest()


def check_outcomes(output: Path, record: Json) -> None:
    """Compare recorded verdicts directly to the authoritative installed outputs."""
    projects = {p["id"]: p["trials"] for p in record["projects"]}
    assert {k: len(v) for k, v in projects.items()} == {"transfer": 9, "assembly": 2, "moisture": 6}
    for trial in projects["transfer"]:
        report = json.loads((output / "physical" / trial["id"] / "report.json").read_bytes())
        jobs = report["transfer_evidence"]["jobs"]
        observed = {e["id"]: e["verdict"] for e in trial["entities"]}
        assert observed == {r["entity"]: r["verdict"] for r in jobs.values()}
        for entity in trial["entities"]:
            details = entity["details"]
            assert details["proof"] == jobs[details["audit"]["job"]]
            assert details["events"] == [
                e
                for e in report["factory"]["ledger"]["history"]["events"]
                if e["action"]["id"] == entity["id"]
            ]
    for trial in projects["assembly"]:
        report = json.loads((output / "assembly" / trial["id"] / "report.json").read_bytes())
        for entity in trial["entities"]:
            assert entity["verdict"] == report["status"]
            assert entity["details"]["ranges"] == report["ranges"]
    study = json.loads((output / "retention/retention.json").read_bytes())
    cases = {case["id"]: case for case in study["result"]["scenarios"]}
    for trial in projects["moisture"]:
        (entity,) = trial["entities"]
        if trial["id"] == "uncovered":
            assert entity["verdict"] == "reference"
            assert all(
                entity["details"]["totals"] == c["summary"]["uncovered"] for c in cases.values()
            )
        else:
            summary = cases[trial["id"]]["summary"]
            assert entity["verdict"] == summary["status"]
            assert entity["details"]["comparison"] == summary


def installed(bundle: Path, python: Path, output: Path) -> None:
    """Run only packaged code and challenge the Rust exporter before publication."""
    binary = bundle / "bin/forma-service"
    with TemporaryDirectory() as tmp:
        work = Path(tmp)
        env = {"PATH": str(work), "HOME": tmp, "LC_ALL": "C.UTF-8"}
        subprocess.run(
            [python, "-I", "-S", bundle / "scripts/run-reference-projects.py", output],
            cwd=work,
            env=env,
            check=True,
            timeout=900,
        )
        raw = (output / "recording.json").read_bytes()
        digest = (output / "recording.sha256").read_text().strip()
        assert digest == sha(raw)
        record = json.loads(raw)
        assert record["service_sha256"] == sha(binary.read_bytes())
        assert record["revision"] == os.environ.get("GITHUB_SHA", record["revision"])
        check_outcomes(output, record)

        def export(
            data: bytes, path: Path, pin: str = digest
        ) -> subprocess.CompletedProcess[bytes]:
            """Invoke the installed CLI with no Python, shell or checkout on PATH."""
            (work / "input.json").write_bytes(data)
            return subprocess.run(
                [binary, "live", "html", "--replay", "input.json", pin, path],
                check=False,
                env=env,
                cwd=work,
                capture_output=True,
                timeout=60,
            )

        first = export(raw, output / HTML)
        assert first.returncode == 0, first.stderr
        manifest = json.loads(first.stdout)
        assert manifest["record_sha256"] == digest
        assert manifest["revision"] == record["revision"]
        assert manifest["modes"] == {"live": 0, "agent": 0, "recorded_replay": 1}
        (output / "export.json").write_bytes(first.stdout)
        again = export(raw, work / HTML)
        assert again.returncode == 0 and again.stdout == first.stdout
        assert (output / HTML).read_bytes() == (work / HTML).read_bytes()
        assert export(raw, output / HTML).returncode != 0
        # A changed result cannot be substituted under the verified run's pin.
        for project in record["projects"]:
            entity = next(
                e
                for trial in project["trials"]
                for e in trial["entities"]
                if e["verdict"] == "failed"
            )
            entity["verdict"] = "verified" if project["id"] == "transfer" else "passed"
            forged = json.dumps(
                record, ensure_ascii=False, sort_keys=True, separators=(",", ":")
            ).encode()
            rejected = export(forged, work / "forged.html")
            assert rejected.returncode and b"digest mismatch" in rejected.stderr
            assert not (work / "forged.html").exists()
            entity["verdict"] = "failed"
        other = raw.replace(record["service_sha256"].encode(), b"0" * 64)
        assert export(other, work / "foreign.html", sha(other)).returncode
        assert not (work / "foreign.html").exists()
        assert (output / HTML).read_bytes() == (work / HTML).read_bytes()
    # Keep inputs, reproduction commands and raw failures beside the portable file.
    for name in (
        "scripts",
        "fixtures/eco",
        "fixtures/production/locator",
        "fixtures/grasp-gantry",
        "fixtures/feedback-transfer",
    ):
        shutil.copytree(
            bundle / name, output / "project" / name, ignore=shutil.ignore_patterns("__pycache__")
        )
    shutil.copy2(bundle / "manifest.json", output / "project")
    print("Installed recording verified", digest, flush=True)


def inspect(page: Page, project: Json) -> int:
    """Inspect every entity and both panels, including unsuccessful outcomes."""
    page.select_option("#project", project["id"])
    count = 0
    for trial in project["trials"]:
        page.select_option("#trial-b", trial["id"])
        for entity in trial["entities"]:
            page.select_option("#entity", entity["id"])
            assert page.text_content("#verdict-b") == entity["verdict"]
            assert json.loads(page.text_content("#details-b")) == entity
            count += 1
    return count


def sweep(page: Page, project: Json) -> list[Json]:
    """Exercise real playback controls on a repeatable browser animation clock."""
    page.select_option("#project", project["id"])
    original = page.locator("#details-a,#details-b,#verdict-a,#verdict-b").all_text_contents()
    page.locator("#seek").fill("275")
    assert page.input_value("#seek") == "275"
    assert (
        page.locator("#details-a,#details-b,#verdict-a,#verdict-b").all_text_contents() == original
    )
    page.locator("#seek").fill("1000")
    results = []
    for camera in ("front", "iso"):
        page.select_option("#camera", camera)
        frame = sha(page.locator("#chart").evaluate("c => c.toDataURL()").encode())
        for fps in (15, 60):
            page.select_option("#fps", str(fps))
            for speed in (1, 8):
                page.select_option("#speed", str(speed))
                page.evaluate(
                    "() => { window.paints = 0; document.querySelector('#play').click() }"
                )
                page.clock.run_for(2000 // speed)
                assert 400 <= int(page.input_value("#seek")) <= 550
                assert (
                    page.locator("#details-a,#details-b,#verdict-a,#verdict-b").all_text_contents()
                    == original
                )
                page.clock.run_for(2000 // speed + 110)
                assert page.input_value("#seek") == "1000" and page.text_content("#play") == "Play"
                assert (
                    page.locator("#details-a,#details-b,#verdict-a,#verdict-b").all_text_contents()
                    == original
                )
                assert sha(page.locator("#chart").evaluate("c => c.toDataURL()").encode()) == frame
                results.append(
                    {
                        "project": project["id"],
                        "camera": camera,
                        "fps": fps,
                        "speed": speed,
                        "draws": page.evaluate("window.paints"),
                        "final_canvas_sha256": frame,
                    }
                )
    assert results[0]["final_canvas_sha256"] != results[4]["final_canvas_sha256"]
    for a, b in ((0, 2), (1, 3), (4, 6), (5, 7)):
        assert 1 < results[a]["draws"] < results[b]["draws"]
    return results


def browser(chromium: Path, output: Path) -> None:
    """Read the single file in an offline browser and verify all exported bytes."""
    from playwright.sync_api import sync_playwright

    raw = (output / "recording.json").read_bytes()
    record = json.loads(raw)
    assert sha(raw) == json.loads((output / "export.json").read_bytes())["record_sha256"]
    check_outcomes(output, record)
    errors: list[str] = []
    sweeps: list[Json] = []
    with TemporaryDirectory() as tmp, sync_playwright() as driver:
        target = Path(tmp) / HTML
        shutil.copyfile(output / HTML, target)
        engine = driver.chromium.launch(executable_path=str(chromium))
        page = engine.new_page(offline=True, viewport={"width": 1280, "height": 860})
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.on(
            "request", lambda r: errors.append(r.url) if not r.url.startswith("file:") else None
        )
        page.clock.install(time=1000)
        page.clock.pause_at(2000)
        page.add_init_script("""const clear = CanvasRenderingContext2D.prototype.clearRect;
          CanvasRenderingContext2D.prototype.clearRect = function(...args) {
            window.paints++; return clear.apply(this, args);
          };""")
        page.goto(target.as_uri())
        page.wait_for_selector("main:not([hidden])", state="attached")
        assert page.text_content("#mode") == "Recorded replay" and page.is_disabled("#live")
        assert page.text_content("#revision") == record["revision"]
        inspected = sum(inspect(page, project) for project in record["projects"])
        assert inspected == 102
        for project in record["projects"]:
            sweeps.extend(sweep(page, project))
        page.set_viewport_size({"width": 390, "height": 844})
        page.clock.run_for(100)
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        with page.expect_download() as download:
            page.locator("#download").dispatch_event("click")
        assert download.value.path().read_bytes() == raw
        source = target.read_bytes()
        bad = source.replace(base64.b64encode(raw), base64.b64encode(raw + b" "))
        assert bad != source
        target.write_bytes(bad)
        page.reload()
        page.wait_for_selector("#error:not([hidden])", state="attached")
        assert "digest mismatch" in page.inner_text("#error") and page.is_hidden("main")
        engine.close()
    assert not errors, errors
    results = {
        "inspected": inspected,
        "record_sha256": sha(raw),
        "offline": True,
        "playback": sweeps,
    }
    (output / "browser.json").write_text(json.dumps(results, indent=2) + "\n")
    print(f"Verified {inspected} entity views and {len(sweeps)} offline playback combinations")


def main() -> None:
    """Run the installed or browser half of the distribution check."""
    if not __debug__:
        raise RuntimeError("Assertions must be enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--installed", nargs=2, type=Path, metavar=("BUNDLE", "PYTHON"))
    mode.add_argument("--browser", type=Path)
    args = parser.parse_args()
    if args.installed:
        installed(args.installed[0].resolve(), args.installed[1].absolute(), args.output.resolve())
    else:
        browser(args.browser.resolve(), args.output.resolve())


if __name__ == "__main__":
    main()
