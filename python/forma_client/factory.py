"""Export trusted virtual factory projects using a local Forma runtime bundle."""
from __future__ import annotations

import argparse
from base64 import b64encode
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from typing import Any, Sequence


def _read_project(path: Path) -> dict[str, Any]:
    """Require lossless integer round trips through the JavaScript viewer."""
    def integer(raw: str) -> int:
        """Reject quantities outside the browser's exact integer range."""
        value = int(raw)
        if abs(value) >= 2**53:
            raise ValueError(f"{path} contains an unsafe integer")
        return value

    project = json.loads(path.read_bytes(), parse_int=integer)
    if not isinstance(project, dict):
        raise ValueError(f"{path} must be a project object")
    return project


def compile_factory(bundle: Path, projects: Sequence[Path]) -> str:
    """Verify bundle hashes and run every project through native Rust before export."""
    if not projects:
        raise ValueError("Supply at least one factory project")
    bundle = bundle.resolve()
    runtime = json.loads((bundle / "manifest.json").read_bytes())["runtime"]
    native = "bin/forma-service" + (".exe" if sys.platform == "win32" else "")
    modules: dict[str, str] = {}
    hashes: dict[str, str] = {}
    for key, path in (("service", native), ("glue", "runtime/pkg/forma_wasm.js"),
                      ("wasm", "runtime/pkg/forma_wasm_bg.wasm")):
        data = (bundle / path).read_bytes()
        digest = sha256(data).hexdigest()
        if runtime["files"].get(path) != digest:
            raise ValueError(f"Reinstall the bundle, digest mismatch in {path}")
        hashes[path] = digest
        if key != "service":
            modules[key] = b64encode(data).decode("ascii")
    cases = []
    for path in projects:
        project = _read_project(path)
        raw = json.dumps(project, sort_keys=True, separators=(",", ":"))
        result = subprocess.run(
            [bundle / native, "factory"], capture_output=True, timeout=30,
            input=json.dumps(dict(project=project, until=2**32 - 1)).encode(),
        )
        if result.returncode:
            raise ValueError(f"{path}: factory runtime required. {result.stderr.decode()}")
        response = json.loads(result.stdout)
        if "error" in response:
            raise ValueError(f"{path}: {response['error']}")
        snapshot = response["snapshot"]
        if snapshot["status"] != "complete":
            raise ValueError(f"{path}: unresolved jobs {snapshot['pending']}")
        cases.append(dict(project=project, digest=sha256(raw.encode()).hexdigest()))
    manifest = dict(format="forma.factory.html", version=1, mode="virtual",
                    revision=runtime["forma_revision"], hashes=hashes,
                    requires=["WebAssembly", "ES modules", "blob URLs"])
    payload = json.dumps(dict(manifest=manifest, cases=cases, modules=modules),
                         sort_keys=True, allow_nan=False).replace("<", r"\u003c")
    return Path(__file__).with_name("factory.html").read_text(encoding="utf8").replace("/*DATA*/", payload)


def main() -> None:
    """Provide the same compiler to the installed command and module entry point."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("projects", nargs="+", type=Path)
    args = parser.parse_args()
    try:
        html = compile_factory(args.bundle, args.projects)
        args.output.write_bytes(html.encode())
    except (OSError, ValueError, KeyError, subprocess.TimeoutExpired) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
