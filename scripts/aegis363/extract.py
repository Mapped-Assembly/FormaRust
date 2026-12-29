"""Optional source verification for #363. The Cargo tests use only the frozen fixtures."""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
from pathlib import Path
from typing import Any
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

import numpy as np
from playwright.sync_api import sync_playwright

SOURCE = "8797dd3845e63c187e7933dc7d97f8808c788764cb8c6149cae88e4681f41448"


def capture(source: Path, chromium: str | None) -> list[dict[str, Any]]:
    """Read the original generated streams and actual world-space positions offline."""
    raw = source.read_bytes()
    if hashlib.sha256(raw).hexdigest() != SOURCE:
        raise ValueError("expected the Aegis 11 source pinned in #363")
    hook = Path(__file__).with_name("capture.js").read_text(encoding="utf-8")
    html = raw.decode().replace("requestAnimationFrame(af);})();", hook + "})();")
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=chromium, args=["--disable-webgl"])
        page = browser.new_page()
        page.context.set_offline(True)
        page.set_content(html)
        page.wait_for_function("!!window.capture363")
        results = page.evaluate("window.capture363()")
        browser.close()
        return results


def reference(case: dict[str, Any]) -> dict[str, Any]:
    """Use a separate linear solve, independent of the Rust plane and area test."""
    a, b = np.array(case["world"])
    for side, (edge, tri) in enumerate(((a, b), (b, a))):
        for i in range(3):
            v = edge[(i + 1) % 3] - edge[i]
            matrix = np.column_stack((v, tri[0] - tri[1], tri[0] - tri[2]))
            try:
                t, x, y = np.linalg.solve(matrix, tri[0] - edge[i])
            except np.linalg.LinAlgError:
                continue
            if min(t, 1 - t, x, y, 1 - x - y) > 1e-8:
                return dict(case, side=side, edge=i, fraction=t, bary=[1-x-y, x, y],
                            point=(edge[i] + t*v).tolist())
    raise ValueError(f"No strict intersection for {case}")


def main() -> None:
    """Emit raw data and independent references into a new comparison directory."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("original", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--chromium")
    args = parser.parse_args()
    pilots = capture(args.original, args.chromium)
    args.out.mkdir(parents=True, exist_ok=False)
    with ZipFile(args.out / "geometry.zip", "w") as archive:
        for i, pilot in enumerate(pilots):
            pilot["cases"] = [reference(case) for case in pilot["cases"]]
            for name, data in sorted(pilot.pop("files").items()):
                info = ZipInfo(f"{i}/{name}")
                info.external_attr = 0o644 << 16
                archive.writestr(info, base64.b64decode(data), compress_type=ZIP_DEFLATED)
    skin = pilots[1]["cases"].pop()
    if skin["a"] != [17, 4646]:
        raise ValueError("expected the unmasked hand reference")
    (args.out / "skin.json").write_text(json.dumps(skin, indent=2, allow_nan=False) + "\n", encoding="utf-8", newline="\n")
    for name in ("rig", "cases", "checkpoints"):
        body = [p[name] for p in pilots]
        (args.out / f"{name}.json").write_text(json.dumps(body, indent=2, allow_nan=False) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
