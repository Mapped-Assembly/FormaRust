"""Build an offline Linux x86_64 demo from an explicitly pinned OI checkout."""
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
import zipfile
from email.parser import BytesParser
from importlib.metadata import distribution
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def run(*args: str, cwd: Path = ROOT) -> str:
    """Run a checked build step and return its text output."""
    command = list(args)
    if os.name == 'nt' and command[0] == 'npm':
        command = ['cmd.exe', '/d', '/s', '/c', 'npm', *command[1:]]
    try:
        return subprocess.check_output(command, cwd=cwd, text=True).strip()
    except subprocess.CalledProcessError as error:
        print(error.output, file=sys.stderr)
        raise


def build_client(wheels: Path) -> dict[str, str]:
    """Build a clean client and record the pin and identity of the actual wheel."""
    with tempfile.TemporaryDirectory() as work:
        source = Path(work) / "client"
        shutil.copytree(ROOT / "python", source, ignore=shutil.ignore_patterns("__pycache__", "*.egg-info", "build", "dist"))
        run(sys.executable, "-m", "pip", "wheel", "--no-deps", "--wheel-dir", str(wheels.resolve()), str(source))
    wheel, = wheels.glob("forma_rust_client-*.whl")
    with zipfile.ZipFile(wheel) as archive:
        path, = [name for name in archive.namelist() if name.endswith(".dist-info/METADATA")]
        metadata = BytesParser().parsebytes(archive.read(path))
        if metadata["Name"] != "forma-rust-client" or metadata.get_all("Requires-Dist"):
            raise RuntimeError("Expected the standalone client with no dependencies")
    return {"version": metadata["Version"],
            "sha256": hashlib.sha256(wheel.read_bytes()).hexdigest()}


def package_reference_projects(bundle: Path) -> dict[str, str]:
    """Install the headless reference drivers and pin their files and packaged inputs."""
    scripts = (
        "run-reference-projects.py",
        "reference_recording.py",
        "html/physical_benchmark.py",
        "html/verify_physical.py",
        "html/verify_workcell.py",
        "html/verify_transfer.py",
        "assemble-locator.py",
        "check-locator-evidence.py",
        "embodied_p8.py",
        "evaluate-embodied-session.py",
        "p8_baseline.py",
        "replay-embodied-session.py",
        "run-embodied-p5.py",
        "run-embodied-p8.py",
        "run-production.py",
        "verify-locator.py",
    )
    for name in scripts:
        destination = bundle / "scripts" / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / "scripts" / name, destination)
    folders = ("scripts", "fixtures/feedback-transfer", "fixtures/grasp-gantry",
               "fixtures/production/locator", "fixtures/eco", "fixtures/projects126")
    return {
        path.relative_to(bundle).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
        for folder in folders
        for path in sorted((bundle / folder).rglob("*")) if path.is_file()
    }


def package_html_kits(bundle: Path) -> None:
    """Build both installed export profiles from the same WASM and pinned engine notices."""
    engine = distribution("mujoco-core")
    if engine.version != "4.1.0":
        raise RuntimeError("HTML export requires mujoco-core==4.1.0")
    # The browser package omits the notices. Use the same wheel files as
    # build-studio.sh without fetching another copy or building Studio.
    licenses = bundle / "licenses/mujoco"
    licenses.mkdir(parents=True, exist_ok=True)
    notices = {
        "LICENSE": "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30",
        "LICENSES_THIRD_PARTY.md": "aec5167579b94d6926340175b4f764b5159f4933657556d89bbfb8238d3b3eb8",
    }
    for entry in engine.files or []:
        if entry.name in notices and "licenses" in entry.parts:
            data = entry.locate().read_bytes()
            if hashlib.sha256(data).hexdigest() != notices.pop(entry.name):
                raise RuntimeError(f"Unexpected MuJoCo notice: {entry.name}")
            (licenses / entry.name).write_bytes(data)
    if notices:
        raise RuntimeError(f"Missing MuJoCo notices: {sorted(notices)}")
    for name, flags in (("live-kit", ()), ("delivery-kit", ("--delivery",))):
        output = bundle / "runtime" / name
        run(
            "node", "bindings/studio/build-live.mjs", str(output.resolve()), *flags,
            "--licenses", str(licenses.resolve())
        )


def build_dashboard(oi: Path) -> None:
    """Build the pinned dashboard without installing the retired STEP importer."""
    manifest = oi / "package.json"
    lock = oi / "package-lock.json"
    view = oi / "src/lib/step.ts"
    originals = {p: p.read_bytes() for p in (manifest, lock, view)}
    package = json.loads(originals[manifest])
    locked = json.loads(originals[lock])
    importer = "occt-import-js"
    if package["scripts"].pop("postinstall") != "node scripts/prepare-vendor.mjs":
        raise RuntimeError("Review changed dashboard install hook")
    package["dependencies"].pop(importer)
    locked["packages"][""]["dependencies"].pop(importer)
    locked["packages"][""].pop("hasInstallScript", None)
    del locked["packages"]["node_modules/" + importer]
    try:
        manifest.write_text(json.dumps(package), encoding="utf-8")
        lock.write_text(json.dumps(locked), encoding="utf-8")
        view.write_text(originals[view].decode().replace("OpenCascade defaults to millimeters", "Check millimeter dimensions"), encoding="utf-8")
        run("npm", "ci", cwd=oi)
        with tempfile.TemporaryDirectory() as packed:
            result = json.loads(run("npm", "pack", "--json", "--pack-destination", packed, cwd=ROOT / "bindings/browser"))
            run("npm", "install", "--no-save", "--package-lock=false", str(Path(packed) / result[0]["filename"]), cwd=oi)
        if (oi / "node_modules" / importer).exists():
            raise RuntimeError("Unexpected transitive STEP importer")
        run("npm", "run", "build", cwd=oi)
    finally:
        for path, data in originals.items():
            path.write_bytes(data)
    dist = oi / "dist"
    for suffix in (".js", ".wasm"):
        (dist / "vendor" / (importer + suffix)).unlink(missing_ok=True)
    pkg = ROOT / "bindings/browser/pkg"
    wasm = (pkg / "forma_wasm_bg.wasm").read_bytes()
    if (oi / "node_modules/@forma/runtime/pkg/forma_wasm_bg.wasm").read_bytes() != wasm:
        raise RuntimeError("Dashboard WASM does not match the native source build")
    kernel = next(path for path in dist.rglob("*.wasm") if path.read_bytes() == wasm)
    shutil.copy2(pkg / "forma_wasm.js", dist / "step-kernel.js")
    worker = (ROOT / "scripts/workspace-step.js").read_text(encoding="utf-8")
    (dist / "step-worker.js").write_text(worker.replace("STEP_KERNEL_PATH", kernel.relative_to(dist).as_posix()), encoding="utf-8")


def main() -> None:
    """Build the binary, locked UI and wheel, recording exact source fingerprints."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--oi", type=Path, required=True)
    parser.add_argument("--oi-revision", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--workspace", action="store_true", help="Include the passive workspace CLI")
    parser.add_argument("--embodied-agent", action="store_true", help="Bundle the optional Goose runner and verified SO-101 example")
    args = parser.parse_args()
    if args.embodied_agent and not args.workspace:
        parser.error("The agent requires a workspace bundle")
    if args.workspace and (platform.system() not in {"Linux", "Windows"} or platform.machine().lower() not in {"x86_64", "amd64"}):
        parser.error("Workspace bundles require Linux or Windows x86_64")
    suffix = '.exe' if os.name == 'nt' else ''
    oi = args.oi.resolve()
    if run("git", "rev-parse", "HEAD", cwd=oi) != args.oi_revision:
        parser.error("OI checkout does not match --oi-revision")
    if run("git", "status", "--porcelain", "--untracked-files=no", cwd=oi):
        parser.error("Commit OI changes before packaging")
    if run("git", "status", "--porcelain", "--untracked-files=no"):
        parser.error("Commit FormaRust changes before packaging so native and WASM share an exact revision")
    # The wheel is a build-time source of the pinned engine, not a user runtime.
    mujoco = distribution("mujoco")
    if mujoco.version != "4.1.0":
        parser.error("Packaging requires the pinned build dependency mujoco==4.1.0")
    wasm_pin = json.loads((ROOT / "bindings/browser/package.json").read_text())["dependencies"]["@mujoco/mujoco"]
    if wasm_pin != mujoco.version:
        parser.error("Native and browser MuJoCo versions must match")
    engine = Path(mujoco.locate_file("mujoco"))
    with tempfile.TemporaryDirectory() as link_directory:
        link = Path(link_directory)
        if os.name == "nt":
            # The native service links against the import library supplied by the SDK.
            if not os.environ.get("MUJOCO_DYNAMIC_LINK_DIR"):
                parser.error("Windows builds require MUJOCO_DYNAMIC_LINK_DIR containing the MuJoCo 4.1.0 SDK import library")
        else:
            shutil.copy2(engine / "libmujoco.so.4.1.0", link / "libmujoco.so")
            os.environ["MUJOCO_DYNAMIC_LINK_DIR"] = str(link)
        run("cargo", "build", "--locked", "--release", "-p", "forma-service", "--features", "mujoco")
    if args.embodied_agent:
        run("cargo", "build", "--locked", "--release", "--manifest-path", "spikes/goose/Cargo.toml", "--bin", "live_reasoning", "-j", "2")
    bash = "bash"
    if os.name == "nt":
        # Git may resolve from cmd/, bin/, or mingw64/bin/ depending on PATH.
        git = Path(shutil.which("git")).resolve()
        candidates = [parent / suffix for parent in git.parents
                      for suffix in ("bin/bash.exe", "usr/bin/bash.exe")]
        bash = str(next((path for path in candidates if path.is_file()), ""))
        if not bash:
            raise RuntimeError(f"Git Bash not found beside {git}")
    run(bash, "scripts/build-browser.sh")
    run("npm", "ci", cwd=ROOT / "bindings/browser")
    if args.workspace:
        run("npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund", cwd=ROOT / "bindings/studio")
    build_dashboard(oi)
    wasm_digest = hashlib.sha256((ROOT / "bindings/browser/pkg/forma_wasm_bg.wasm").read_bytes()).hexdigest()
    if not any(hashlib.sha256(path.read_bytes()).hexdigest() == wasm_digest for path in (oi / "dist").rglob("*.wasm")):
        raise RuntimeError("Built dashboard does not contain the matching Rust WASM binary")
    with tempfile.TemporaryDirectory() as work:
        bundle = Path(work) / "forma-demo"
        (bundle / "bin").mkdir(parents=True)
        shutil.copy2(ROOT / ("target/release/forma-service" + suffix), bundle / ("bin/forma-service" + suffix))
        if os.name == "nt":
            shutil.copy2(engine / "mujoco.dll", bundle / "bin/mujoco.dll")
        else:
            (bundle / "lib").mkdir()
            shutil.copy2(engine / "libmujoco.so.4.1.0", bundle / "lib/libmujoco.so.4.1.0")
            run("patchelf", "--set-rpath", "$ORIGIN/../lib", str(bundle / "bin/forma-service"))
        # Keep the exact bindings for installed headless parity acceptance too.
        shutil.copytree(ROOT / "bindings/browser", bundle / "runtime",
                        ignore=shutil.ignore_patterns("*.tgz"))
        for entry in mujoco.files or []:
            if ".dist-info/licenses/" in str(entry):
                destination = bundle / "licenses/mujoco" / Path(entry).name
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(mujoco.locate_file(entry), destination)
        if args.embodied_agent:
            shutil.copy2(ROOT / ("spikes/goose/target/release/live_reasoning" + suffix), bundle / ("bin/live_reasoning" + suffix))
            run(sys.executable, "scripts/prepare-embodied-p56.py", str(bundle / "agent"), "--workspace-example")
            shutil.copy2(ROOT / "scripts/evaluate-embodied-session.py", bundle / "agent/evaluate.py")
            shutil.copy2(ROOT / "docs/embodied-p13-workspace.md", bundle / "agent/README.md")
        shutil.copytree(oi / "dist", bundle / "ui")
        shutil.copytree(ROOT / "fixtures", bundle / "fixtures")
        client = build_client(bundle / "wheels")
        if args.workspace:
            package_html_kits(bundle)
            shutil.copy2(ROOT / "scripts/forma_bootstrap.py", bundle / "forma_bootstrap.py")
            shutil.copy2(ROOT / "scripts/forma_portable.py", bundle / "forma_portable.py")
            shutil.copy2(ROOT / "scripts/run-forma.py", bundle / "run-forma.py")
            shutil.copy2(shutil.which("node"), bundle / ("bin/node" + suffix))
            (bundle / "mcp").mkdir()
            # Bundle the existing validated OI adapter and its dependencies, with no runtime npm install.
            entry = oi / ".forma-workspace-mcp.ts"
            try:
                shutil.copy2(ROOT / "scripts/workspace-mcp.ts", entry)
                run("node", "-e", "require('esbuild').buildSync({entryPoints:[process.argv[1]],bundle:true,platform:'node',format:'cjs',outfile:process.argv[2]})", str(entry), str(bundle / "mcp/workspace.cjs"), cwd=oi)
            finally:
                entry.unlink(missing_ok=True)
        sources = sorted(p for folder in ("crates", "python/forma_client") for p in (ROOT / folder).rglob("*") if p.is_file() and "__pycache__" not in p.parts)
        digest = hashlib.sha256()
        for path in sources:
            digest.update(str(path.relative_to(ROOT)).encode() + b"\0" + path.read_bytes())
        packages = json.loads(run("cargo", "metadata", "--format-version=1", "--locked", "--no-deps"))["packages"]
        if {package["version"] for package in packages} != {client["version"]}:
            raise RuntimeError("Rust packages and Python wheel must have the same release version")
        manifest = {"forma_version": client["version"], "protocol": "1", "oi_revision": args.oi_revision, "forma_source_sha256": digest.hexdigest(), "cargo_lock_sha256": hashlib.sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest(), "rustc": run("rustc", "--version"), "platform": platform.platform(), "libc": platform.libc_ver(), "history": "reset on reopen"}
        manifest["python_client"] = client
        manifest["runtime"] = {
            "forma_revision": run("git", "rev-parse", "HEAD"),
            "native_features": ["mujoco"], "native_mujoco": mujoco.version,
            "wasm_mujoco_package": wasm_pin,
            "wasm_bindgen": run("wasm-bindgen", "--version"),
            "node": run("node", "--version"),
            "wasm_sha256": wasm_digest,
            "native_sha256": hashlib.sha256((bundle / ("bin/forma-service" + suffix)).read_bytes()).hexdigest(),
        }
        if args.workspace:
            manifest["workspace_launcher"] = {"version": 1, "python": f"{sys.version_info.major}.{sys.version_info.minor}",
                "authoring": "rust", "startup": "passive", "platform": "windows-x86_64" if os.name == "nt" else "linux-x86_64"}
        if args.embodied_agent:
            manifest["embodied_agent"] = {"version": 1, "runner": "live_reasoning", "scene": "so101-manipulation",
                "lock_sha256": hashlib.sha256((ROOT / "spikes/goose/Cargo.lock").read_bytes()).hexdigest()}
        manifest["runtime"]["files"] = {
            path.relative_to(bundle).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
            for folder in ("bin", "lib", "runtime", "ui", "agent")
            for path in sorted((bundle / folder).rglob("*")) if path.is_file()
        }
        if args.workspace:
            manifest["runtime"]["files"].update(package_reference_projects(bundle))
        (bundle / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
        shutil.copy2(ROOT / ("docs/workspace-launcher.md" if args.workspace else "docs/installed-demo.md"), bundle / "README.md")
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with tarfile.open(args.output, "w:gz") as archive:
            archive.add(bundle, arcname="forma-demo")
    print(args.output.resolve())


if __name__ == "__main__":
    main()
