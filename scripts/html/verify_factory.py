"""Compare complete virtual production traces on native, Node and offline Chromium."""
from __future__ import annotations

import json
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from typing import Any

from playwright.sync_api import sync_playwright
from forma_client.factory import compile_factory

ROOT = Path(__file__).resolve().parents[2]
PROJECTS = [ROOT / "fixtures/factory" / f"{name}.json" for name in ("mill", "warehouse")]


def requests() -> list[dict[str, Any]]:
    """Cover event boundaries, controls, retries, rejections and capacity changes."""
    cases = []
    for path in PROJECTS:
        project = json.loads(path.read_bytes())
        for tick in (0, 3, 4, 8, 12, 21, 26, 100):
            cases.append(dict(project=project, until=tick))
        hold = dict(id="hold", tick=1, expected_revision=0, change=dict(op="hold", resource="Forklift"))
        resume = dict(id="release", tick=30, expected_revision=1, change=dict(op="resume", resource="Forklift"))
        for inputs in ([hold], [hold, hold], [hold, resume], [hold, dict(resume, expected_revision=0)],
                       [hold, dict(hold, tick=3)], [hold, dict(resume, tick=0)]):
            cases.append(dict(project=project, until=100, inputs=inputs))
        cases.append(dict(project=dict(project, version=99), until=1))
        cases.append(dict(project=dict(project, resources=dict(project["resources"], Forklift=2)), until=22))
    return cases


def verify(bundle: Path, chromium: Path) -> None:
    """Build independently, check host parity, and exercise mobile save and recovery."""
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        copies = [Path(shutil.copy(path, root)) for path in PROJECTS]
        html = root / "factory.html"
        html.write_bytes(compile_factory(bundle, PROJECTS).encode())
        assert html.read_bytes() == compile_factory(bundle, copies).encode()
        modified = json.loads(copies[1].read_bytes())
        modified["resources"]["Forklift"] = 2
        copies[1].write_text(json.dumps(modified))
        assert html.read_bytes() != compile_factory(bundle, copies).encode()
        modified["resources"]["Forklift"] = 0
        copies[1].write_text(json.dumps(modified))
        try:
            compile_factory(bundle, copies)
        except ValueError as error:
            assert "CAPACITY" in str(error)
        else:
            raise AssertionError("A zero-capacity tool was accepted")
        inputs = requests()
        native = [json.loads(subprocess.check_output(
            [bundle / "bin/forma-service", "factory"], input=json.dumps(r).encode())) for r in inputs]
        for offset in (0, 16):
            assert native[offset + 8] == native[offset + 9]
            assert native[offset + 8]["snapshot"]["status"] == "waiting"
            assert native[offset + 10]["snapshot"]["status"] == "complete"
            assert [r["error"]["code"] for r in native[offset+11:offset+15]] == [
                "REVISION", "CONFLICT", "TIME", "SCHEMA"]
        code = """
        import {readFileSync} from 'node:fs';
        import init, {factory} from './forma_wasm.js';
        await init({module_or_path:readFileSync('forma_wasm_bg.wasm')});
        console.log(JSON.stringify(JSON.parse(readFileSync(0,'utf8')).map(r=>JSON.parse(factory(JSON.stringify(r))))));
        """
        result = subprocess.check_output(["node", "--input-type=module", "-e", code],
                                         input=json.dumps(inputs).encode(), cwd=bundle / "runtime/pkg")
        assert json.loads(result) == native
        with sync_playwright() as pw:
            browser = pw.chromium.launch(executable_path=str(chromium))
            page = browser.new_page(offline=True, has_touch=True, viewport={"width":390, "height":844})
            traffic = []
            page.on("request", lambda r: traffic.append(r.url) if r.url.startswith("http") else None)
            page.goto(html.as_uri())
            page.wait_for_selector("#run:enabled", timeout=10000)
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
            reports = page.evaluate("""async inputs=>{
              const {modules}=JSON.parse(document.querySelector('#payload').textContent);
              const bytes=s=>Uint8Array.from(atob(s),c=>c.charCodeAt(0));
              const mod=await import(URL.createObjectURL(new Blob([bytes(modules.glue)],{type:'text/javascript'})));
              await mod.default({module_or_path:bytes(modules.wasm)});
              return inputs.map(r=>JSON.parse(mod.factory(JSON.stringify(r))));
            }""", inputs)
            assert reports == native
            page.get_by_role("button", name="Hold Packing").click()
            page.select_option("#speed", "8")
            page.click("#run")
            page.wait_for_function("document.querySelector('#status').textContent==='WAITING'", timeout=6000)
            before = page.inner_text("#ledger")
            with page.expect_download() as download:
                page.click("#save")
            state = root / "state.json"
            download.value.save_as(state)
            page.reload()
            page.wait_for_selector("#run:enabled")
            page.set_input_files("#restore", state)
            page.wait_for_function("document.querySelector('#status').textContent==='WAITING'")
            assert before == page.inner_text("#ledger")
            page.get_by_role("button", name="Resume Packing").click()
            page.select_option("#speed", "8")
            page.click("#run")
            page.wait_for_function("document.querySelector('#status').textContent==='COMPLETE'", timeout=6000)
            assert page.inner_text("#progress") == "9 / 9 COMPLETE"
            page.set_viewport_size({"width":1280,"height":900})
            page.select_option("#project", "1")
            page.click("#step")
            assert page.inner_text("#clock") == "002"  # Last inbound order arrives before capacity frees.
            page.click("#step")
            assert page.inner_text("#clock") == "004"
            assert not traffic
            browser.close()
        print(f"PASS {len(native)} native / Node / Chromium requests, repeatable build, offline hold/save/reload/resume")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
