"""Validate both offline inspection surfaces with real desktop and touch input."""

from __future__ import annotations

from typing import Any

from playwright.sync_api import Page, expect


def orbit(page: Page, touch: bool) -> None:
    """Rotate a paused view without selecting a different body or advancing time."""
    canvas = page.locator("#scene")
    canvas.scroll_into_view_if_needed()
    box = canvas.bounding_box()
    assert box and box["height"] > 100 and box["width"] > 100
    x, y = box["x"] + box["width"] * 0.45, box["y"] + box["height"] / 2
    if touch:
        client = page.context.new_cdp_session(page)
        try:
            for phase, dx in (
                ("touchStart", 0),
                ("touchMove", 23),
                ("touchMove", 60),
                ("touchEnd", 60),
            ):
                client.send(
                    "Input.dispatchTouchEvent",
                    {
                        "type": phase,
                        "touchPoints": []
                        if phase == "touchEnd"
                        else [{"x": x + dx, "y": y}],
                    },
                )
        finally:
            client.detach()
    else:
        page.mouse.move(x, y)
        page.mouse.down()
        page.mouse.move(x + 60, y, steps=4)
        page.mouse.up()


def inspect_controls(page: Page, touch: bool, digest: str, tick: int) -> dict[str, Any]:
    """Verify picking, camera response, viewport layout and the displayed evidence."""
    click = page.tap if touch else page.click
    canvas = page.locator("#scene")
    click("#full")
    page.wait_for_function("document.fullscreenElement === document.documentElement")
    click("#full")
    page.wait_for_function("!document.fullscreenElement")
    # The center ray hits the fixture base or bed before changing the camera.
    click("#scene")
    panel = page.locator("#inspector")
    expect(panel).to_be_visible()
    expect(page.locator("#inspect")).to_have_attribute("aria-expanded", "true")
    expect(page.locator("#assumptions")).to_contain_text("MuJoCo 4.1.0")
    expect(page.locator("#events")).to_contain_text(f"Tick {tick}")
    expect(page.locator("#lineage")).to_contain_text(digest)
    assert "undefined" not in panel.inner_text()
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    menu = page.locator("#entity")
    assert menu.locator("option").count() >= 2
    selected = menu.evaluate("e=>e.selectedIndex")
    menu.select_option(index=0 if selected else 1)
    body = menu.input_value()
    expect(page.locator("#coordinates")).to_contain_text("mm")
    before = canvas.screenshot()
    click("#focusEntity")
    focused = canvas.screenshot()
    assert focused != before, "Focusing must move the camera"
    orbit(page, touch)
    assert canvas.screenshot() != focused, "Drag must orbit the selected view"
    assert menu.input_value() == body
    click("#inspect")
    expect(panel).to_be_hidden()
    expect(page.locator("#inspect")).to_have_attribute("aria-expanded", "false")
    click("#inspect")
    expect(panel).to_be_visible()
    assert menu.input_value() == body
    click("#inspect")
    expect(panel).to_be_hidden()
    expect(page.locator("#scene")).to_be_visible()
    return {"input": "touch" if touch else "mouse", "body": body, "tick": tick}
