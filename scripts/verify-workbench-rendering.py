"""Exercise the exported workbench with missing and lost WebGL2 contexts."""
import argparse
import os
from pathlib import Path

from playwright.sync_api import Page, sync_playwright


def coverage(page: Page) -> int:
    """Count opaque pixels around the fitted body, excluding paths and controls."""
    return page.eval_on_selector("#wb-ink", """canvas => {
        const {width, height} = canvas;
        const pixels = canvas.getContext('2d').getImageData(width/2-40, height/2-40, 80, 80).data;
        let count = 0;
        for (let i = 3; i < pixels.length; i += 4) if (pixels[i]) count++;
        return count;
    }""")


def exercise(page: Page, html: Path, native: Path, lose: bool) -> None:
    """Load a real junction, verify the raster and compare its STEP bytes."""
    errors: list[str] = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.set_default_timeout(90000)
    page.goto(html.resolve().as_uri())
    page.wait_for_selector("#wb, #workbench")
    if not page.locator("#wb").count():
        page.click("#workbench")
    page.click("#wb-new")
    page.set_input_files("#wb-file", native / "tilted-chain.json")
    page.wait_for_selector("#wb-tree [data-id], #wb-status.bad")
    assert not page.locator("#wb-status.bad").count(), page.inner_text("#wb-status")
    page.click("#wb-fit")
    if lose:
        assert page.get_attribute("#wb-ink", "data-renderer") == "webgl2"
        page.eval_on_selector("#wb-view", """c => c.getContext('webgl2')
            .getExtension('WEBGL_lose_context').loseContext()""")
    page.wait_for_selector('#wb-ink[data-renderer="software"]')
    assert coverage(page) > 5000
    page.set_viewport_size({"width": 1200, "height": 800})
    page.click("#wb-fit")
    assert coverage(page) > 5000
    with page.expect_download() as download:
        page.click("#wb-step")
    assert download.value.path().read_bytes() == (native / "tilted-chain.step").read_bytes()
    page.click("#wb-new")
    assert coverage(page) == 0
    assert not errors, errors


def main() -> None:
    """Use the HTML build and native blend_exchange output directory."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("native", type=Path)
    args = parser.parse_args()
    with sync_playwright() as pw:
        for lose in (False, True):
            flag = "--enable-unsafe-swiftshader" if lose else "--disable-webgl"
            browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"), args=[flag])
            page = browser.new_page(offline=True, device_scale_factor=1.25)
            exercise(page, args.html, args.native, lose)
            browser.close()
            print("Passed", "context loss" if lose else "WebGL disabled")


if __name__ == "__main__":
    main()
