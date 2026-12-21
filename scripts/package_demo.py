"""Build an offline Linux x86_64 demo from an explicitly pinned OI checkout."""
from __future__ import annotations
import argparse
from email.parser import BytesParser
import os
import hashlib
import json
import platform
import re
import sys
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import zipfile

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


def build_client(wheels: Path, openforma_version: str | None) -> dict[str, str]:
    """Build a clean client and record the pin and identity of the actual wheel."""
    with tempfile.TemporaryDirectory() as work:
        source = Path(work) / "client"
        shutil.copytree(ROOT / "python", source, ignore=shutil.ignore_patterns("__pycache__", "*.egg-info", "build", "dist"))
        requirement = source / "forma_client/openforma.txt"
        if openforma_version is not None:
            if not re.fullmatch(r"[0-9]+(?:[.][0-9]+){2}(?:[+][a-z0-9]+(?:[.][a-z0-9]+)*)?", openforma_version):
                raise ValueError("Expected a canonical OpenForma release or preview version")
            requirement.write_text(f"openforma=={openforma_version}\n", encoding="ascii")
        pin = requirement.read_text("ascii").strip().removeprefix("openforma==")
        run(sys.executable, "-m", "pip", "wheel", "--no-deps", "--wheel-dir", str(wheels.resolve()), str(source))
    wheel, = wheels.glob("forma_rust_client-*.whl")
    with zipfile.ZipFile(wheel) as archive:
        path, = [name for name in archive.namelist() if name.endswith(".dist-info/METADATA")]
        metadata = BytesParser().parsebytes(archive.read(path))
        if (metadata["Name"] != "forma-rust-client" or
                archive.read("forma_client/openforma.txt").decode("ascii").strip() != f"openforma=={pin}" or
                not metadata["Version"].endswith("+openforma." + pin.replace("+", ".local."))):
            raise RuntimeError("Client wheel does not match its authoring pin")
    return {"version": metadata["Version"], "openforma_version": pin,
            "sha256": hashlib.sha256(wheel.read_bytes()).hexdigest()}


def main() -> None:
    """Build the binary, locked UI and wheel, recording exact source fingerprints."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--oi", type=Path, required=True)
    parser.add_argument("--oi-revision", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--agent-openforma-revision", help="Include the offline articulated agent and this exact OpenForma commit")
    parser.add_argument("--workspace-openforma-revision", help="Include the general passive workspace launcher and this exact OpenForma commit")
    parser.add_argument("--openforma-wheel", type=Path, help="Exact locally built OpenForma release wheel")
    parser.add_argument("--openforma-version", help="Exact OpenForma version to validate in the bundled client")
    parser.add_argument("--embodied-agent", action="store_true", help="Bundle the optional Goose runner and verified SO-101 example")
    args = parser.parse_args()
    if args.embodied_agent and not args.workspace_openforma_revision:
        parser.error("The agent requires a workspace bundle")
    if args.agent_openforma_revision:
        parser.error("The duplicate execution demo is retired; use the FormaRust WASM UI or forma-service execute")
    if bool(args.openforma_wheel) != bool(args.openforma_version):
        parser.error("--openforma-wheel and --openforma-version must be supplied together")
    if args.openforma_wheel and not args.workspace_openforma_revision:
        parser.error("Release wheels require a general workspace bundle")
    if args.openforma_wheel:
        with zipfile.ZipFile(args.openforma_wheel) as wheel:
            metadata_paths = [name for name in wheel.namelist() if name.endswith('.dist-info/METADATA')]
            if len(metadata_paths) != 1:
                parser.error("Wheel must contain exactly one distribution")
            metadata = BytesParser().parsebytes(wheel.read(metadata_paths[0]))
            if metadata['Name'] != 'openforma' or metadata['Version'] != args.openforma_version:
                parser.error("Release wheel identity does not match the requested OpenForma version")
    if args.agent_openforma_revision and args.workspace_openforma_revision:
        parser.error("Choose an agent demo or a general workspace bundle")
    native_revision = args.agent_openforma_revision or args.workspace_openforma_revision
    if native_revision and (not re.fullmatch(r"[0-9a-f]{40}", native_revision) or platform.system() not in {"Linux", "Windows"} or platform.machine().lower() not in {"x86_64", "amd64"}):
        parser.error("Native bundles require Linux or Windows x86_64 and an exact OpenForma commit")
    if args.agent_openforma_revision and os.name == 'nt':
        parser.error('The articulated demo remains Linux-only; use the general workspace bundle on Windows')
    suffix = '.exe' if os.name == 'nt' else ''
    oi = args.oi.resolve()
    if run("git", "rev-parse", "HEAD", cwd=oi) != args.oi_revision:
        parser.error("OI checkout does not match --oi-revision")
    if run("git", "status", "--porcelain", "--untracked-files=no", cwd=oi):
        parser.error("Commit OI changes before packaging")
    if run("git", "status", "--porcelain", "--untracked-files=no"):
        parser.error("Commit FormaRust changes before packaging so native and WASM share an exact revision")
    # The wheel is a build-time source of the pinned engine, not a user runtime.
    from importlib.metadata import distribution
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
    run("npm", "ci", cwd=oi)
    # Replace the dashboard's development snapshot with this exact native source.
    with tempfile.TemporaryDirectory() as packed:
        result = json.loads(run("npm", "pack", "--json", "--pack-destination", packed, cwd=ROOT / "bindings/browser"))
        run("npm", "install", "--no-save", "--package-lock=false", str(Path(packed) / result[0]["filename"]), cwd=oi)
    if (oi / "node_modules/@forma/runtime/pkg/forma_wasm_bg.wasm").read_bytes() != (ROOT / "bindings/browser/pkg/forma_wasm_bg.wasm").read_bytes():
        raise RuntimeError("Dashboard WASM does not match the native source build")
    run("npm", "run", "build", cwd=oi)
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
        client = build_client(bundle / "wheels", args.openforma_version)
        if native_revision:
            shutil.copy2(ROOT / "scripts/forma_bootstrap.py", bundle / "forma_bootstrap.py")
            shutil.copy2(ROOT / "scripts/forma_portable.py", bundle / "forma_portable.py")
            if args.workspace_openforma_revision:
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
            run(sys.executable, "-m", "pip", "wheel", "--wheel-dir", str(bundle / "wheels"),
                (str(args.openforma_wheel.resolve()) + "[control]" if args.openforma_wheel else "openforma[control] @ https://github.com/Mapped-Assembly/OpenForma/archive/" + native_revision + ".zip"),
                "cadquery==2.8.0", "cadquery-ocp==7.9.3.1.1", "fastapi==0.141.1", "starlette==1.6.0")
        sources = sorted(p for folder in ("crates", "python/forma_client") for p in (ROOT / folder).rglob("*") if p.is_file() and "__pycache__" not in p.parts)
        digest = hashlib.sha256()
        for path in sources:
            digest.update(str(path.relative_to(ROOT)).encode() + b"\0" + path.read_bytes())
        manifest = {"forma_version": "0.2.0", "protocol": "1", "oi_revision": args.oi_revision, "forma_source_sha256": digest.hexdigest(), "cargo_lock_sha256": hashlib.sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest(), "rustc": run("rustc", "--version"), "platform": platform.platform(), "libc": platform.libc_ver(), "history": "reset on reopen"}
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
        if args.workspace_openforma_revision:
            manifest["workspace_launcher"] = {"version": 1, "python": f"{sys.version_info.major}.{sys.version_info.minor}",
                "openforma_revision": args.workspace_openforma_revision, "startup": "passive", "platform": "windows-x86_64" if os.name == "nt" else "linux-x86_64"}
        if args.embodied_agent:
            manifest["embodied_agent"] = {"version": 1, "runner": "live_reasoning", "scene": "so101-manipulation",
                "lock_sha256": hashlib.sha256((ROOT / "spikes/goose/Cargo.lock").read_bytes()).hexdigest()}
        if args.openforma_wheel:
            manifest["openforma_release"] = {"version": args.openforma_version,
                "wheel_sha256": hashlib.sha256(args.openforma_wheel.read_bytes()).hexdigest()}
        manifest["runtime"]["files"] = {
            path.relative_to(bundle).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
            for folder in ("bin", "lib", "runtime", "ui", "agent")
            for path in sorted((bundle / folder).rglob("*")) if path.is_file()
        }
        (bundle / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
        shutil.copy2(ROOT / ("docs/workspace-launcher.md" if args.workspace_openforma_revision else "docs/agent-demo.md" if args.agent_openforma_revision else "docs/installed-demo.md"), bundle / "README.md")
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with tarfile.open(args.output, "w:gz") as archive:
            archive.add(bundle, arcname="forma-demo")
    print(args.output.resolve())


if __name__ == "__main__":
    main()
