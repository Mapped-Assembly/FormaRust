"""Exercise offline export and fault gating against the installed native service."""
import hashlib
import json
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from playwright.sync_api import sync_playwright
from build import compile_html

ROOT = Path(__file__).resolve().parents[2]


def blocked(source: Path, dest: Path) -> None:
    """Place a fixed wall 10 mm ahead of the feed carriage and update all pins."""
    shutil.copytree(source, dest)
    model = dest / "model.xml"
    model.write_text(model.read_text().replace(
        "<worldbody>", '<worldbody><geom name="wall" type="box" pos=".5 .06 .3" size=".1 .01 .1"/>'))
    path = dest / "configuration.json"
    cfg = json.loads(path.read_bytes())
    cfg["artifacts"][0]["sha256"] = hashlib.sha256(model.read_bytes()).hexdigest()
    path.write_text(json.dumps(cfg, sort_keys=True, separators=(",", ":")))
    pin = hashlib.sha256(path.read_bytes()).hexdigest()
    for filename in ("machine-package.json", "task.json"):
        path = dest / filename
        data = json.loads(path.read_bytes())
        data.get("adapter", data)["configuration_sha256"] = pin
        path.write_text(json.dumps(data))


def check(result: dict[str, Any], index: int) -> None:
    """Require independent outcomes, including suppression of the return action."""
    assert result["engine_version"] == "4.1.0"
    expected = [["index", "transfer", "return"], ["index"], ["move"]][index]
    assert [r["action_id"] for r in result["receipts"]] == expected, result
    assert result["status"] == ("faulted" if index == 1 else "completed")
    if index == 1:
        assert result["feedback"]["positions"]["feed"] < 12
        assert result["feedback"]["observations"]["max_penetration_mm"] > 0
    elif index == 0:
        assert result["receipts"][1]["observations"]["body:transfer:y_mm"] >= 69
    else:
        assert abs(result["feedback"]["positions"]["slide"] - 40) < .1


def verify(bundle: Path, validator: Path, browser: Path, out: Path) -> None:
    """Build twice and compare native and offline browser receipts and positions."""
    out.mkdir(exist_ok=True, parents=True)
    html = out / "Forma-Workcell.html"
    evidence = {}
    differences = []
    with TemporaryDirectory() as tmp, sync_playwright() as pw:
        root = Path(tmp)
        projects = [ROOT / "fixtures/indexing-cell", root / "blocked-transfer", ROOT / "fixtures/runtime-slide"]
        blocked(projects[0], projects[1])
        html.write_text(compile_html(bundle, validator, projects))
        copies = [shutil.copytree(p, root / "clean" / p.name) for p in projects]
        assert html.read_text() == compile_html(bundle, validator, copies)
        (copies[0] / "model.xml").unlink()
        try:
            compile_html(bundle, validator, copies)
        except ValueError as exc:
            assert "model.xml" in str(exc)
        else:
            raise AssertionError("missing model accepted")
        chrome = pw.chromium.launch(executable_path=str(browser))
        page = chrome.new_page(offline=True, viewport={"width": 390, "height": 844}, has_touch=True)
        requests = []
        page.on("request", lambda req: requests.append(req.url) if req.url.startswith("http") else None)
        page.goto(html.resolve().as_uri())
        page.wait_for_selector("#run:enabled", timeout=10000)
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        page.click("#run")
        page.click("#pause")
        t = page.evaluate("report.feedback.time_s")
        page.wait_for_timeout(100)
        assert page.evaluate("report.feedback.time_s") == t
        for i, project in enumerate(projects):
            native = json.loads(subprocess.run([bundle / "bin/forma-service", "execute",
                project / "machine-package.json", project / "task.json"], capture_output=True, timeout=20).stdout)
            check(native, i)
            if i:
                page.select_option("#cases", str(i))
            page.click("#run")
            page.wait_for_function("['completed','faulted'].includes(window.report?.status)", timeout=15000)
            web = page.evaluate("report")
            check(web, i)
            print(native["feedback"]["positions"],web["feedback"]["positions"],native["feedback"]["time_s"],web["feedback"]["time_s"],flush=True)
            for a, b in zip(native["receipts"] + [native["feedback"]], web["receipts"] + [web["feedback"]], strict=True):
                assert a["positions"].keys() == b["positions"].keys()
                for axis, value in a["positions"].items():
                    delta = abs(value - b["positions"][axis])
                    if not delta < .2:
                        differences.append(dict(project=project.name, axis=axis, delta=delta, limit=.2))
                assert abs(a["time_s"] - b["time_s"]) < .0021
            evidence[project.name] = {"native": native, "browser": web}
            print(project.name, web["status"], web["feedback"]["positions"], flush=True)
            page.click("#reset")
            page.wait_for_selector("#run:enabled")
            assert page.evaluate("report.feedback.time_s === 0 && report.receipts.length === 0")
        assert not requests
        chrome.close()
    evidence["differences"] = differences
    evidence["html_sha256"] = hashlib.sha256(html.read_bytes()).hexdigest()
    (out / "results.json").write_text(json.dumps(evidence, indent=2))
    if differences:
        raise SystemExit(f"Parity failure: {differences}")


if __name__ == "__main__":
    verify(*(Path(arg).resolve() for arg in sys.argv[1:]))
