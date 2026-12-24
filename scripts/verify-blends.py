"""Drive the real offline Studio editor and compare native STEP output and bindings."""
from __future__ import annotations

import argparse
from importlib.util import find_spec
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from playwright.sync_api import Page, sync_playwright

ROOT = Path(__file__).resolve().parents[1] / "fixtures" / "blends178"
CASES = ("cubic-fork", "skew-notch", "skew-plinth", "rational-fork", "fork", "notch", "plinth", "cross-crest", "cross-valley", "terrace", "duo", "three-roofs", "tapered-l", "mixed", "pyramid", "boss", "variable", "bore", "junction", "corner", "rail",
         "oblique", "ring-chain", "rail-chain", "ridge", "valley",
         "network", "crown", "trough", "tee", "cross", "passage",
         "equal-tee", "equal-cross", "reentrant", "asymmetric", "loop", "split", "angled-tee")


def pick_upper_rim(page: Page) -> None:
    """Click the topmost highlighted circular edge in the actual 3D viewport."""
    canvas = page.locator("#wb-ink")
    x, y = canvas.evaluate("""canvas => {
        const {width:w,height:h}=canvas, d=canvas.getContext('2d').getImageData(0,0,w,h).data;
        for(let i=0;i<d.length;i+=4)
          if(d[i]===85 && d[i+1]===230 && d[i+2]===204 && d[i+3]>150)
            return [i/4%w*canvas.clientWidth/w,Math.floor(i/4/w)*canvas.clientHeight/h];
        throw Error('Missing circular edge overlay');
    }""")
    canvas.click(position={"x": x, "y": y})


def exercise(html: Path, native: Path, cases: tuple[str, ...] = CASES) -> dict[str, Any]:
    """Create every blend in Studio, test rollback, resize the boss and reopen."""
    assert not any(find_spec(k) for k in ("formacad", "opencad", "OCP", "cadquery"))
    with TemporaryDirectory() as tmp, sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        page = browser.new_page(offline=True, viewport={"width": 1540, "height": 960})
        page.set_default_timeout(90000)
        failures: list[str] = []
        page.on("pageerror", lambda e: failures.append(str(e)))
        page.on("request", lambda r: failures.append(r.url) if r.url.startswith(("http", "ws")) else None)
        page.on("websocket", lambda ws: failures.append(ws.url))
        page.goto(html.resolve().as_uri())
        page.wait_for_selector("#wb, #workbench")
        if not page.locator("#wb").count():
            page.click("#workbench")

        def load(path: Path) -> None:
            """Open a design through the normal file input."""
            page.click("#wb-new")
            page.set_input_files("#wb-file", path)
            page.wait_for_selector("#wb-tree [data-id], #wb-status.bad")
            assert not page.locator("#wb-status.bad").count(), page.inner_text("#wb-status")

        def download(button: str, path: str) -> Path:
            """Save an editor download to a private temporary directory."""
            with page.expect_download() as event:
                page.click("#wb-" + button)
            output = Path(tmp) / path
            event.value.save_as(output)
            return output

        def apply() -> None:
            """Commit a valid edit and check the transaction result."""
            page.click("#wb-apply")
            assert not page.locator("#wb-status.bad").count(), page.inner_text("#wb-status")

        def key(path: Path) -> str:
            """Extract the persistent target from a saved feature."""
            return json.loads(path.read_text())["nodes"][-1]["feature"]["edge_ref"]

        def refs(path: Path) -> list[str]:
            """Collect every persistent fillet target in history order."""
            return [node["feature"]["edge_ref"] for node in json.loads(path.read_text())["nodes"]
                    if node["feature"]["kind"] == "fillet"]

        rows = []
        for name in cases:
            doc = json.loads((ROOT / f"{name}.json").read_text())
            chain = []
            while doc["nodes"][-1]["feature"]["kind"] == "fillet":
                chain.append(doc["nodes"].pop()["feature"])
            source = Path(tmp) / f"{name}.json"
            source.write_text(json.dumps(doc))
            load(source)
            for feature in reversed(chain):
                page.locator(".wb-ribbon").get_by_role("button", name="Fillet", exact=True).click()
                if name == "boss":
                    pick_upper_rim(page)
                else:
                    page.select_option("#wb-blend-pick", str(feature["corner"]))
                assert int(page.input_value('[data-field="/feature/corner"]')) == feature["corner"], name
                page.fill('[data-field="/feature/radius"]', str(feature["radius"]))
                if "network_radii" in feature:
                    page.check("#wb-variable")
                    if name in ("rational-fork", "cubic-fork"):
                        page.check("#wb-fork-arms")
                    # Populate the whole law through Studio's number inputs.
                    # Bubble once so a 100-field network needs one redraw.
                    page.eval_on_selector_all('[data-field^="/feature/network_radii/"]', """(fields,law)=>{
                        if(fields.length!==law.edges.length+law.vertices.length) throw Error("missing control");
                        fields.forEach((input,i)=>{
                            const [, , ,group,index]=input.dataset.field.split('/');
                            input.value=law[group][index];
                            input.dispatchEvent(new Event("input",{bubbles:i===fields.length-1}));
                        });
                    }""", feature["network_radii"])
                if "end_radius" in feature:
                    page.check("#wb-variable")
                    page.fill('[data-field="/feature/end_radius"]', str(feature["end_radius"]))
                if "lower_rim_radius" in feature:
                    page.check("#wb-split-rims")
                    page.fill('[data-field="/feature/lower_rim_radius"]', str(feature["lower_rim_radius"]))
                if "axial_radii" in feature:
                    page.check("#wb-custom-uprights")
                    for i, radius in enumerate(feature["axial_radii"]):
                        page.fill(f'[data-field="/feature/axial_radii/{i}"]', str(radius))
                apply()
            step = download("step", f"{name}.step").read_bytes()
            assert step == (native / f"{name}.step").read_bytes(), name
            saved = download("save", f"{name}-saved.json")
            target = key(saved)
            assert refs(saved) == refs(native / f"{name}.json"), name
            load(saved)
            assert download("step", "again.step").read_bytes() == step
            rows.append(dict(case=name, edge_ref=target, fillets=len(chain), native_step_bytes_match=True, reopened=True))
            if name in ("mixed", "pyramid", "tapered-l"):
                law = chain[0]["network_radii"]
                for group, values in law.items():
                    for i, radius in enumerate(values):
                        selector = f'[data-field="/feature/network_radii/{group}/{i}"]'
                        assert float(page.input_value(selector)) == radius
                rev = page.inner_text("#wb-rev")
                edge = '[data-field="/feature/network_radii/edges/0"]'
                page.fill(edge, "80")
                page.click("#wb-apply")
                assert "Network edge 1" in page.inner_text("#wb-status.bad")
                assert page.inner_text("#wb-rev") == rev
                assert download("step", "rejected.step").read_bytes() == step
                page.fill(edge, str(law["edges"][0]+.1))
                apply()
                updated = download("step", "recovered.step").read_bytes()
                assert updated != step
                page.click("#wb-undo")
                assert download("step", "undo.step").read_bytes() == step
                page.click("#wb-redo")
                assert download("step", "redo.step").read_bytes() == updated
            if name == "tapered-l":
                page.fill('[data-field="/feature/network_radii/edges/13"]', "1.3")
                apply()
                page.fill('[data-field="/feature/network_radii/vertices/4"]', "1.4")
                apply()
                page.click('#wb-tree [data-id="3"]')
                page.fill('[data-field="/feature/height"]', "18")
                apply()
                revised = download("step", "resized-loft.step").read_bytes()
                design = download("save", "resized-loft.json")
                assert key(design) == target
                load(design)
                assert download("step", "restored-loft.step").read_bytes() == revised
            if name == "boss":
                rev = page.inner_text("#wb-rev")
                page.fill('[data-field="/feature/radius"]', "13")
                page.click("#wb-apply")
                assert "Edge 100001" in page.inner_text("#wb-status.bad")
                assert page.inner_text("#wb-rev") == rev
                assert download("step", "rejected.step").read_bytes() == step
                page.fill('[data-field="/feature/radius"]', "4")
                apply()
                page.click("#wb-undo")
                assert download("step", "undo.step").read_bytes() == step
                page.click("#wb-redo")
                assert download("step", "redo.step").read_bytes() != step
                page.click('#wb-tree [data-id="1"]')
                page.fill('[data-field="/feature/radius"]', "23")
                apply()
                assert key(download("save", "resized.json")) == target
        version = browser.version
        browser.close()
        assert not failures, failures
        return dict(chromium=version, network_attempts=0, page_errors=0, viewport_pick="boss" in cases,
                    atomic_rejection=bool({"boss", "tapered-l", "pyramid", "mixed"}.intersection(cases)),
                    undo_redo=bool({"boss", "tapered-l", "pyramid", "mixed"}.intersection(cases)),
                    resized=bool({"boss", "tapered-l"}.intersection(cases)), cases=rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("native", type=Path)
    parser.add_argument("--batch-size", type=int, default=len(CASES),
                        help="Start a fresh offline Chromium process after this many designs")
    args = parser.parse_args()
    if args.batch_size < 1:
        parser.error("--batch-size must be positive")
    if not __debug__:
        raise ValueError("Run with assertions enabled")
    reports = [exercise(args.html, args.native, CASES[i:i+args.batch_size])
               for i in range(0, len(CASES), args.batch_size)]
    summary = reports[0].copy()
    summary["browser_sessions"] = len(reports)
    for field in ("viewport_pick", "atomic_rejection", "undo_redo", "resized"):
        summary[field] = any(report[field] for report in reports)
    summary["cases"] = [row for report in reports for row in report["cases"]]
    assert tuple(row["case"] for row in summary["cases"]) == CASES
    print(json.dumps(summary, indent=2))
