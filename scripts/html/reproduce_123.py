"""Rebuild and run the unchanged #123 Linux verifier in an isolated checkout."""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
from importlib.metadata import distribution
from pathlib import Path
from tempfile import TemporaryDirectory

REVISION = "3585b342e7276a7480e0dcf1219c524800d17112"


def digest(path: Path) -> str:
    """Hash the bytes that the two hosts actually load."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def reproduce(root: Path, chromium: Path, out: Path) -> None:
    """Stage just the #123 runtime and licenses without the legacy dashboard."""
    if not __debug__:
        raise RuntimeError("The historical verifier requires Python assertions")

    def read(*command: str) -> str:
        """Read a tool version or Git identity from the selected checkout."""
        return subprocess.check_output(command, cwd=root, text=True).strip()

    if read("git", "rev-parse", "HEAD") != REVISION or read(
        "git", "status", "--porcelain"
    ):
        raise ValueError("Use a clean worktree at " + REVISION)
    engine = distribution("mujoco")
    if (
        engine.version != "4.1.0"
        or read("wasm-bindgen", "--version") != "wasm-bindgen 0.2.108"
    ):
        raise ValueError("Install mujoco==4.1.0 and wasm-bindgen-cli 0.2.108")
    out.mkdir(parents=True, exist_ok=False)
    with TemporaryDirectory() as tmp:
        kit = Path(tmp)
        lib = Path(engine.locate_file("mujoco/libmujoco.so.4.1.0"))
        (kit / "libmujoco.so").symlink_to(lib.resolve())
        (kit / lib.name).symlink_to(lib.resolve())
        env = dict(os.environ, MUJOCO_DYNAMIC_LINK_DIR=tmp, LD_LIBRARY_PATH=tmp)
        for cmd in (
            [
                "cargo",
                "build",
                "--locked",
                "--release",
                "-p",
                "forma-service",
                "--features",
                "mujoco",
            ],
            [
                "cargo",
                "build",
                "--locked",
                "-p",
                "forma-core",
                "--example",
                "html_manifest",
            ],
            ["bash", "scripts/build-browser.sh"],
            [
                "npm",
                "ci",
                "--prefix",
                "bindings/browser",
                "--ignore-scripts",
                "--no-audit",
                "--no-fund",
            ],
        ):
            subprocess.run(cmd, cwd=root, env=env, check=True)
        (kit / "bin").symlink_to(root / "target/release")
        (kit / "runtime").symlink_to(root / "bindings/browser")
        licenses = kit / "licenses/mujoco"
        licenses.mkdir(parents=True)
        for entry in engine.files or []:
            if ".dist-info/licenses/" in str(entry):
                (licenses / entry.name).symlink_to(
                    Path(engine.locate_file(entry)).resolve()
                )
        if not (licenses / "LICENSE").is_file():
            raise RuntimeError("Cannot find the MuJoCo license")
        # build.py checks its six modules against the runtime manifest.
        files = {
            "runtime/" + str(path.relative_to(kit / "runtime")): digest(path)
            for path in (kit / "runtime").rglob("*")
            if path.is_file()
        }
        manifest = {
            "runtime": {
                "forma_revision": REVISION,
                "native_features": ["mujoco"],
                "native_mujoco": engine.version,
                "wasm_mujoco_package": json.loads(
                    (
                        kit / "runtime/node_modules/@mujoco/mujoco/package.json"
                    ).read_bytes()
                )["version"],
                "native_sha256": digest(kit / "bin/forma-service"),
                "wasm_sha256": files["runtime/pkg/forma_wasm_bg.wasm"],
                "wasm_bindgen": read("wasm-bindgen", "--version"),
                "node": read("node", "--version"),
                "files": files,
            }
        }
        (kit / "manifest.json").write_text(json.dumps(manifest))
        subprocess.run(
            [
                sys.executable,
                "scripts/html/verify_transfer.py",
                kit,
                "target/debug/examples/html_manifest",
                chromium,
                out,
            ],
            cwd=root,
            check=True,
            env=env,
        )
        runtime = manifest["runtime"]
        del runtime["files"]
        (out / "source.json").write_text(
            json.dumps(
                {
                    "runtime": runtime,
                    "rustc": read("rustc", "--version"),
                    "browser": read(str(chromium), "--version"),
                    "native_engine_sha256": digest(lib),
                    "wasm_engine_sha256": files[
                        "runtime/node_modules/@mujoco/mujoco/mujoco.wasm"
                    ],
                    "report_sha256": digest(out / "transfer-results.json"),
                },
                indent=2,
            )
            + "\n"
        )


if __name__ == "__main__":
    reproduce(*(Path(arg).resolve() for arg in sys.argv[1:]))
