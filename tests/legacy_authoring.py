"""One-job bridge to the installed OpenForma API; contains no CAD generator."""
from __future__ import annotations

import argparse
from contextlib import redirect_stdout
from importlib.metadata import PackageNotFoundError, version
import json
import os
import shutil
from inspect import signature
from pathlib import Path
import sys
from typing import Any
from uuid import NAMESPACE_URL, uuid5

from ._identity import CLIENT_VERSION
SUPPORTED_OPENFORMA = "0.4.3+assetjobs.1"


class AdapterError(RuntimeError):
    """An actionable adapter failure safe to return through the job contract."""
    def __init__(self, code: str, message: str) -> None:
        """Retain a stable error code without changing the shared job schema."""
        super().__init__(message)
        self.code = code


def check_authoring() -> dict[str, str]:
    """Verify the installed distributions and imports without opening a workspace."""
    backend = os.environ.get("FORMA_CAD_BACKEND", "occt")
    if backend not in ("rust", "occt"):
        raise AdapterError("INPUT_INVALID", "FORMA_CAD_BACKEND must be rust or occt")
    expected = "0.4.9" if backend == "rust" else SUPPORTED_OPENFORMA
    recovery = "Use the matching client and OpenForma wheels in a fresh environment."
    try:
        installed = version("openforma")
    except PackageNotFoundError as error:
        raise AdapterError("DEPENDENCY_MISSING", f"Expected openforma=={expected}, found no installation. {recovery}") from error
    try:
        client = version("forma-rust-client")
        import forma_core
        imported = getattr(forma_core, "__version__", None)
        if client != CLIENT_VERSION or installed != expected or imported != expected:
            raise AdapterError("DEPENDENCY_VERSION",
                               f"Expected forma-rust-client=={CLIENT_VERSION} and openforma=={expected}, "
                               f"found client {client}, OpenForma metadata {installed}, imported {imported}. {recovery}")
        from forma_core.assets.local_authoring import author_solid_asset
        if backend == "rust":
            if "backend" not in signature(author_solid_asset).parameters:
                raise AdapterError("DEPENDENCY_VERSION", "Install the OpenForma build with Rust solid authoring")
            if not shutil.which("forma-solid"):
                raise AdapterError("DEPENDENCY_MISSING", "Rust authoring requires forma-solid on PATH")
        else:
            import cadquery
    except (ImportError, OSError) as error:
        raise AdapterError("DEPENDENCY_MISSING", f"Expected openforma=={expected}, found {installed}. "
                           f"Native authoring import failed ({error}). {recovery}") from error
    return {"backend": backend, "client": client, "expected": expected, "installed": installed, "imported": imported}


def author(request: dict[str, Any], workspace: Path) -> dict[str, Any]:
    """Map a validated job to native OpenForma authoring and a verified result reference."""
    backend = check_authoring()["backend"]
    from forma_core.assets.local_authoring import author_solid_asset

    operation = request["request"]
    source = operation["input"]
    if source["kind"] == "prompt":
        raise AdapterError("PROVIDER_UNAVAILABLE", "This adapter has no configured LLM provider. Submit a forma.solid-asset/1 declarative specification; no prompt-to-fixture fallback is performed")
    if source["kind"] != "declarative":
        raise AdapterError("INPUT_UNSUPPORTED", "Only declarative input is enabled")
    base = operation.get("base")
    if operation["operation"] == "edit":
        if not base or type(base.get("version")) is not int:
            raise AdapterError("INPUT_INVALID", "Edits require an exact asset ID and integer base version")
        asset_id = base["asset_id"]
    elif operation["operation"] == "generate":
        asset_id = str(uuid5(NAMESPACE_URL, "forma-job:" + request["job_id"]))
        base = None
    else:
        raise AdapterError("INPUT_UNSUPPORTED", "Unknown authoring operation")
    return author_solid_asset(
        source["specification"], workspace=workspace, asset_id=asset_id,
        **({"backend": "rust"} if backend == "rust" else {}),
        base_version=None if base is None else base["version"],
        provenance={"job_id": request["job_id"], "scene_id": request["scene_id"],
                    "expected_scene_revision": request["expected_scene_revision"], "scope": request["scope"]},
    )


def main() -> None:
    """Read one job from stdin and return a bounded JSON result/error on stdout."""
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--workspace", type=Path)
    mode.add_argument("--check", action="store_true", help="Verify installed authoring compatibility and exit")
    args = parser.parse_args()
    if args.check:
        try:
            with redirect_stdout(sys.stderr):
                report = check_authoring()
        except AdapterError as error:
            sys.exit(f"{error.code}: {error}")
        print(json.dumps(report))
        return
    try:
        data = sys.stdin.buffer.read(65537)
        if len(data) > 65536:
            raise AdapterError("INPUT_INVALID", "Job exceeds 64 KiB")
        request = json.loads(data)
        with redirect_stdout(sys.stderr):
            result = author(request, args.workspace)
        response = {"result": result}
    except AdapterError as error:
        response = {"error": {"code": error.code, "path": "openforma", "message": str(error), "retryable": False}}
    except (ImportError, OSError) as error:
        code = "DEPENDENCY_MISSING" if isinstance(error, ImportError) else "ARTIFACT_IO"
        if isinstance(error, FileExistsError):
            code = "RECOVERY_REQUIRED"
        response = {"error": {"code": code, "path": "openforma", "message": f"{type(error).__name__}: {error}"[:2000], "retryable": False}}
    except (ValueError, KeyError, TypeError) as error:
        response = {"error": {"code": "INPUT_INVALID", "path": "openforma", "message": str(error)[:2000], "retryable": False}}
    except Exception as error:
        response = {"error": {"code": "AUTHORING_FAILED", "path": "openforma", "message": f"{type(error).__name__}: {error}"[:2000], "retryable": True}}
    print(json.dumps(response, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
