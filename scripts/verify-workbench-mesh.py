"""Check retained workbench geometry offline, optionally against a previous view.js."""
import argparse
import base64
import json
import os
from pathlib import Path

from playwright.sync_api import Browser, sync_playwright

ROOT = Path(__file__).resolve().parents[1] / "bindings/studio/workbench"


def module(path: Path) -> str:
    """Inline the real viewport and sibling imports for an offline page."""
    source = path.read_text(encoding="utf8")
    for name in ("software.js", "mesh.js"):
        if f"'./{name}'" in source:
            source = source.replace(f"'./{name}'", f"'{module(ROOT / name)}'")
    return "data:text/javascript;base64," + base64.b64encode(source.encode()).decode()


def run(browser: Browser, source: Path, baseline: bool, cycles: int, reference: Path | None) -> dict:
    """Measure a fresh page, then repeated edits on the same viewport."""
    page = browser.new_page(offline=True, viewport={"width": 800, "height": 600}, device_scale_factor=1)
    try:
        errors: list[str] = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.on("console", lambda msg: errors.append(msg.text) if msg.text.startswith("Workbench using software") else None)
        script = Path(__file__).with_name("workbench-mesh.mjs").read_text(encoding="utf8")
        compare = module(reference) if reference and not baseline else None
        result = page.evaluate(script, [module(source), baseline, cycles, compare])
        assert not errors, errors
        return result
    finally:
        page.close()


def main() -> None:
    """Print machine-readable counters and matched frame statistics."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference", type=Path, help="Pre-optimization view.js")
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--cycles", type=int, default=30)
    args = parser.parse_args()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"), args=[
            "--enable-unsafe-swiftshader", "--enable-precise-memory-info", "--js-flags=--expose-gc",
        ])
        for i in range(args.runs):
            for baseline, path in [(True, args.reference), (False, ROOT / "view.js")]:
                if path:
                    result = run(browser, path, baseline, args.cycles, args.reference)
                    print(json.dumps(dict(browser=browser.version, run=i, baseline=baseline, **result)), flush=True)
        browser.close()


if __name__ == "__main__":
    main()
