"""Exercise the standalone coating worker and UI with networking disabled."""

import argparse
from pathlib import Path

from playwright.sync_api import Page, sync_playwright


def ready(page: Page) -> None:
    """Wait for the last requested comparison, surfacing worker errors."""
    page.wait_for_function("""() => {
        const status = document.querySelector('#status').textContent;
        if (status.includes('failed')) throw Error(document.querySelector('#probe').textContent);
        return status.includes('Ready');
    }""")


def verify(page: Page, path: Path) -> None:
    """Check responsiveness, latest input, reversible wear and trim probes."""
    page.goto(path.resolve().as_uri())
    ready(page)
    assert len(page.workers) == 1
    equal = "() => new Set(Array.from(document.querySelectorAll('canvas'), c=>c.toDataURL())).size===1"
    assert not page.evaluate(equal)
    # Trigger another edit on the next frame while the first request is in flight.
    elapsed = page.evaluate("""async () => {
        const seed = document.querySelector('#seed');
        const start = performance.now();
        seed.click();
        const elapsed = performance.now() - start;
        await new Promise(requestAnimationFrame);
        for (let i=0; i<8; i++) seed.click();
        return elapsed;
    }""")
    print(f"Seed click returned in {elapsed:.1f} ms")
    assert elapsed < 100, "Seed click blocked the browser"
    ready(page)
    assert 'Seed 82' in page.locator('#probe').inner_text()
    page.fill('#wear', '0')
    ready(page)
    assert page.evaluate(equal)
    page.select_option('#hole', index=1)
    page.fill('#light', '60')
    page.locator('canvas').first.evaluate("""c => {
        const r=c.getBoundingClientRect();
        c.dispatchEvent(new MouseEvent('click',{clientX:r.left+r.width*.25,clientY:r.top+r.height*.5}));
    }""")
    ready(page)
    assert all('Inside cutout' in t for t in page.locator('.stats').all_inner_texts())
    assert page.locator('#deg').inner_text() == '60°'
    page.set_viewport_size({'width': 375, 'height': 800})
    assert page.evaluate('document.documentElement.scrollWidth') == 375


def main() -> None:
    """Launch Chromium using Playwright or a specified local executable."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('html', type=Path)
    parser.add_argument('--chromium')
    args = parser.parse_args()
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=args.chromium)
        page = browser.new_page(offline=True)
        page.set_default_timeout(150000)
        verify(page, args.html)
        browser.close()
    print("Offline coating study passed")


if __name__ == '__main__':
    main()
