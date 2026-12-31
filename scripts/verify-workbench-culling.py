"""Benchmark the Workbench against the same scene without culling."""
import argparse
import base64
import hashlib
import json
import os
import runpy
from pathlib import Path
from statistics import median

from playwright.sync_api import sync_playwright

HERE = Path(__file__).resolve().parent


def main() -> None:
    """Replay the diagnostic pose on both renderers and compare pixels and picks."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pose_directory", type=Path)
    parser.add_argument("--reference", type=Path, help="Unmodified baseline view.js")
    parser.add_argument("--samples", type=int, default=4, help="Even sample count per variant and pan")
    parser.add_argument("--output", type=Path, default=Path("target/workbench-culling.json"))
    args = parser.parse_args()
    if args.samples < 2 or args.samples % 2:
        parser.error("samples must be positive and even")
    trace = json.loads((args.pose_directory / "trace.json").read_text())
    pose = trace["poses"][0]
    if (pose["pilot"], pose["mode"], pose["phase"]) != (1, "stand", 0.08):
        raise ValueError("Expected Pilot 01 standing at phase 0.08")
    data = (args.pose_directory / "pose0.bin").read_bytes()
    helpers = runpy.run_path(str(HERE / "verify-workbench-mesh.py"))
    source = helpers["ROOT"] / "view.js"
    modules = [helpers["module"](path) for path in (args.reference or source, source)]
    script = (HERE / "workbench-culling.mjs").read_text()
    report = dict(pose_sha256=hashlib.sha256(data).hexdigest(), runs=[])
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        report["browser"] = browser.version
        for renderer in ("software", "webgl2"):
            for dpr in (1, 2):
                page = browser.new_page(offline=True, viewport={"width": 800, "height": 600},
                                        device_scale_factor=dpr)
                result = page.evaluate(script, [modules, base64.b64encode(data).decode(), renderer,
                                               args.samples if dpr == 1 else 0])
                page.close()
                for row in result["pans"]:
                    for side in ("before", "after"):
                        samples = sorted(row[side]["ms"])
                        if samples:
                            row[side]["p50"] = round(median(samples), 3)
                            row[side]["p95"] = samples[(95 * len(samples) - 1) // 100]
                    print(renderer, dpr, row["pan"], [(row[k]["parts"], row[k]["triangles"],
                          row[k].get("p50")) for k in ("before", "after")], flush=True)
                report["runs"].append(dict(renderer=renderer, dpr=dpr, **result))
                args.output.parent.mkdir(exist_ok=True, parents=True)
                args.output.write_text(json.dumps(report, indent=2) + "\n")
        browser.close()


if __name__ == "__main__":
    main()
