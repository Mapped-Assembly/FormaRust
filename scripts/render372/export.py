"""Rebuild both real live HTML kits against the same Rust and MuJoCo binaries."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import sync_playwright

from capacity import ROOT
sys.path.insert(0, str(ROOT / "scripts/portability"))
from project_hosts import _rendered


def kit(ref: str, folder: Path) -> Path:
    """Extract just the viewer and worker sources with the installed pinned packages."""
    bindings = folder / "bindings"
    for module in ("browser", "studio"):
        path = bindings / module
        path.mkdir(parents=True)
        (path / "node_modules").symlink_to(ROOT / "bindings" / module / "node_modules")
    (bindings / "browser/pkg").symlink_to(ROOT / "bindings/browser/pkg")
    for name in ["browser/index.js", "browser/worker.js", "browser/integration-state.js",
                 "studio/build-live.mjs", "studio/live-viewer.js", "studio/offline-inspector.js",
                 "studio/replay-clock.js", "studio/workbench/software.js"]:
        path = bindings / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(subprocess.check_output(
            ["git", "show", f"{ref}:bindings/{name}"], cwd=ROOT))
    # Earlier comparison revisions predate the paired measurement view.
    if b"./measurements.js" in (bindings / "studio/live-viewer.js").read_bytes():
        (bindings / "studio/measurements.js").write_bytes(subprocess.check_output(
            ["git", "show", f"{ref}:bindings/studio/measurements.js"], cwd=ROOT))
    target = folder / "kit"
    subprocess.run(["node", bindings / "studio/build-live.mjs", target,
                    "--licenses", ROOT / "target/studio-licenses"], check=True)
    return target


def main() -> None:
    """Exercise the visible controls and compare the downloaded checkpoint with native."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="c8cd84b7b6959d43186bb0dc5a4f8cb585c265ce")
    parser.add_argument("--out", type=Path, default=ROOT / "target/fleet")
    args = parser.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    with TemporaryDirectory(dir=ROOT / "target") as tmp, sync_playwright() as pw:
        folder = Path(tmp)
        native = None
        hashes = {}
        for version, ref in [("before", args.base), ("after", "HEAD")]:
            path = kit(ref, folder / version)
            hashes[version] = json.loads((path / "runtime.json").read_bytes())["hashes"]
            dest = folder / version / "project"
            subprocess.run([ROOT / "target/debug/forma-service", "live", "project",
                            ROOT / "fixtures/projects126/rotary", dest, "--html", path],
                           capture_output=True, check=True)
            checkpoint = (dest / "final.forma.zip").read_bytes()
            if native is not None:
                assert checkpoint == native
            native = checkpoint
        browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        runs = []
        for version in ("before", "after", "after", "before"):
            page = browser.new_page(offline=True, viewport={"width": 960, "height": 700})
            errors: list[str] = []
            page.on("pageerror", lambda error: errors.append(str(error)))
            page.add_init_script(path=ROOT / "scripts/portability/project-hosts.js")
            page.add_init_script("""addEventListener('DOMContentLoaded',()=>{
                const samples=window.samples=[];
                let last=0;
                function frame(){
                    const draws=projectProbe.draws;
                    if(draws!==last) samples.push([performance.now(),draws-last]);
                    last=draws;
                    requestAnimationFrame(frame);
                }
                frame();
            });""")
            save = folder / "returned.zip"
            _rendered(page, folder / version / "project/world.html", False, save)
            assert not errors and save.read_bytes() == native
            data = page.evaluate("({samples, tick:projectProbe.final.tick, commands:projectProbe.commands})")
            assert data["tick"] == 475
            if runs:
                assert data["commands"] == runs[0]["commands"]
            print(version, data["tick"], len(data["samples"]), flush=True)
            runs.append(dict(version=version, **data))
            page.close()
        browser.close()
        result = dict(hashes=hashes, runs=runs, checkpoint=hashlib.sha256(native).hexdigest())
        (args.out / "export.json").write_text(json.dumps(result)+"\n")


if __name__ == "__main__":
    main()
