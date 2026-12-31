"""Exercise #271 through real offline Studio file, draft and undo controls."""
import argparse
import json
from math import cos, sin, tau
import os
from pathlib import Path

from playwright.sync_api import Browser, Page, sync_playwright

KEY = "forma-workbench-v1"


def cylinders(count: int, motion: str, *, legacy: bool = False) -> bytes:
    """Build the indexed, outward-wound cylinder fixture without any finishes."""
    n = 512
    ring = [(10 * cos(tau * i / n), 10 * sin(tau * i / n)) for i in range(n)]
    vertices = [[x, y, z] for z in (0, 5) for x, y in ring] + [[0, 0, 0], [0, 0, 5]]
    triangles = []
    for i in range(n):
        j = (i + 1) % n
        triangles.extend([[i, j, j + n], [i, j + n, i + n],
                          [2 * n, j, i], [2 * n + 1, i + n, j + n]])
    feature = dict(kind="mesh", vertices=vertices, triangles=triangles, cylinder_tolerance_mm=0.01)
    nodes = [dict(id=i + 1, name=f"軸 {i}", feature=feature,
                  pose=dict(x=30 * i, y=0, z=0, yaw=0, pitch=0, roll=0, mate="free", parent=0))
             for i in range(count)]
    data = dict(version=1, nodes=nodes, motion=motion)
    if legacy:
        return json.dumps(data, ensure_ascii=False, indent=2).encode()
    return json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode()


def launch(browser: Browser, url: str, errors: list[str]) -> Page:
    """Open a fresh storage partition, including Studio builds that start in CAD."""
    page = browser.new_page(offline=True, viewport={"width": 1600, "height": 900})
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.on("request", lambda r: errors.append(r.url) if r.url.startswith("http") else None)
    page.goto(url)
    mount(page)
    return page


def mount(page: Page) -> None:
    """Wait for the real WASM editor and open it if the build starts in Studio."""
    page.wait_for_selector("#workbench", state="attached")
    if not page.locator("#wb").count():
        page.click("#workbench")
    page.wait_for_selector("#wb-ink")


def load(page: Page, data: bytes) -> None:
    """Wait for openFile to finish its asynchronous read, including rejected imports."""
    page.set_input_files("#wb-file", {"name": "part.json", "mimeType": "application/json", "buffer": data})
    page.wait_for_function("!document.querySelector('#wb-file').files.length", timeout=30_000)


def download(page: Page, selector: str) -> bytes:
    """Read the bytes produced by a user-visible download button."""
    with page.expect_download() as result:
        page.click(selector)
    return result.value.path().read_bytes()


def draft(page: Page) -> bytes:
    """Read the actual autosave without normalizing its whitespace or encoding."""
    return page.evaluate("key => localStorage.getItem(key)", KEY).encode()


def verify(browser: Browser, url: str, errors: list[str]) -> None:
    """Round-trip a large legacy design, reject a larger one and rescue bad drafts."""
    legacy = cylinders(4, "xyc", legacy=True)
    assert len(legacy) > 1_000_000
    page = launch(browser, url, errors)
    load(page, legacy)
    assert page.inner_text("#wb-count") == "4", page.inner_text("#wb-status")
    saved = download(page, "#wb-save")
    assert saved == draft(page) and len(saved) < 512_000 and b"\n" not in saved
    assert json.loads(saved) == json.loads(legacy)
    page.close()

    page = launch(browser, url, errors)
    load(page, saved)
    assert page.input_value("#wb-motion") == "xyc" and draft(page) == saved
    # Earlier bundled builds used the sketch function's source as the machine key.
    old_key = KEY + "function st(){return {points:[]}}"
    page.evaluate("([key, text]) => localStorage.setItem(key, text)", [old_key, legacy.decode()])
    page.reload()
    mount(page)
    assert page.input_value("#wb-motion") == "xyc" and download(page, "#wb-save") == saved
    assert download(page, "#wb button:has-text('Download older draft 1')") == legacy
    load(page, cylinders(6, "xyc"))
    assert page.inner_text("#wb-count") == "6", page.inner_text("#wb-status")
    before = draft(page)
    revision = page.inner_text("#wb-rev")
    # Seven fits on the wire but exceeds the cap once Rust serializes typed
    # coordinates. Eight exceeds it even before normalization.
    seven, eight = cylinders(7, "linear"), cylinders(8, "linear")
    assert len(seven) < 512_000 < len(eight)
    for rejected in (seven, eight):
        load(page, rejected)
        status = page.inner_text("#wb-status")
        assert page.locator("#wb-status.bad").is_visible() and "reload" in status.lower(), status
        assert page.inner_text("#wb-rev") == revision and page.input_value("#wb-motion") == "xyc"
        assert draft(page) == before and download(page, "#wb-save") == before
    page.click("#wb-undo")
    assert draft(page) == saved
    page.click("#wb-redo")
    assert draft(page) == before

    for raw in (eight, '  {"nodes": ["未完了"\n'.encode()):
        page.evaluate("([key, text]) => localStorage.setItem(key, text)", [KEY, raw.decode()])
        page.reload()
        mount(page)
        warning = page.locator("#wb-draft-warning")
        assert warning.is_visible() and draft(page) == raw
        page.click("#wb-sample")
        page.select_option("#wb-motion", "xy")
        assert warning.is_visible() and draft(page) == raw
        assert download(page, "#wb-draft-warning button:has-text('Download draft')") == raw
        edited = download(page, "#wb-save")
        assert json.loads(edited)["motion"] == "xy" and draft(page) == raw
        replace = warning.get_by_role("button", name="Replace draft")
        page.once("dialog", lambda dialog: dialog.dismiss())
        replace.click()
        assert warning.is_visible() and draft(page) == raw
        page.once("dialog", lambda dialog: dialog.accept())
        replace.click()
        assert warning.is_hidden() and draft(page) == edited
        page.select_option("#wb-motion", "index")
        assert json.loads(draft(page))["motion"] == "index"
    page.close()
    print(f"Workbench reload OK: {len(legacy)} → {len(saved)} bytes, 6 retained, 7/8 rejected, both drafts recovered")


def main() -> None:
    """Verify the standalone HTML in offline Chromium."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise ValueError("Enable Python assertions")
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"), args=["--enable-unsafe-swiftshader"])
        verify(browser, args.html.resolve().as_uri(), errors)
        browser.close()
    assert not errors, errors


if __name__ == "__main__":
    main()
