"""Prove native termination, zero-step offline restore and fresh physical branching."""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import shutil
import signal
import subprocess
import tempfile
from pathlib import Path
from time import perf_counter
from typing import Any

# Acceptance bounds fixed before either host runs. Positions in native axis
# units (degrees or mm), times in simulation seconds. Tick indices are exact.
POSITION_LIMIT = 0.2
TIME_LIMIT = 1e-8
HTML = "Forma-Resume.html"
ROOT = Path(__file__).resolve().parents[2]


def stage_build(dest: Path) -> None:
    """Stage only the modules used by the HTML exporter from a local Linux build."""
    from importlib.metadata import distribution
    from build import MODULES

    files = {}
    for path in [*MODULES.values(), "bin/forma-service"]:
        src = (ROOT / "target/debug/forma-service" if path.startswith("bin/") else
               ROOT / "bindings/browser" / path.removeprefix("runtime/"))
        (dest / path).parent.mkdir(parents=True, exist_ok=True)
        (dest / path).symlink_to(src)
        files[path] = hashlib.sha256(src.read_bytes()).hexdigest()
    engine = distribution("mujoco-core")
    for item in engine.files or []:
        if item.name.startswith("LICENSE") and "licenses" in item.parts:
            folder = dest / "licenses/mujoco"
            folder.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(item.locate(), folder / item.name)
    if not (dest / "licenses/mujoco/LICENSE").exists():
        raise ValueError("Missing MuJoCo license")
    version = json.loads((ROOT / "bindings/browser/node_modules/@mujoco/mujoco/package.json").read_bytes())["version"]
    runtime = dict(forma_revision="local-" + files["bin/forma-service"], native_mujoco=engine.version,
                   wasm_mujoco_package=version, wasm_sha256=files[MODULES["rust"]],
                   native_sha256=files["bin/forma-service"], files=files)
    (dest / "manifest.json").write_text(json.dumps(dict(runtime=runtime)))


def capture(bundle: Path, out: Path) -> None:
    """Run an uninterrupted reference and separately kill a live paused process."""
    from build import save_paused

    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        project = shutil.copytree(ROOT / "fixtures/indexing-cell", Path(tmp) / "indexing-cell")
        reference = json.loads(subprocess.check_output(
            [bundle / "bin/forma-service", "execute", project / "machine-package.json",
             project / "task.json"], timeout=30))
        assert reference["status"] == "completed"
        assert [r["action_id"] for r in reference["receipts"]] == ["index", "transfer", "return"]
        try:
            with save_paused(bundle, project, Path(tmp) / "invalid.html", 1):
                raise AssertionError("Exported without a completed receipt")
        except ValueError as exc:
            assert "Native save failed" in str(exc)
        with save_paused(bundle, project, out / HTML, 2) as proc:
            assert proc.poll() is None
            digest = hashlib.sha256((out / HTML).read_bytes()).hexdigest()
            proc.kill()
            killed = proc.wait(timeout=5)
            assert killed == -signal.SIGKILL
    assert not project.exists()
    result = dict(native=reference, killed=killed, html_sha256=digest)
    (out / "reference.json").write_text(json.dumps(result, indent=2))
    print(f"Native owner killed ({killed}), project removed, HTML SHA-256 {digest}", flush=True)


def compare(native: dict[str, Any], browser: dict[str, Any], dt: float) -> None:
    """Require equal action outcomes, times and actual motion at every boundary."""
    assert browser["engine_version"] == native["engine_version"] == "4.1.0"
    for key in ("status", "action_count", "action_index"):
        assert native[key] == browser[key]
    for a, b in zip(native["receipts"] + [native["feedback"]],
                    browser["receipts"] + [browser["feedback"]], strict=True):
        for key in ("action_id", "status"):
            assert a.get(key) == b.get(key)
        for key in ("time_s", "dwell_s"):
            assert abs(a.get(key, 0) - b.get(key, 0)) < TIME_LIMIT
        assert round(a["time_s"] / dt) == round(b["time_s"] / dt)
        assert a["positions"].keys() == b["positions"].keys()
        for axis, pos in a["positions"].items():
            assert abs(pos - b["positions"][axis]) < POSITION_LIMIT
        assert abs(a["observations"]["body:transfer:y_mm"] -
                   b["observations"]["body:transfer:y_mm"]) < POSITION_LIMIT


def verify(out: Path, chromium: str | None = None) -> None:
    """Only the exported file is visible as a page resource on the receiving host."""
    from playwright.sync_api import sync_playwright

    proof = json.loads((out / "reference.json").read_bytes())
    raw = (out / HTML).read_bytes()
    assert proof["killed"] == -signal.SIGKILL
    assert hashlib.sha256(raw).hexdigest() == proof["html_sha256"]
    html = raw.decode()
    payload = html.split('<script type="application/json" id="forma-data">', 1)[1].split("</script>", 1)[0]
    case = json.loads(payload)["cases"][0]
    job = json.loads(base64.b64decode(case["checkpoint"]))
    saved = job["simulation"]
    dt = saved["timestep_s"]
    assert saved["action_id"] == "transfer" and saved["action_index"] == 1
    assert saved["receipts"] == proof["native"]["receipts"][:1]
    assert abs(saved["remaining_dwell_s"] - .05) < TIME_LIMIT
    proof.update(size_bytes=len(raw), saved_tick=saved["tick"], remaining_dwell_s=saved["remaining_dwell_s"])
    with sync_playwright() as pw:
        for mode in ("resume", "load", "corrupt", "model", "clock", "runtime"):
            with tempfile.TemporaryDirectory() as tmp:
                path = Path(tmp) / HTML
                content = html
                if mode == "corrupt":
                    content = html.replace(case["checkpoint"], "AAAA")
                if mode == "model":
                    xml = case["files"]["model.xml"]
                    altered = base64.b64decode(xml).replace(b'kp="1000"', b'kp="1200"')
                    assert altered != base64.b64decode(xml)
                    content = html.replace(xml, base64.b64encode(altered).decode())
                if mode == "clock":
                    # Recompute the outer digest: still must fail Rust semantic checks.
                    changed = json.dumps(dict(job, simulation=dict(saved, tick=saved["tick"]+1))).encode()
                    content = html.replace(case["checkpoint"], base64.b64encode(changed).decode())
                    content = content.replace(case["manifest"]["checkpoint_sha256"], hashlib.sha256(changed).hexdigest())
                if mode == "runtime":
                    content = html.replace(case["manifest"]["runtime"]["forma_revision"], "other-revision")
                path.write_text(content)
                assert list(path.parent.iterdir()) == [path]
                browser = pw.chromium.launch(executable_path=chromium)
                proof["chromium"] = browser.version
                page = browser.new_page(offline=True, service_workers="block", viewport={"width":390,"height":844})
                page.set_default_timeout(15000)
                errors: list[str] = []
                page.on("pageerror", lambda exc: errors.append(str(exc)))
                page.on("request", lambda req: errors.append(req.url)
                        if req.url != path.as_uri() and not req.url.startswith("blob:") else None)
                start = perf_counter()
                page.goto(path.as_uri())
                page.wait_for_function("!document.querySelector('#run').disabled || document.querySelector('#status').textContent==='Unavailable'")
                elapsed = perf_counter() - start
                if mode in ("resume", "load"):
                    assert page.is_enabled("#run"), page.inner_text("#info")
                    assert page.inner_text("#run") == "Resume"
                    assert page.evaluate("document.documentElement.scrollWidth<=innerWidth")
                    paused = page.evaluate("report")
                    assert paused["status"] == "paused" and paused["steps_since_restore"] == 0
                    assert paused["tick"] == saved["tick"]
                    assert paused["feedback"]["time_s"] == saved["feedback"]["time_s"]
                    assert paused["action_index"] == 1 and paused["receipts"] == saved["receipts"]
                    page.wait_for_timeout(180)
                    assert page.evaluate("report") == paused
                    if mode == "load":
                        page.select_option("#axis", "feed")
                        page.locator("#force").fill("-5")
                    page.click("#run")
                    page.wait_for_function("['completed','faulted'].includes(report.status)")
                    end = page.evaluate("report")
                    assert end["tick"] == saved["tick"] + end["steps_since_restore"]
                    assert end["receipts"][0] == paused["receipts"][0]
                    if mode == "resume":
                        proof.update(restore_seconds=elapsed, paused=paused)
                        compare(proof["native"], end, dt)
                        remaining = end["receipts"][1]["time_s"] - paused["feedback"]["time_s"]
                        assert abs(remaining - saved["remaining_dwell_s"]) < TIME_LIMIT
                    else:
                        assert end["status"] == "faulted" and "timed out" in end["error"]
                        assert end["receipts"] == paused["receipts"]
                        assert end["feedback"]["observations"]["body:transfer:y_mm"] < 69
                    proof[mode] = end
                    print(mode, saved["tick"], end["tick"], end["status"], elapsed, flush=True)
                else:
                    assert page.is_disabled("#run") and page.evaluate("!window.report")
                    reason = page.inner_text("#info")
                    assert {"corrupt":"checkpoint","model":"model.xml","clock":"checkpoint",
                            "runtime":"checkpoint"}[mode] in reason, reason
                    proof[mode] = reason
                    print(mode, reason, flush=True)
                assert not errors, errors
                browser.close()
    (out / "resume-results.json").write_text(json.dumps(proof, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("capture", "verify", "both"))
    parser.add_argument("out", type=Path)
    parser.add_argument("--bundle", type=Path)
    parser.add_argument("--chromium")
    args = parser.parse_args()
    if args.mode != "verify":
        if args.bundle:
            capture(args.bundle.resolve(), args.out.resolve())
        else:
            with tempfile.TemporaryDirectory() as staging:
                stage_build(Path(staging))
                capture(Path(staging), args.out.resolve())
    if args.mode != "capture":
        verify(args.out.resolve(), args.chromium)
