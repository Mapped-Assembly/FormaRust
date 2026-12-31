"""Exercise the offline Studio and HTML builds against verify_projects output."""

import argparse
import json
import os
from pathlib import Path

from playwright.sync_api import Browser, Page, expect, sync_playwright

from studio_sessions import inspect_worker
from viewer_controls import orbit


def lose(page: Page, selector: str) -> None:
    """Lose the actual context and require a populated software layer."""
    page.eval_on_selector(selector, """canvas => {
        window.loss = canvas.getContext('webgl2').getExtension('WEBGL_lose_context');
        loss.loseContext();
    }""")
    expect(page.locator(selector)).to_have_attribute("data-renderer", "software")


def pixels(page: Page, selector: str) -> None:
    """Exclude a blank surface and a uniformly filled background."""
    page.wait_for_function("""selector => {
        const canvas = document.querySelector(selector);
        if (!canvas?.width || !canvas.height) return false;
        const pen = canvas.getContext('2d');
        if (!pen) return false;
        const image = pen.getImageData(0,0,canvas.width,canvas.height).data;
        const colors = new Set();
        for (let i=0; i<image.length; i+=16) {
            if (image[i+3]) colors.add(image[i]*65536+image[i+1]*256+image[i+2]);
            if (colors.size>1) return true;
        }
        return false;
    }""", arg=selector)


def restore(page: Page, selector: str) -> None:
    """Require real submissions from the same canvas after restoration."""
    page.evaluate("window.beforeDraws = draws; loss.restoreContext()")
    expect(page.locator(selector)).to_have_attribute("data-renderer", "webgl2")
    page.wait_for_function("draws > beforeDraws")
    assert page.eval_on_selector(selector, """canvas => {
        const gl = canvas.getContext('webgl2');
        return !gl.isContextLost() && gl.getError()===gl.NO_ERROR;
    }""")


def run(browser: Browser, studio: Path | None, native: Path, recovery: bool) -> None:
    """Require one worker, unchanged physical decisions and exact native bytes."""
    page = browser.new_page(offline=True, viewport={"width": 1280, "height": 800})
    errors: list[str] = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    inspect_worker(page)
    page.add_init_script("""window.draws=window.terminated=0;
        const terminate=Worker.prototype.terminate;
        Worker.prototype.terminate=function(){
            if(this===window.owner || this===window.retired) terminated++;
            terminate.call(this);
        };
        for(const name of ['drawElements','drawElementsInstanced','drawArraysInstanced']){
            const proto=WebGL2RenderingContext.prototype, draw=proto[name];
            proto[name]=function(...args){draws++;return draw.apply(this,args);};
        }""")
    page.set_default_timeout(45000)
    page.goto((studio or native / "world.html").as_uri())
    if studio:
        page.click("#agentPanel summary")
        page.set_input_files("#liveFile", native / "start.forma.zip")
        page.wait_for_function("window.loads && !document.querySelector('#liveFile').disabled")
        assert page.is_visible("#liveResume"), page.inner_text("#agentStatus")
    else:
        expect(page.locator("#status")).to_have_text("Paused", timeout=30000)
    selector = "#view" if studio else "#scene"
    page.wait_for_selector(selector)
    if recovery:
        page.wait_for_function("draws > 0")
        lose(page, selector)
    else:
        expect(page.locator(selector)).to_have_attribute("data-renderer", "software")
    if studio:
        page.click("#top")
    else:
        orbit(page, touch=False)
    pixels(page, selector + (" + canvas" if recovery else ""))
    assert page.evaluate("snapshot.frozen && snapshot.tick===0 && loads===1")
    page.click("#liveResume" if studio else "#resume")
    page.wait_for_function("snapshot.tick>0")
    if recovery:
        restore(page, selector)
        assert page.locator(selector + " + canvas").count() == 0
    page.wait_for_function("snapshot.status==='waiting_for_action'")
    result = json.loads((native / "result.json").read_bytes())
    assert page.evaluate("snapshot.feedback") == result["feedback"]
    assert page.evaluate("snapshot.tick") == result["tick"]
    save = "#liveSave" if studio else "#save"
    if result["inventory"]:
        if studio:
            # Studio exposes the same reconciliation operation on frozen saves.
            with page.expect_download():
                page.click(save)
            page.evaluate("""async () => {
                const {state}=JSON.parse(await formaLiveInventory('"inspect"'));
                await formaLiveInventory(JSON.stringify({reconcile:{
                    operation:'html-confirm',owner:'west',transfer:state.transfer.id,
                    expected_revision:state.revision,tick:snapshot.tick
                }}));
            }""")
        else:
            page.click("#resolve")
            page.wait_for_function("/^(Transfer reconciled|UNCONFIRMED)/.test(document.querySelector('#notice').textContent)")
    with page.expect_download() as download:
        page.click(save)
    assert download.value.path().read_bytes() == (native / "final.forma.zip").read_bytes()
    assert page.evaluate("loads===1 && !terminated")
    # Explicitly reopen in the same tab. Only this operation may replace the owner.
    page.evaluate("window.retired=owner")
    page.set_input_files("#replaceFile" if studio else "#load", native / "final.forma.zip")
    page.wait_for_function("loads===2 && terminated===1 && owner!==retired")
    assert page.evaluate("snapshot.frozen && snapshot.tick") == result["tick"]
    expect(page.locator(selector)).to_have_attribute(
        "data-renderer", "webgl2" if recovery else "software"
    )
    with page.expect_download() as saved:
        page.click(save)
    assert saved.value.path().read_bytes() == (native / "final.forma.zip").read_bytes()
    page.evaluate("dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}))")
    assert page.evaluate("terminated===1")
    page.evaluate("dispatchEvent(new PageTransitionEvent('pagehide'))")
    assert page.evaluate("terminated===2")
    assert not errors, errors
    print(native.parent.name, selector, "restored" if recovery else "software", result["tick"], flush=True)
    page.close()


def workbench(browser: Browser, studio: Path, recovery: bool) -> dict:
    """Compare CAD exports and the complete worker result of Simulate after reopen."""
    page = browser.new_page(offline=True, viewport={"width": 1450, "height": 900})
    errors: list[str] = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    inspect_worker(page)
    page.goto(studio.as_uri())
    page.click("#workbench")
    page.click("#wb-sample")
    page.wait_for_selector('#wb-tree [data-id="21"]')
    backend = "webgl2" if recovery else "software"
    ink = page.locator("#wb-ink")
    expect(ink).to_have_attribute("data-renderer", backend)
    if recovery:
        page.eval_on_selector("#wb-view", """canvas => {
            window.loss = canvas.getContext('webgl2').getExtension('WEBGL_lose_context');
            loss.loseContext();
        }""")
    expect(ink).to_have_attribute("data-renderer", "software")
    page.click("#wb-fit")
    pixels(page, "#wb-ink")
    with page.expect_download() as export:
        page.click("#wb-step")
    step = export.value.path().read_bytes()
    if recovery:
        page.evaluate("loss.restoreContext()")
        expect(ink).to_have_attribute("data-renderer", backend)
    page.click("#wb-back")
    expect(ink).to_have_count(0)
    page.click("#workbench")
    page.wait_for_selector('#wb-tree [data-id="21"]')
    expect(ink).to_have_attribute("data-renderer", backend)
    with page.expect_download() as reopened:
        page.click("#wb-step")
    assert reopened.value.path().read_bytes() == step
    assert page.evaluate("loads===0")
    page.click("#wb-simulate")
    page.wait_for_function("window.snapshot?.status==='completed'", timeout=90000)
    expect(page.locator("#view")).to_have_attribute("data-renderer", backend)
    snapshot = page.evaluate("snapshot")
    assert len(snapshot["receipts"]) == snapshot["action_count"] == 4
    assert not errors, errors
    print("Workbench", backend, len(step), snapshot["feedback"]["time_s"], flush=True)
    page.close()
    return {"snapshot": snapshot, "step": step}


def main() -> None:
    """Run with WebGL disabled and with real loss and restoration in SwiftShader."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("studio", type=Path)
    parser.add_argument("projects", type=Path)
    args = parser.parse_args()
    with sync_playwright() as pw:
        results = []
        for recovery in (True, False):
            flag = "--enable-unsafe-swiftshader" if recovery else "--disable-webgl"
            browser = pw.chromium.launch(executable_path=os.getenv("CHROME_PATH"), args=[flag])
            for case in ("rotary-blocked", "yard-clear"):
                native = args.projects.resolve() / case / "native"
                for studio in (None, args.studio.resolve()):
                    run(browser, studio, native, recovery)
            results.append(workbench(browser, args.studio.resolve(), recovery))
            browser.close()
        assert results[0] == results[1], "Workbench design or simulation changed"


if __name__ == "__main__":
    main()
