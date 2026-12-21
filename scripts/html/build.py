"""Package trusted Forma machine directories and a verified installed runtime offline."""
import argparse
import base64
import hashlib
import json
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

MJ = "runtime/node_modules/@mujoco/mujoco/mujoco."
MODULES = {"adapter": "runtime/index.js", "integration": "runtime/integration-state.js",
           "glue": "runtime/pkg/forma_wasm.js", "rust": "runtime/pkg/forma_wasm_bg.wasm",
           "engine": MJ + "js", "physics": MJ + "wasm"}


def encode(data: bytes) -> str:
    """Encode binary payloads for inert inline storage."""
    return base64.b64encode(data).decode("ascii")


def compile_html(bundle: Path, validator: Path, projects: list[Path]) -> str:
    """Build named live cases using only explicitly declared machine assets."""
    bundle = bundle.resolve()
    runtime = json.loads((bundle / "manifest.json").read_bytes())["runtime"]
    if runtime["native_mujoco"] != "4.1.0" or runtime["wasm_mujoco_package"] != "4.1.0":
        raise ValueError("Rebuild both runtime hosts with MuJoCo 4.1.0")
    hashes = runtime.pop("files")
    modules = {}
    for name, path in MODULES.items():
        data = (bundle / path).read_bytes()
        if hashlib.sha256(data).hexdigest() != hashes[path]:
            raise ValueError(f"Reinstall runtime, digest mismatch in {path}")
        modules[name] = encode(data)
    runtime["modules"] = {p: hashes[p] for p in MODULES.values()}
    cases: list[dict[str, Any]] = []
    for project in projects:
        project = project.resolve()
        cfg = json.loads((project / "configuration.json").read_bytes())
        names = ["machine-package.json", "task.json", "configuration.json"]
        assets = [a["path"] for a in cfg["artifacts"]]
        if cfg["model"] not in assets or len(set(names + assets)) != len(names + assets):
            raise ValueError("Declare model and unique asset paths in configuration.artifacts")
        with TemporaryDirectory() as tmp:
            files = {}
            for name in names + assets:
                if any(s in ("", ".", "..") for s in name.split("/")) or "\\" in name or ":" in name:
                    raise ValueError(f"Use a relative asset path: {name}")
                src = (project / name).resolve()
                if not src.is_relative_to(project) or not src.is_file():
                    raise ValueError(f"Restore missing project file {name}")
                target = Path(tmp) / name
                target.parent.mkdir(exist_ok=True, parents=True)
                data = src.read_bytes()
                target.write_bytes(data)
                files[name] = encode(data)
            # Preflight in native simulation. A physical fault is a valid live scenario.
            result = subprocess.run([bundle / "bin/forma-service", "execute",
                Path(tmp) / "machine-package.json", Path(tmp) / "task.json"], cwd=tmp, capture_output=True, timeout=30)
            if not result.stdout:
                raise ValueError(f"{project}: {result.stderr.decode()}")
            report = json.loads(result.stdout)
            if report.get("status") not in ("completed", "faulted"):
                raise ValueError(f"{project}: native preflight failed")
            if "factory" in json.loads((Path(tmp) / "task.json").read_bytes()):
                if report.get("factory", {}).get("mode") != "mujoco_transfer":
                    raise ValueError(f"{project}: install a runtime with factory feedback support")
            keys = sorted(report["feedback"]["observations"])
            manifest = json.loads(subprocess.check_output(
                [validator.resolve(), *sorted(files)],
                cwd=tmp, input=json.dumps([runtime, keys]).encode()))
            cases.append(dict(label=project.name, manifest=manifest, files=files))
    payload = json.dumps(dict(modules=modules, cases=cases), sort_keys=True).replace("<", r"\u003c")
    template = Path(__file__).with_name("viewer.html").read_text()
    notices = [p.read_text() for p in sorted((bundle / "licenses/mujoco").glob("LICENSE*"))]
    return template.replace("/*DATA*/", payload).replace("/*LICENSES*/", json.dumps(notices).replace("<", r"\u003c"))


def main() -> None:
    """Expose a single build path for scripts and the command line."""
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("bundle", "validator", "output"):
        parser.add_argument("--" + key, required=True, type=Path)
    parser.add_argument("projects", nargs="+", type=Path)
    args = parser.parse_args()
    args.output.write_text(compile_html(args.bundle, args.validator, args.projects), encoding="utf8")


if __name__ == "__main__":
    main()
