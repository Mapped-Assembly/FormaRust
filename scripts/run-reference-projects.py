"""Run the transfer, assembly and moisture controls from an installed Forma workspace."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import runpy
import subprocess
import sys
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
BUNDLE = SCRIPTS.parent
SERVICE = BUNDLE / ("bin/forma-service.exe" if os.name == "nt" else "bin/forma-service")
ENGINE = BUNDLE / ("bin/mujoco.dll" if os.name == "nt" else "lib/libmujoco.so.4.1.0")


def check_install() -> tuple[str, str]:
    """Check the installed drivers, native engine, Rust executable and fixture pins."""
    runtime = json.loads((BUNDLE / "manifest.json").read_bytes())["runtime"]
    revision = runtime["forma_revision"]
    hashes = runtime["files"]
    if (
        not re.fullmatch("[0-9a-f]{40}", revision)
        or "mujoco" not in runtime["native_features"]
        or runtime["native_mujoco"] != "4.1.0"
        or runtime["native_sha256"] != hashes[SERVICE.relative_to(BUNDLE).as_posix()]
    ):
        raise ValueError("Inconsistent workspace runtime identity")

    # Validate the whole pinned set, including missing files. Extra Python
    # modules must not silently override one of the bundled drivers.
    folders = (
        "scripts",
        "fixtures/feedback-transfer",
        "fixtures/grasp-gantry",
        "fixtures/production/locator",
        "fixtures/eco",
    )
    files = {SERVICE, ENGINE}
    for folder in folders:
        files.update(
            p for p in (BUNDLE / folder).rglob("*") if p.is_file() and "__pycache__" not in p.parts
        )
    actual = {
        p.relative_to(BUNDLE).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest() for p in files
    }
    prefixes = tuple(name + "/" for name in folders)
    expected = {
        name: digest
        for name, digest in hashes.items()
        if name.startswith(prefixes) or BUNDLE / name in (SERVICE, ENGINE)
    }
    for name in sorted(actual.keys() | expected.keys()):
        if actual.get(name) != expected.get(name):
            raise ValueError(f"Installed file mismatch: {name}")
    return revision, runtime["native_sha256"]


def run_driver(name: str, output: Path) -> None:
    """Invoke an existing reference CLI in this isolated interpreter."""
    script = SCRIPTS / name
    previous = sys.argv
    try:
        sys.argv = [str(script), str(SERVICE), str(output)]
        runpy.run_path(str(script), run_name="__main__")
    finally:
        sys.argv = previous


def retention(output: Path) -> None:
    """Run the installed paired study and recheck every field of the saved result."""
    fixture = BUNDLE / "fixtures/eco"
    request = {
        "document": json.loads((fixture / "retention.json").read_bytes()),
        "scene": json.loads((fixture / "scene.json").read_bytes()),
    }
    result = subprocess.check_output(
        [SERVICE, "eco-evaluate"], input=json.dumps(request).encode(), timeout=30
    )
    output.mkdir()
    path = output / "retention.json"
    package = {"request": request, "result": json.loads(result)}
    path.write_text(json.dumps(package, allow_nan=False, indent=2) + "\n", encoding="utf-8")
    verified = subprocess.check_output([SERVICE, "eco-verify"], input=path.read_bytes(), timeout=30)
    if json.loads(verified) != {
        "verified": True,
        "study_id": request["document"]["id"],
    }:
        raise ValueError("Unverified moisture study")

    # Challenge one failed comparison in memory, leaving the saved evidence untouched.
    summaries = [case["summary"] for case in package["result"]["scenarios"]]
    if {summary["status"] for summary in summaries} != {"passed", "failed"}:
        raise ValueError("Moisture controls did not discriminate")
    failed = next(summary for summary in summaries if summary["status"] == "failed")
    failed["status"] = "passed"
    altered = subprocess.run(
        [SERVICE, "eco-verify"],
        input=json.dumps(package).encode(),
        capture_output=True,
        check=False,
        timeout=30,
    )
    (output / "forged-verdict.stderr").write_bytes(altered.stderr)
    if altered.returncode == 0 or altered.stdout or b"ECO_MISMATCH" not in altered.stderr:
        raise ValueError("Installed verifier did not reject fabricated moisture success")


def write_recording(output: Path, revision: str, service_sha256: str) -> None:
    """Bind the replay to this verified install and publish the exact bytes for export."""
    from reference_recording import recording

    record = recording(output)
    if record["revision"] != revision or record["service_sha256"] != service_sha256:
        raise ValueError("Evidence belongs to a different workspace build")
    data = json.dumps(
        record,
        ensure_ascii=False,
        allow_nan=False,
        sort_keys=True,
        separators=(",", ":"),
    ).encode()
    (output / "recording.json").write_bytes(data)
    (output / "recording.sha256").write_bytes(hashlib.sha256(data).hexdigest().encode() + b"\n")


def main() -> None:
    """Write fresh evidence without importing from the checkout or editing the installation."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="New directory outside the workspace bundle")
    args = parser.parse_args()
    output = args.output.resolve()
    if output.is_relative_to(BUNDLE) or output.exists():
        parser.error("Choose a fresh output directory outside the installed bundle")
    if not __debug__:
        parser.error("Evidence checks require Python assertions")

    revision, service_sha256 = check_install()
    sys.dont_write_bytecode = True
    sys.path[:0] = [str(SCRIPTS), str(SCRIPTS / "html")]
    os.environ.pop("LD_LIBRARY_PATH", None)
    # Existing drivers record GITHUB_SHA or consult git. Pin the packaged build instead.
    os.environ["GITHUB_SHA"] = revision
    output.mkdir(parents=True)
    os.chdir(output)
    run_driver("html/verify_physical.py", output / "physical")
    run_driver("verify-locator.py", output / "assembly")
    run_driver("check-locator-evidence.py", output / "assembly")
    retention(output / "retention")
    write_recording(output, revision, service_sha256)
    print(f"Reproduced transfer, assembly and retention at {revision}")


if __name__ == "__main__":
    main()
