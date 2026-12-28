"""Shared offline browser harness for the two STEP acceptance environments."""
from collections.abc import Callable
import os
from pathlib import Path
from typing import Any

from playwright.sync_api import Page, sync_playwright


def run_offline(html: Path, out: Path, exercise: Callable[[Page], dict[str, Any]]) -> dict[str, Any]:
    """Reject network attempts, page errors and renderer crashes in the standalone app."""
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM'),
                                     args=['--enable-unsafe-swiftshader'])
        page = browser.new_page(offline=True, viewport={'width': 1520, 'height': 940})
        page.on('pageerror', lambda e: errors.append(str(e)))
        page.on('crash', lambda _: errors.append('Chromium renderer crashed'))
        page.on('request', lambda r: errors.append(r.url) if r.url.startswith(('http', 'ws')) else None)
        page.on('websocket', lambda ws: errors.append(ws.url))
        page.set_default_timeout(15000)
        page.context.route("http://**", lambda route: route.abort())
        page.context.route("https://**", lambda route: route.abort())
        network = page.context.new_cdp_session(page)
        network.send("Network.enable")
        network.send("Network.emulateNetworkConditions", dict(offline=True, latency=0,
                     downloadThroughput=0, uploadThroughput=0))
        page.goto(html.resolve().as_uri())
        network.send("Network.overrideNetworkState", dict(offline=True, latency=0,
                     downloadThroughput=0, uploadThroughput=0))
        try:
            result = exercise(page)
        finally:
            if not page.is_closed() and not errors:
                page.screenshot(path=out/'last.png')
            print(errors, flush=True)
        assert not errors, errors
        result.update(chromium=browser.version, network_attempts=0, page_errors=0)
        browser.close()
    return result
