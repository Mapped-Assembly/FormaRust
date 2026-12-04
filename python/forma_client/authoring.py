"""One-job bridge to the installed OpenForma API; contains no CAD generator."""
from __future__ import annotations

import argparse
from contextlib import redirect_stdout
from importlib.metadata import PackageNotFoundError, version
import json
from pathlib import Path
import sys
from typing import Any
from uuid import NAMESPACE_URL, uuid5

SUPPORTED_OPENFORMA = "0.4.3+assetjobs.1"


class AdapterError(RuntimeError):
    """An actionable adapter failure safe to return through the job contract."""
    def __init__(self, code: str, message: str) -> None:
        """Retain a stable error code without changing the shared job schema."""
        super().__init__(message)
        self.code = code


def author(request: dict[str, Any], workspace: Path) -> dict[str, Any]:
    """Map a validated job to native OpenForma authoring and a verified result reference."""
    try:
        installed = version("openforma")
    except PackageNotFoundError as error:
        raise AdapterError("DEPENDENCY_MISSING", "Install the supported OpenForma authoring wheel in the configured Python environment") from error
    if installed != SUPPORTED_OPENFORMA:
        raise AdapterError("DEPENDENCY_VERSION", f"Expected openforma=={SUPPORTED_OPENFORMA}; found {installed}. See docs/openforma-adapter.md")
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
        base_version=None if base is None else base["version"],
        provenance={"job_id": request["job_id"], "scene_id": request["scene_id"],
                    "expected_scene_revision": request["expected_scene_revision"], "scope": request["scope"]},
    )


def main() -> None:
    """Read one job from stdin and return a bounded JSON result/error on stdout."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workspace", type=Path, required=True)
    args = parser.parse_args()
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
