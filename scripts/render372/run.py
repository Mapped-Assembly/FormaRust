"""Compare production Studio and live viewports in offline Chromium at DPR 1."""
import argparse
import base64
import hashlib
import json
import subprocess
import sys
from pathlib import Path

import numpy as np
from playwright.sync_api import sync_playwright

HERE = Path(__file__).resolve().parent
STUDIO = HERE.parents[1] / "bindings/studio"


def bundle(ref: str, live: bool) -> str:
    """Bundle just the viewport, excluding worker startup and application controls."""
    name = "live-viewer.js" if live else "viewer.js"
    source = (STUDIO / name).read_text() if not ref else subprocess.check_output(
        ["git", "show", f"{ref}:bindings/studio/{name}"], cwd=STUDIO, text=True)
    if live:
        source = source.split("globalThis.launchLiveWorld")[0]
        source = source.replace("import { openWorkerRuntime } from '../browser/index.js';", "")
        source = "let cameraForTest;\n" + source.replace("camera.up.set", "cameraForTest=camera; camera.up.set")
    return subprocess.run(["node_modules/.bin/esbuild", "--bundle", "--format=iife"],
                          input=source + "\n" + (HERE / "measure.js").read_text(),
                          cwd=STUDIO, text=True, capture_output=True, check=True).stdout


def main() -> None:
    """Record both pass counts and synchronous draw times, reversing run order."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", help="Git revision with #389 merged")
    parser.add_argument("--browser")
    parser.add_argument("--live-only", action="store_true")
    parser.add_argument("--samples", type=int, default=6)
    parser.add_argument("--output", type=Path, default=Path("target/render372"))
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    report = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=args.browser, args=["--enable-unsafe-swiftshader"])
        for live in ([True] if args.live_only else [False, True]):
            for ref in ([args.base, "", "", args.base] if args.base else [""]):
                page = browser.new_page(offline=True, viewport={"width": 800, "height": 600})
                page.set_content('<body style="margin:0"><canvas id="scene" style="width:800px;height:600px"></canvas>'
                                 '<div hidden id="inspector"></div><button id="inspect"></button><button id="full"></button>')
                page.add_script_tag(content=bundle(ref, live))
                result = page.evaluate("a=>measure(...a)", [live, not ref, args.samples])
                page.close()
                label = "live" if live else "camera"
                times = [r["ms"] for r in result["rows"] if r["label"] == label]
                hashes = {}
                for name, png in result.pop("images").items():
                    data = base64.b64decode(png)
                    hashes[name] = hashlib.sha256(data).hexdigest()
                    (args.output / f"{len(report)}-{name}.png").write_bytes(data)
                result.update(browser=browser.version, workload=label, ref=ref or "candidate",
                              hashes=hashes, p50=np.median(times), p95=np.percentile(times, 95))
                print(label, ref or "candidate", result["rows"][3], result["p50"], result["p95"], flush=True)
                report.append(result)
                (args.output / "results.json").write_text(json.dumps(report, indent=2) + "\n")
        browser.close()
    if args.base:
        from PIL import Image

        for i in range(len(report)):
            if report[i]["ref"] == "candidate":
                continue
            j = i + 1 if i % 4 == 0 else i - 1
            for name in report[i]["hashes"]:
                a, b = [np.asarray(Image.open(args.output / f"{k}-{name}.png"), dtype=int) for k in (i, j)]
                delta = np.abs(a - b).max(axis=2)
                changed = np.count_nonzero(delta)
                print(i, name, "changed pixels", changed, "max channel delta", delta.max())
                # Instanced Three.js shaders use a separate Float32 model transform.
                if changed and (report[i]["workload"] == "camera" or delta.max() > 1 or changed > 48):
                    sys.exit(f"Image regression in {name}")


if __name__ == "__main__":
    main()
