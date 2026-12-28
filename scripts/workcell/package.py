"""Package only the runtime and data needed by the independent workcell trial."""

from __future__ import annotations

import argparse
import hashlib
import json
import platform
import sys
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[2]
DRIVERS = [
    "assemble-locator",
    "bridge_tooling",
    "compare-locator",
    "embodied_p8",
    "evaluate-embodied-session",
    "p8_baseline",
    "prepare-gantry-manipulation",
    "produce-spacers",
    "register-locator",
    "replay-embodied-session",
    "run-embodied-p5",
    "run-embodied-p8",
    "run-production",
    "spacer-handoff",
    "verify-locator",
    "portability/instance_cad",
    "portability/instance_motion",
    "portability/studio_sessions",
    "portability/live_checkpoint",
]


def common() -> dict[str, Path]:
    """Ship one byte-identical Studio, browser module set and test kit to both hosts."""
    files = {
        "studio.html": ROOT / "target/forma-studio.html",
        "run.py": ROOT / "scripts/workcell/run.py",
        "compare.py": ROOT / "scripts/workcell/compare.py",
        "fixtures/factory/mill.json": ROOT / "fixtures/factory/mill.json",
    }
    for name in DRIVERS:
        path = f"scripts/{name}.py"
        files[path] = ROOT / path
    for folder in ("grasp-gantry", "production/locator"):
        for path in sorted((ROOT / "fixtures" / folder).iterdir()):
            files[path.relative_to(ROOT).as_posix()] = path
    for name in (
        "index.js",
        "integration-state.js",
        "pkg/forma_wasm.js",
        "pkg/forma_wasm_bg.wasm",
        "node_modules/@mujoco/mujoco/mujoco.js",
        "node_modules/@mujoco/mujoco/mujoco.wasm",
    ):
        path = "bindings/browser/" + name
        files[path] = ROOT / path
    for notice in ("LICENSE", "LICENSES_THIRD_PARTY.md"):
        files["licenses/mujoco/" + notice] = ROOT / "target/studio-licenses" / notice
    return files


def native(engine: Path) -> dict[str, Path]:
    """Include the native CLI and the corresponding dynamic library."""
    binary = "forma-service.exe" if sys.platform == "win32" else "forma-service"
    library = "mujoco.dll" if sys.platform == "win32" else "libmujoco.so.4.1.0"
    return {
        f"bin/{binary}": ROOT / "target/release" / binary,
        f"bin/{library}": engine / library,
    }


def main() -> None:
    """Write a revision-pinned archive with a digest of each installed file."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("revision")
    parser.add_argument(
        "--engine", type=Path, help="Build the native half from this library directory"
    )
    args = parser.parse_args()
    kind = "native" if args.engine else "common"
    files = native(args.engine) if args.engine else common()
    hashes = {}
    with ZipFile(
        args.output, "x", compression=ZIP_DEFLATED, compresslevel=2
    ) as archive:
        for name, path in sorted(files.items()):
            data = path.read_bytes()
            hashes[name] = hashlib.sha256(data).hexdigest()
            archive.writestr(name, data)
        manifest = {
            "revision": args.revision,
            "system": platform.system() if args.engine else "portable",
            "files": hashes,
        }
        archive.writestr(kind + ".json", json.dumps(manifest, indent=2))


if __name__ == "__main__":
    main()
