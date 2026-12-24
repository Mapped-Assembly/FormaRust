"""Exercise the standalone guided handoff without network or a model."""
import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter

from playwright.sync_api import sync_playwright


def verify(html: Path, browser_path: str | None, assembly: bool = False, prose: bool = False,
           refine: bool = False, trace: Path | None = None) -> None:
    """Restore the interrupted live trace, reject a bad link, then accept manual input."""
    evidence = Path(__file__).resolve().parents[2] / "evidence/guided"
    assembly = assembly or prose or refine
    if assembly:
        evidence = evidence.with_name("guided-decomposition" if prose else "guided-assembly")
    if refine:
        evidence = evidence.with_name("guided-refinement")
    if trace is not None:
        evidence = trace
    before = json.loads((evidence / ("failed.json" if assembly else "before.json")).read_bytes())
    after = json.loads((evidence / ("restored.json" if assembly else "after.json")).read_bytes())
    answer = after["accepted"][-1]
    with sync_playwright() as playwright, TemporaryDirectory() as tmp:
        browser = playwright.chromium.launch(executable_path=browser_path)
        context = browser.new_context(offline=True)
        page = context.new_page()
        page.set_default_timeout(5000)
        errors: list[str] = []
        page.on("pageerror", lambda err: errors.append(str(err)))
        page.on("request", lambda req: errors.append(req.url) if not req.url.startswith("file:") else None)
        start = perf_counter()
        page.goto(html.resolve().as_uri())
        page.wait_for_selector("#submit" if assembly else "#resume")
        elapsed = perf_counter() - start
        assert page.evaluate("turn.next_action") == before["next_action"]
        if refine:
            assert "mount_width_mm" in page.inner_text("#notice")
            assert "supports" in page.inner_text("#inputs")
            assert page.locator("#proposals tr").count() == 1
            assert page.evaluate("turn.assumptions") == before["assumptions"]
        elif assembly:
            assert before["next_action"]["task_id"] in page.inner_text("#step")
            assert "thickness" in page.inner_text("#notice")
            page.fill("#answer", json.dumps(after["accepted"][-2]))
            page.click("#submit")
            assert page.evaluate("turn.next_action.task_id") == after["tasks"][-1]["task_id"]
            assert page.evaluate("turn.accepted.slice(0,-1)") == before["accepted"]
            if prose:
                assert page.evaluate("turn.decomposition") == before["decomposition"]
            assert page.evaluate("turn.remaining_attempts") == 2
        else:
            page.click("#resume")
            invalid = json.loads(json.dumps(answer))
            invalid["components"][0]["part_definition_id"] = "wrong"
            page.fill("#answer", json.dumps(invalid))
            page.click("#submit")
            assert "part_definition_id" in page.inner_text("#notice")
            assert page.evaluate("turn.next_action.action_id") == before["next_action"]["action_id"]
            assert page.evaluate("turn.accepted") == before["accepted"]
        page.fill("#answer", json.dumps(answer))
        page.click("#submit")
        assert page.evaluate("turn.result") == after["result"]
        if refine:
            assert page.locator("#proposals tr").count() == 2
            assert "phone_holder" in page.inner_text("#review")
            assert page.evaluate("turn.result.design_status") == "provisional"
        with page.expect_download() as download:
            page.click("#save")
        output = Path(tmp) / "turn.json"
        download.value.save_as(output)
        assert json.loads(output.read_bytes())["status"] == "completed"
        assert not errors, errors
        print(f"Chromium {browser.version}, {html.stat().st_size} bytes, restore {elapsed:.3f}s")
        browser.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("--chromium")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--assembly", action="store_true")
    modes.add_argument("--prose", action="store_true")
    modes.add_argument("--refine", action="store_true")
    parser.add_argument("--trace", type=Path, help="Compare against the same live run that generated the HTML")
    args = parser.parse_args()
    verify(args.html, args.chromium, args.assembly, args.prose, args.refine, args.trace)
