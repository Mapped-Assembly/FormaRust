"""Package trusted Forma machine directories and a verified installed runtime offline."""
import argparse
import base64
import hashlib
import json
import subprocess
from contextlib import ExitStack, contextmanager
from collections.abc import Callable, Iterator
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


Capture = Callable[[Path, Path, dict[str, Any]], dict[str, Any]]


def compile_html(bundle: Path, validator: Path | None, projects: list[Path],
                 capture: Capture | None = None) -> str:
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
            if capture is not None:
                executable = bundle / "bin/forma-service"
                if (hashlib.sha256(executable.read_bytes()).hexdigest() != runtime["native_sha256"]
                        or hashes[MODULES["rust"]] != runtime["wasm_sha256"]):
                    raise ValueError("Incompatible native or browser runtime")
                saved = capture(executable, Path(tmp), runtime)
                raw = saved["checkpoint"].encode()
                manifest = saved["manifest"]
                manifest["checkpoint_sha256"] = hashlib.sha256(raw).hexdigest()
                cases.append(dict(label=project.name, manifest=manifest, files=files, checkpoint=encode(raw)))
                continue
            if validator is None:
                raise ValueError("Live builds require --validator")
            # Preflight in native simulation. A physical fault is a valid live scenario.
            truck = cfg.get("truck_dispatch") or {}
            timeout = 600 if truck.get("round_trips") else 120 if truck.get("delivery") else 30
            result = subprocess.run([bundle / "bin/forma-service", "execute",
                Path(tmp) / "machine-package.json", Path(tmp) / "task.json"], cwd=tmp, capture_output=True, timeout=timeout)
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
    template = template.replace("/*MODULE_PATHS*/", json.dumps(MODULES))
    template = template.replace("/*CHECKPOINT*/", json.dumps(capture is not None))
    notices = [p.read_text() for p in sorted((bundle / "licenses/mujoco").glob("LICENSE*"))]
    return template.replace("/*DATA*/", payload).replace("/*LICENSES*/", json.dumps(notices).replace("<", r"\u003c"))


@contextmanager
def save_paused(bundle: Path, project: Path, output: Path, action: int,
                guided: Path | None = None) -> Iterator[subprocess.Popen[bytes]]:
    """Save a complete file before releasing the paused simulation process."""
    with ExitStack() as stack:
        owner: subprocess.Popen[bytes] | None = None

        def capture(executable: Path, root: Path, runtime: dict[str, Any]) -> dict[str, Any]:
            """Read one complete checkpoint while keeping the native owner alive."""
            nonlocal owner
            proc = stack.enter_context(subprocess.Popen(
                [executable, "execute", root / "machine-package.json", root / "task.json",
                 "--pause-in-action", str(action)], stdin=subprocess.PIPE, stdout=subprocess.PIPE))
            owner = proc
            assert proc.stdin and proc.stdout
            packet = {"runtime": runtime}
            if guided:
                packet["guided"] = json.loads(guided.read_bytes())
            proc.stdin.write(json.dumps(packet).encode() + b"\n")
            proc.stdin.flush()
            line = proc.stdout.readline()
            if not line:
                raise ValueError(f"Native save failed (exit {proc.wait()})")
            return json.loads(line)

        html = compile_html(bundle, None, [project], capture)
        output.write_text(html, encoding="utf8")
        assert owner is not None
        yield owner


def finish_html(bindings: Path, design: Path) -> str:
    """Build an offline finish viewer using a trusted wasm-bindgen web package."""
    script = Path(__file__).resolve().parents[2] / "bindings/studio/build-finish-export.mjs"
    with TemporaryDirectory() as tmp:
        page = Path(tmp) / "finish.html"
        subprocess.run(["node", script, bindings.resolve(), design.resolve(), page], check=True)
        return page.read_text(encoding="utf8")


def main() -> None:
    """Expose a single build path for scripts and the command line."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--guided", type=Path, help="Attach a Rust guided turn to the paused job")
    parser.add_argument("--validator", type=Path)
    parser.add_argument("--pause-in-action", type=int, help="Save midway through a later dwell (one-based)")
    parser.add_argument("--bundle", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--finish", type=Path, help="Include an editable workbench finish design")
    parser.add_argument("--finish-wasm", type=Path, help="Trusted local web bindings for a finish-only export")
    parser.add_argument("projects", nargs="*", type=Path)
    args = parser.parse_args()
    if args.finish_wasm and (not args.finish or args.projects):
        parser.error("--finish-wasm is only for standalone finish builds")
    if not args.projects and not args.finish:
        parser.error("Supply a project or --finish")
    if not args.bundle and not args.finish_wasm:
        parser.error("Supply --bundle or --finish-wasm")
    finish = None
    if args.finish:
        if args.pause_in_action is not None or args.guided:
            parser.error("Finish attachments do not support paused or guided jobs")
        bindings = args.finish_wasm
        if not bindings:
            runtime = json.loads((args.bundle / "manifest.json").read_bytes())["runtime"]
            for key in ("glue", "rust"):
                name = MODULES[key]
                if hashlib.sha256((args.bundle / name).read_bytes()).hexdigest() != runtime["files"][name]:
                    raise ValueError(f"Reinstall runtime, digest mismatch in {name}")
            bindings = args.bundle / "runtime/pkg"
        finish = finish_html(bindings, args.finish)
        if not args.projects:
            args.output.write_text(finish, encoding="utf8")
            return
    if args.guided and args.pause_in_action is None:
        parser.error("--guided needs --pause-in-action")
    if args.pause_in_action is not None:
        if len(args.projects) != 1:
            parser.error("A checkpoint must contain exactly one project")
        with save_paused(args.bundle, args.projects[0], args.output, args.pause_in_action, args.guided):
            return
    html = compile_html(args.bundle, args.validator, args.projects)
    if finish:
        # Keep the editable design independent of the live simulation and its digests.
        import html as markup
        panel = ('<details><summary>Inspect surface finish</summary>'
                 '<iframe title="Surface finish" loading="lazy" style="width:100%;height:900px;border:0" '
                 f'srcdoc="{markup.escape(finish, quote=True)}"></iframe></details>')
        html = html.replace("</main>", panel + "</main>", 1)
    args.output.write_text(html, encoding="utf8")


if __name__ == "__main__":
    main()
