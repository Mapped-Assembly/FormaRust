"""Replay scene edits against frozen releases and the current native Rust core."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

from evidence import Record, compare, digest, markdown, matrix, verify
from inventory_matrix import TRACES, extend, replay

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BASELINE = json.loads((HERE / "baseline-v1.json").read_bytes())
WINDOWS = os.name == "nt"
HOST = platform.system().lower() + "-x86_64"
SERVICE = "bin/forma-service" + (".exe" if WINDOWS else "")
ENGINE = "bin/mujoco.dll" if WINDOWS else "lib/libmujoco.so.3.3.7"
CLIENT = "forma_rust_client-0.1.0-py3-none-any.whl"
BINDING = ["forma_wasm.js", "forma_wasm_bg.wasm"]


def unpack(archive: Path, dest: Path, paths: dict[str, str]) -> None:
    """Stream only named regular files into fixed consumer paths."""
    pending = paths.copy()
    with tarfile.open(archive, "r|gz") as bundle:
        for item in bundle:
            if item.name not in pending:
                continue
            target = dest / pending.pop(item.name)
            if not item.isfile():
                raise ValueError(f"Expected a regular file: {item.name}")
            target.parent.mkdir(parents=True, exist_ok=True)
            with bundle.extractfile(item) as src, target.open("wb") as out:
                shutil.copyfileobj(src, out)
            if not pending:
                return
    raise ValueError(f"Missing payloads: {sorted(pending)}")


def prepare(work: Path, workspace: Path, npm: Path) -> Record:
    """Authenticate both releases, the workspace revision tuple and its runtime files."""
    pins = BASELINE["artifacts"]
    verify(workspace, pins[HOST])
    verify(npm, pins["npm"])
    contents = {path: path for path in [SERVICE, ENGINE, "manifest.json"]}
    contents["wheels/" + CLIENT] = CLIENT
    contents.update({"runtime/pkg/" + f: "workspace/" + f for f in BINDING})
    unpack(workspace, work, {"forma-demo/" + k: v for k, v in contents.items()})
    unpack(npm, work, {"package/node_modules/@forma/runtime/pkg/" + f: "npm/" + f for f in BINDING})
    manifest = json.loads((work / "manifest.json").read_bytes())
    runtime = manifest["runtime"]
    launcher = manifest["workspace_launcher"]
    refs = {"FormaRust": runtime["forma_revision"], "OpenIndustries": manifest["oi_revision"],
            "OpenForma": launcher["openforma_revision"]}
    if (refs != BASELINE["workspace_refs"] or launcher["platform"] != HOST
            or manifest["openforma_release"]["version"] != pins[HOST]["version"]):
        raise ValueError("Unexpected workspace identity")
    for source, local in contents.items():
        if source.startswith(("runtime/", "bin/", "lib/")) and digest(work / local) != runtime["files"][source]:
            raise ValueError(f"Workspace manifest mismatch: {source}")
    (work / SERVICE).chmod(0o755)
    return {"rustc": manifest["rustc"], "wasm_bindgen": runtime["wasm_bindgen"],
            "service_version": manifest["forma_version"], "protocol": manifest["protocol"]}


def inputs() -> Record:
    """Pin fixture bytes independently of checkout line endings. Add three negative/retry probes."""
    data = {}
    for name, expected in BASELINE["fixtures"].items():
        raw = (ROOT / "fixtures" / name).read_bytes().replace(b"\r\n", b"\n")
        if hashlib.sha256(raw).hexdigest() != expected:
            raise ValueError(f"Changed v1 fixture: {name}")
        data[name] = json.loads(raw)
    edits = data["edit-commands.json"]
    first = edits[0]
    probes = [first, {**first, "action": edits[1]["action"]}, {**first, "command_id": "stale"}]
    return {"scene": data["room-table.oi.json"], "commands": edits + probes,
            "order": data["production/brackets.json"], "eco_scene": data["eco/scene.json"],
            "models": [data["eco/water.json"], data["eco/tracer.json"]]}


def run(work: Path, workspace: Path, npm: Path, reference: Path) -> Record:
    """Run isolated consumers, with no source paths on their module search paths."""
    release = prepare(work, workspace, npm)
    request = json.dumps(inputs()).encode()
    (work / "input.json").write_bytes(request)
    native = work / reference.name
    shutil.copy2(reference, native)
    for name in ("installed.py", "wasm.mjs", "package.json", "package-lock.json"):
        shutil.copyfile(HERE / name, work / name)
    env = {k: v for k, v in os.environ.items() if k not in ("NODE_PATH", "NODE_OPTIONS", "PYTHONPATH")}
    py = work / ("env/Scripts/python.exe" if WINDOWS else "env/bin/python")
    subprocess.run([sys.executable, "-I", "-m", "venv", "env"], cwd=work, check=True)
    subprocess.run([py, "-I", "-m", "pip", "install", "--no-index", "--no-deps", CLIENT],
                   cwd=work, env=env, check=True)
    npm_cli = shutil.which("npm.cmd" if WINDOWS else "npm")
    if not npm_cli:
        raise RuntimeError("npm is required")
    subprocess.run([npm_cli, "ci", "--offline", "--ignore-scripts", "--no-audit", "--no-fund"],
                   cwd=work, env=env, check=True)
    ref = json.loads(subprocess.check_output([native], input=request, cwd=work, env=env, timeout=30))
    client = json.loads(subprocess.check_output([py, "-I", "installed.py"], cwd=work, env=env, timeout=90))
    if client["plan"] != BASELINE["advisory_result"] or client["eco_models"] != 2:
        raise ValueError("Advisory route or EcoIR evidence changed")
    web = json.loads(subprocess.check_output(["node", "--experimental-vm-modules", "wasm.mjs"],
                                             cwd=work, env=env, timeout=120))
    traces = {"python-http": client["trace"], **web.pop("traces")}
    compare(ref, traces, BASELINE["trace_sha256"])
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    files = [native.name, SERVICE, ENGINE, CLIENT, *(f"{p}/{f}" for p in ("npm", "workspace") for f in BINDING)]
    passed = {"scene-edit-reopen": ["native", *traces], "advisory-planning": ["native"],
              "eco-water-tracer": ["native", "python-http"]}
    return {
        "baseline": BASELINE, "platform": HOST, "os": platform.platform(),
        "candidate": revision, "release_toolchain": release,
        "toolchain": {**web, "python": platform.python_version(), "client": client["client"],
                      "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip()},
        "payloads": {f: {"bytes": (work / f).stat().st_size, "sha256": digest(work / f)} for f in files},
        "command": "python scripts/portability/run.py " + subprocess.list2cmdline(sys.argv[1:]),
        "evidence_url": (f"https://github.com/{os.environ['GITHUB_REPOSITORY']}/actions/runs/"
                         f"{os.environ['GITHUB_RUN_ID']}" if os.getenv("GITHUB_RUN_ID") else None),
        "matrix": matrix(BASELINE, passed), "passed": passed,
    }


def build_binary(args: list[str], name: str) -> Path:
    """Find the exact executable emitted by this Cargo invocation."""
    build = subprocess.check_output(["cargo", "build", "--locked", *args, "--message-format=json"], cwd=ROOT)
    return next(Path(record["executable"]) for record in map(json.loads, build.splitlines())
                if record.get("executable") and record["target"]["name"] == name)


def main() -> None:
    """Build the reference and save either a report or a minimal mismatch description."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory-kit", type=Path, help="Also replay current inventory consumers")
    parser.add_argument("--workspace", type=Path)
    parser.add_argument("--npm", type=Path)
    parser.add_argument("--output", type=Path, default=ROOT / "target/portability")
    args = parser.parse_args()
    if platform.machine().lower() not in {"x86_64", "amd64"} or HOST not in BASELINE["artifacts"]:
        parser.error("v1 requires a Linux or Windows x86_64 workspace")
    if bool(args.workspace) != bool(args.npm):
        parser.error("Supply both archives or omit both to download pinned artifacts")
    args.output.mkdir(parents=True, exist_ok=True)
    for name in ("matrix.json", "matrix.md", "difference.txt", *(f"{n}.json" for n in TRACES)):
        (args.output / name).unlink(missing_ok=True)
    try:
        binary = build_binary(["-p", "forma-core", "--example", "replay_scene"], "replay_scene")
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            archives = []
            for key, source in [(HOST, args.workspace), ("npm", args.npm)]:
                if not source:
                    source = work / (key + ".tgz")
                    urllib.request.urlretrieve(BASELINE["artifacts"][key]["url"], source)
                archives.append(source)
            report = run(work, *archives, binary)
            if args.inventory_kit:
                native = build_binary(["-p", "forma-service"], "forma-service")
                env = {k: v for k, v in os.environ.items() if k not in ("NODE_PATH", "NODE_OPTIONS", "PYTHONPATH")}
                inventory = replay(args.inventory_kit, work, report["candidate"], native, env, args.output)
                extend(report, inventory)
        output = (args.output / "matrix.json").resolve()
        report["evidence_url"] = report["evidence_url"] or output.as_uri()
        output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        summary = markdown(report)
        (args.output / "matrix.md").write_text(summary, encoding="utf-8")
        print(summary)
    except Exception as error:
        (args.output / "difference.txt").write_text(str(error)[:1000] + "\n", encoding="utf-8")
        raise


if __name__ == "__main__":
    main()
