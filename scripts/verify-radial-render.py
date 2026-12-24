#!/usr/bin/env python3
"""Exercise the offline Studio viewport, measuring real WebGL2 submissions."""
import argparse
import json
import os
from pathlib import Path

from playwright.sync_api import Page, sync_playwright

# The shadow pass starts on a non-null framebuffer. Count both passes and include
# the reference floor in the number of submitted triangles.
TRACE = """
const proto = WebGL2RenderingContext.prototype;
const bind = proto.bindFramebuffer;
const draw = proto.drawArraysInstanced;
proto.bindFramebuffer = function(target, framebuffer) {
  if(framebuffer) window.frameStats={calls:0,triangles:0,largestBatch:0};
  return bind.apply(this,arguments);
};
proto.drawArraysInstanced = function(mode, first, count, instances) {
  if (window.frameStats) {
    frameStats.calls++;
    frameStats.triangles+=instances*count/3;
    frameStats.largestBatch=Math.max(frameStats.largestBatch,instances);
  }
  return draw.apply(this,arguments);
};
"""


def sample(page: Page) -> dict[str, int]:
    """Read a completed frame after the viewer processes pending camera changes."""
    page.evaluate("()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done())))")
    assert page.evaluate("document.querySelector('canvas').getContext('webgl2').getError()") == 0
    return page.evaluate("window.frameStats")


def main() -> None:
    """Check instancing, zoom, full-detail selection and the displayed fault tick."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise RuntimeError("Enable Python assertions")
    args.output.mkdir(parents=True, exist_ok=False)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM"),
                                    args=["--enable-unsafe-swiftshader"])
        page = browser.new_page(offline=True, viewport={"width": 1536, "height": 978})
        page.set_default_timeout(120000)
        errors: list[str] = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("request", lambda r: errors.append(r.url) if r.url.startswith("http") else None)
        page.add_init_script(TRACE)
        page.goto(args.html.resolve().as_uri())
        page.select_option("#runMode", "single")
        page.select_option("#banks", "8")
        page.select_option("#rate", "3600")
        page.click("#go")
        page.wait_for_function("window.lastResult?.banks===8 && window.lastResult.pass")
        home = sample(page)
        assert home["calls"] == 14 and home["largestBatch"] == 96, home
        page.screenshot(path=args.output / "drive.png")
        page.locator("#view").hover()
        page.mouse.wheel(0, 1000)
        page.wait_for_function("frameStats.triangles < " + str(home["triangles"]))
        far = sample(page)
        page.mouse.wheel(0, -2500)
        page.wait_for_function("frameStats.triangles > " + str(home["triangles"]))
        near = sample(page)
        page.click("#iso")
        unselected = sample(page)
        page.click("#pads button:first-child")
        selected = sample(page)
        assert near["triangles"] > home["triangles"] > far["triangles"]
        assert selected["triangles"] > unselected["triangles"]
        page.select_option("#banks", "1")
        page.select_option("#rate", "360")
        page.select_option("#mode", "weak")
        page.click("#profile")
        page.wait_for_function("window.lastResult?.mode==='weak' && !!window.lastResult.profile")
        assert page.locator("#grade").inner_text() == "Stopped at tick 363"
        sample(page)
        page.screenshot(path=args.output / "fault.png")
        assert not errors, errors
        report = dict(chromium=browser.version, home=home, near=near, far=far,
                      unselected=unselected, selected=selected)
        (args.output / "render.json").write_text(json.dumps(report, indent=2) + "\n")
        print(report)
        browser.close()


if __name__ == "__main__":
    main()
