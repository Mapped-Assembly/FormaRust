"""Build an offline Linux x86_64 demo from an explicitly pinned OI checkout."""
from __future__ import annotations
import argparse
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

ROOT = Path(__file__).resolve().parents[1]


def run(*args: str, cwd: Path = ROOT) -> str:
    """Run a checked build step and return its text output."""
    command = list(args)
    if os.name == 'nt' and command[0] == 'npm':
        command = ['cmd.exe', '/d', '/s', '/c', 'npm', *command[1:]]
    return subprocess.check_output(command, cwd=cwd, text=True).strip()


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
    parser.add_argument("--with-motion-example", action="store_true", help="Include the existing isolated native motion example in a Linux workspace release")
    args = parser.parse_args()
    if args.with_motion_example and (not args.workspace_openforma_revision or os.name == "nt"):
        parser.error("--with-motion-example requires a Linux workspace bundle")
    if bool(args.openforma_wheel) != bool(args.openforma_version):
        parser.error("--openforma-wheel and --openforma-version must be supplied together")
    if args.openforma_wheel and not args.workspace_openforma_revision:
        parser.error("Release wheels require a general workspace bundle")
    if args.openforma_wheel:
        import zipfile
        from email.parser import BytesParser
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
    run("cargo", "build", "--locked", "--release")
    run("npm", "ci", cwd=oi)
    run("npm", "run", "build", cwd=oi)
    include_motion = bool(args.agent_openforma_revision or args.with_motion_example)
    if include_motion:
        run("npm", "run", "build:sdk", cwd=oi)
    with tempfile.TemporaryDirectory() as work:
        bundle = Path(work) / "forma-demo"
        (bundle / "bin").mkdir(parents=True)
        shutil.copy2(ROOT / ("target/release/forma-service" + suffix), bundle / ("bin/forma-service" + suffix))
        shutil.copytree(oi / "dist", bundle / "ui")
        shutil.copytree(ROOT / "fixtures", bundle / "fixtures")
        client_source = ROOT / "python"
        if args.openforma_wheel:
            client_source = Path(work) / "client"
            shutil.copytree(ROOT / "python", client_source, ignore=shutil.ignore_patterns("__pycache__", "*.egg-info"))
            adapter = client_source / "forma_client/authoring.py"
            source, count = re.subn(r'^SUPPORTED_OPENFORMA = .*$', 'SUPPORTED_OPENFORMA = ' + json.dumps(args.openforma_version), adapter.read_text(), flags=re.MULTILINE)
            if count != 1:
                raise RuntimeError("Expected one exact adapter compatibility pin")
            adapter.write_text(source)
        run(sys.executable, "-m", "pip", "wheel", "--no-deps", "--wheel-dir", str(bundle / "wheels"), str(client_source))
        if include_motion:
            shutil.copy2(shutil.which("node"), bundle / ("bin/node" + suffix))
            for folder in ("scripts", "server", "samples/articulated-agent"):
                (bundle / folder).mkdir(parents=True, exist_ok=True)
            shutil.copy2(oi / "scripts/agent-demo.mjs", bundle / "scripts/agent-demo.mjs")
            shutil.copy2(oi / "server/runtime-observer.mjs", bundle / "server/runtime-observer.mjs")
            shutil.copytree(oi / "dist-sdk", bundle / "dist-sdk")
            shutil.copytree(oi / "samples/articulated-agent", bundle / "samples/articulated-agent", dirs_exist_ok=True)
            (bundle / "package.json").write_text('{"type":"module"}\n')
            shutil.copy2(ROOT / "scripts/run-agent-demo.py", bundle / "run-agent-demo.py")
            shutil.copy2(ROOT / "docs/agent-demo.md", bundle / "AGENT-DEMO.md")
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
        manifest = {"forma_version": "0.1.0", "protocol": "1", "oi_revision": args.oi_revision, "forma_source_sha256": digest.hexdigest(), "cargo_lock_sha256": hashlib.sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest(), "rustc": run("rustc", "--version"), "platform": platform.platform(), "libc": platform.libc_ver(), "history": "reset on reopen"}
        if include_motion:
            manifest["agent_demo"] = {"python": f"{sys.version_info.major}.{sys.version_info.minor}",
                "openforma_revision": native_revision, "node": run("node", "--version"),
                "execution": "virtual ideal kinematics", "restart": "fresh run; previous evidence retained"}
        if args.workspace_openforma_revision:
            manifest["workspace_launcher"] = {"version": 1, "python": f"{sys.version_info.major}.{sys.version_info.minor}",
                "openforma_revision": args.workspace_openforma_revision, "startup": "passive", "platform": "windows-x86_64" if os.name == "nt" else "linux-x86_64"}
        if args.openforma_wheel:
            manifest["openforma_release"] = {"version": args.openforma_version,
                "wheel_sha256": hashlib.sha256(args.openforma_wheel.read_bytes()).hexdigest()}
        (bundle / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
        shutil.copy2(ROOT / ("docs/workspace-launcher.md" if args.workspace_openforma_revision else "docs/agent-demo.md" if args.agent_openforma_revision else "docs/installed-demo.md"), bundle / "README.md")
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with tarfile.open(args.output, "w:gz") as archive:
            archive.add(bundle, arcname="forma-demo")
    print(args.output.resolve())


if __name__ == "__main__":
    main()
