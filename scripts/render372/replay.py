"""Capture numeric inputs once or replay the published controls offline."""
from __future__ import annotations

import argparse
import base64
import gzip
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from playwright.sync_api import Page, sync_playwright

from capacity import HERE, ROOT, SIZES, bundle, launch, mount

FIXTURES = ROOT / "fixtures/render372"
MUJOCO = ROOT / "bindings/browser/node_modules/@mujoco/mujoco"


def capture(page: Page, folder: Path, source: Path, n: int, output: Path) -> None:
    """Independently rerun the smaller arena and compare all 90 decisions."""
    setup = launch(page, folder, source, n, True)
    assert setup["allocated"] == n and setup["arena"] == 262144
    key = f"{n}-{'small' if n == 256 else 'default'}"
    paired = json.loads((output / f"pair-{key}.json").read_bytes())
    page.evaluate("""() => {
        window.samples=[];
        const state=driver.state;
        driver.state=()=>{
            const result=state();
            if(samples.length<=90)samples.push({
              roots:driver.roots(),joints:result[0].map(row=>row.slice(4)),tips:driver.tips()
            });
            return result;
        };
    }""")
    trace = page.evaluate((HERE / "trace.js").read_text())
    assert trace["digest"] == paired["trace"]["digest"]
    assert trace["counts"] == paired["trace"]["counts"]
    samples = page.evaluate("samples.filter((_,i)=>i%15===0)")
    assert len(samples) == 7 and [s["roots"] for s in samples] == trace["frames"]
    payload = json.dumps(samples, separators=(",", ":"), allow_nan=False).encode()
    FIXTURES.mkdir(exist_ok=True)
    (FIXTURES / f"fleet-{n}.json.gz").write_bytes(gzip.compress(payload, mtime=0))
    print(n, setup["arena"], trace["digest"], flush=True)


def replay(page: Page, n: int, small: bool, output: Path, base: str) -> None:
    """Require independent data, tip locations, complete poses, pass counts and picks."""
    samples = json.loads(gzip.decompress((FIXTURES / f"fleet-{n}.json.gz").read_bytes()))
    assert len(samples) == 7
    for frame in samples:
        assert all(len(frame[k]) == n for k in ("roots", "joints", "tips"))
        assert len({tuple(row[:3]) for row in frame["roots"]}) == n
    setup = page.evaluate(
        (HERE / "replay.js").read_text(),
        dict(source=(MUJOCO / "mujoco.js").read_text(),
             binary=base64.b64encode((MUJOCO / "mujoco.wasm").read_bytes()).decode(),
             frames=samples, small=small),
    )
    print(n, setup, flush=True)
    assert setup["arena"] == (262144 if small else 13631488)
    if "error" in setup:
        assert n == 256 and not small and "allocate memory" in setup["error"]
        return
    assert setup["allocated"] == n and setup["version"] == "4.1.0"
    for ref in ([base, ""] if base else [""]):
        page.evaluate("driver.apply(0)")
        mount(page, bundle(ref)[0], n)
        label = "before" if ref else "after"
        for i in range(7):
            frame = page.evaluate("""i=>{
                driver.apply(i);
                return checkFrame(driver.roots(),i===6);
            }""", i)
            if not ref:
                assert frame["draws"] == dict(color=1, shadow=1, submitted=n, triangles=n*24)
            if i == 6:
                assert frame["hit"] == "unit-0"
            path = output / f"{n}-{'small' if small else 'default'}-{i*15}-{label}.png"
            path.write_bytes(base64.b64decode(frame["png"]))
        page.evaluate("document.querySelector('iframe').remove()")


def main() -> None:
    """Default to a clean-checkout test without the optional full application."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="", help="Also render this historical viewer")
    parser.add_argument("--capture", type=Path, help="Pinned original Aegis 17 HTML")
    parser.add_argument("--out", type=Path, default=ROOT / "target/fleet")
    parser.add_argument("--sizes", nargs="+", type=int, choices=SIZES, default=SIZES)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as pw, TemporaryDirectory() as tmp:
        for n in args.sizes:
            for small in ([True] if args.capture else [False, True]):
                browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM"),
                    args=["--disable-webgl" if args.capture else "--enable-unsafe-swiftshader"])
                page = browser.new_page(offline=True, viewport={"width": 1280, "height": 720})
                if args.capture:
                    capture(page, Path(tmp), args.capture, n, args.out)
                else:
                    replay(page, n, small, args.out, args.base)
                browser.close()


if __name__ == "__main__":
    main()
