"""Exercise portable jobs in separate offline browsers and a fresh native process."""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import shutil
import signal
import socket
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

from playwright.sync_api import Playwright, sync_playwright

from build import save_paused
from verify_resume import ROOT, compare, stage_build

MARK = '<script type="application/json" id="forma-data">'
BIN = ROOT / "target/debug/forma-service"
Json = dict[str, Any]


def native(*args: str | Path, reject: str = "") -> Json:
    """Use a fresh process for every command, auditing all model dispatches."""
    result = subprocess.run([BIN, "job", *args], capture_output=True, timeout=120, text=True)
    if reject:
        assert result.returncode and reject in result.stderr, result.stderr
        return {}
    assert result.returncode == 0, result.stderr
    return dict(json.loads(result.stdout), calls=[json.loads(s) for s in result.stderr.splitlines()])


def decode(path: Path) -> Json:
    """Read a checkpoint independently of both hosts."""
    html = path.read_text()
    assert html.count(MARK) == 1
    case = json.loads(html.split(MARK)[1].split("</script>")[0])["cases"][0]
    raw = base64.b64decode(case["checkpoint"])
    assert hashlib.sha256(raw).hexdigest() == case["manifest"]["checkpoint_sha256"]
    return json.loads(raw)


def browser(pw: Playwright, chromium: str | None, src: Path, dest: Path | None = None,
            answer: Json | None = None, steps: int = 0, complete: bool = False) -> str:
    """Transfer one file to a disposable profile with no network or persistent state."""
    job = decode(src)
    sim, turn = job["simulation"], job["guided"]
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / src.name
        shutil.copyfile(src, path)
        host = pw.chromium.launch(executable_path=chromium)
        try:
            page = host.new_page(offline=True, service_workers="block", has_touch=True,
                                 viewport={"width": 390, "height": 844})
            page.set_default_timeout(15000)
            errors: list[str] = []
            page.on("pageerror", lambda error: errors.append(str(error)))
            page.on("request", lambda r: errors.append(r.url)
                    if r.url != path.as_uri() and not r.url.startswith("blob:") else None)
            page.goto(path.as_uri())
            page.wait_for_function("window.report || document.querySelector('#status').textContent==='Unavailable'")
            assert page.evaluate("!navigator.onLine && navigator.maxTouchPoints > 0")
            assert page.evaluate("document.body.scrollWidth <= innerWidth")
            report = page.evaluate("window.report")
            assert report and report["steps_since_restore"] == 0, page.inner_text("#info")
            assert report["tick"] == sim["tick"] and report["receipts"] == sim["receipts"]
            assert job["job_id"] in page.inner_text("#jobId")
            assert page.inner_text("#revision") == f"CHECKPOINT R{job['revision']}"
            if turn["status"] == "completed":
                assert json.loads(page.text_content("#schema")) == turn["result"]
                assert not page.is_visible("#manual")
            else:
                assert json.loads(page.text_content("#schema")) == turn["next_action"]
                assert str(turn["remaining_attempts"]) + " attempt" in page.inner_text("#waiting")
            if answer:
                assert turn["next_action"]["task_id"] == "component/spacer"
                assert "12 mm" in page.inner_text("#finding")
                page.fill("#answer", json.dumps(answer))
                page.tap("#submit")
                assert page.inner_text("#action") == "component/cap", page.inner_text("#problem")
            for _ in range(steps):
                page.tap("#step")
            if complete:
                page.tap("#run")
                page.wait_for_function("report.status === 'completed'")
            if dest:
                with page.expect_download() as download:
                    page.tap("#save")
                download.value.save_as(dest)
                copy = decode(dest)
                assert copy["revision"] == job["revision"] + 1 and copy["job_id"] == job["job_id"]
                assert copy["simulation"]["tick"] == page.evaluate("report.tick")
                assert dest.stat().st_size < src.stat().st_size + 8192
            assert not errors, errors
            return host.version
        finally:
            host.close()


def negative_tests(src: Path, root: Path) -> None:
    """Corrupt individual fields, including cached results with a recomputed digest."""
    html = src.read_text()
    case = json.loads(html.split(MARK)[1].split("</script>")[0])["cases"][0]
    bad, dest = root / "bad.html", root / "bad.json"
    for key, message in [("registry", "Incompatible domain registry"),
                         ("cache", "differs from replay"), ("secret", "credentials"),
                         ("asset", "Incomplete project files"), ("malformed", "Incomplete portable data")]:
        job = decode(src)
        if key == "asset":
            prefix, rest = html.split(MARK)
            payload, suffix = rest.split("</script>", 1)
            doc = json.loads(payload)
            del doc["cases"][0]["files"]["model.xml"]
            content = prefix + MARK + json.dumps(doc) + "</script>" + suffix
        elif key == "malformed":
            content = html.split(MARK)[0] + MARK + "{"
        else:
            if key == "registry":
                job["registry_sha256"] = "0" * 64
            elif key == "secret":
                job["guided"]["apiKey"] = "test"
            else:
                job["guided"]["result"] = {"status": "completed"}
            raw = json.dumps(job).encode()
            content = html.replace(case["checkpoint"], base64.b64encode(raw).decode())
            content = content.replace(case["manifest"]["checkpoint_sha256"], hashlib.sha256(raw).hexdigest())
        bad.write_text(content)
        native("import", bad, dest, reject=message)
        assert not dest.exists()


def finish(dest: Path, port: int | None, model: str, expected: Json) -> Json:
    """Use a local model when requested, or the recorded cap reply for CI."""
    class Recorded(BaseHTTPRequestHandler):
        """Local model substitute for deterministic automation."""

        def do_POST(self) -> None:
            """Return only the final answer from the native trace."""
            self.rfile.read(int(self.headers["Content-Length"]))
            self.send_response(200)
            self.end_headers()
            reply = {"content": json.dumps(expected["accepted"][-1])}
            self.wfile.write(json.dumps({"choices": [{"message": reply}]}).encode())

    if port:
        return native("run", dest, str(port), model, "90")
    with ThreadingHTTPServer(("127.0.0.1", 0), Recorded) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            return native("run", dest, str(server.server_port), "recorded")
        finally:
            server.shutdown()


def verify(args: argparse.Namespace, root: Path) -> None:
    """Check the complete native, browser A, browser B, native path."""
    out = args.output
    out.mkdir(parents=True, exist_ok=True)
    first, a, b = [out / f"Forma-Job-r{i}.html" for i in range(3)]
    before = json.loads((args.trace / "failed.json").read_bytes())
    expected = json.loads((args.trace / "restored.json").read_bytes())
    assert before["remaining_attempts"] == 1
    with tempfile.TemporaryDirectory() as tmp:
        bundle = Path(tmp)
        stage_build(bundle)
        project = shutil.copytree(ROOT / "fixtures/indexing-cell", bundle / "indexing-cell")
        reference = json.loads(subprocess.check_output(
            [BIN, "execute", project / "machine-package.json", project / "task.json"], timeout=30))
        with save_paused(bundle, project, first, 2, args.trace / "failed.json") as owner:
            assert owner.poll() is None
            owner.kill()
            killed = owner.wait(timeout=5)
            assert killed == -signal.SIGKILL
    assert not project.exists()
    assert decode(first)["guided"] == before
    digest = hashlib.sha256(first.read_bytes()).hexdigest()
    with sync_playwright() as pw:
        version = browser(pw, args.chromium, first, a, expected["accepted"][-2], 1)
        browser(pw, args.chromium, a, b, steps=3)
        idle = root / "idle.html"
        browser(pw, args.chromium, b, idle)
        completed = root / "completed.html"
        browser(pw, args.chromium, b, completed, complete=True)
        browser(pw, args.chromium, completed)
        browser(pw, args.chromium, first)
        browser(pw, args.chromium, a)
    assert hashlib.sha256(first.read_bytes()).hexdigest() == digest
    copies = [decode(p) for p in (first, a, b)]
    assert [c["simulation"]["tick"] for c in copies] == [934, 944, 974]
    assert copies[1]["guided"] == copies[2]["guided"] == decode(idle)["guided"]
    assert decode(idle)["simulation"] == copies[2]["simulation"]
    growth = idle.stat().st_size - b.stat().st_size
    assert 0 < growth < 256, growth
    finished = native("import", completed, root / "finished.json")
    assert finished["report"]["status"] == "completed"
    assert finished["report"]["receipts"] == reference["receipts"]
    dest = root / "job.json"
    for path, copy in zip((first, a, b), copies, strict=True):
        opened = native("import", path, dest)
        assert opened["job"] == copy and opened["restored_tick"] == copy["simulation"]["tick"]
    sibling = root / "sibling.json"
    native("import", completed, sibling)
    native("import", idle, sibling, reject="--fork")
    saved = dest.read_bytes()
    native("import", a, dest, reject="--fork")
    fork = native("import", a, root / "fork.json", "--fork")["job"]
    assert fork["job_id"] != before["run_id"] and fork["guided"] == copies[1]["guided"]
    with socket.socket() as absent:
        absent.bind(("127.0.0.1", 0))
        native("run", dest, str(absent.getsockname()[1]), "missing", reject="Checkpoint unchanged")
    assert dest.read_bytes() == saved and native("show", dest)["job"] == copies[2]
    negative_tests(b, root)
    done = finish(dest, args.port, args.model, expected)
    assert [c["task"] for c in done["calls"]] == ["component/cap"]
    assert done["job"]["simulation"] == copies[2]["simulation"]
    turn = done["job"]["guided"]
    assert turn["status"] == "completed"
    assert {k: v for k, v in turn.items() if k != "continuation"} == {
        k: v for k, v in expected.items() if k != "continuation"}
    attempts = turn["continuation"]["state"]["attempts"]
    assert attempts[:-2] == before["continuation"]["state"]["attempts"]
    assert attempts[-2]["model"] == "manual"
    assert attempts[-2]["action_id"] == attempts[-3]["action_id"]
    assert len({a["submission_id"] for a in attempts}) == len(attempts)
    assert native("run", dest, "1", "missing")["calls"] == []
    final = native("simulate", dest)
    assert final["restored_tick"] == 974 and final["job"]["guided"] == turn
    assert native("show", dest)["job"] == final["job"]
    report = final["report"]
    compare(reference, dict(report, engine_version=final["engine_version"]), .002)
    assert report["receipts"] == reference["receipts"]
    assert report["feedback"] == reference["feedback"]
    proof = dict(job_id=before["run_id"], killed=killed, chromium=version,
                 viewport=[390, 844], touch=True, offline=True, idle_save_growth_bytes=growth,
                 files=[dict(name=p.name, sha256=hashlib.sha256(p.read_bytes()).hexdigest(),
                             bytes=p.stat().st_size, revision=c["revision"], tick=c["simulation"]["tick"],
                             pending=c["guided"]["next_action"]["task_id"],
                             remaining_attempts=c["guided"]["remaining_attempts"])
                        for p, c in zip((first, a, b), copies, strict=True)],
                 inference="live loopback" if args.port else "recorded CI answer",
                 dispatches=done["calls"], attempts=attempts, result=turn["result"],
                 restored_tick=final["restored_tick"], final_tick=final["job"]["simulation"]["tick"],
                 final_revision=final["job"]["revision"], engine=final["engine_version"],
                 receipts=report["receipts"], feedback=report["feedback"],
                 exact_receipts_and_feedback=True)
    (out / "roundtrip-results.json").write_text(json.dumps(proof, indent=2) + "\n")
    print(proof["files"], proof["dispatches"], proof["final_tick"], growth)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--chromium")
    parser.add_argument("--trace", type=Path, default=ROOT / "evidence/guided-assembly")
    parser.add_argument("--port", type=int, help="Use live inference on this loopback port")
    parser.add_argument("--model", default="qwen-local")
    with tempfile.TemporaryDirectory() as directory:
        verify(parser.parse_args(), Path(directory))
