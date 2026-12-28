"""Exercise only the files unpacked on this host, with fresh native controls."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import subprocess
import sys
from importlib.metadata import version
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent
WINDOWS = sys.platform == "win32"
BINARY = ROOT / "bin" / ("forma-service.exe" if WINDOWS else "forma-service")
STUDIO = ROOT / "studio.html"


def verify(revision: str) -> dict[str, Any]:
    """Refuse mismatched platforms, revisions, extra files and damaged payloads."""
    if not __debug__ or not sys.flags.isolated:
        raise RuntimeError("Run with python -I and assertions enabled")
    manifests = {}
    expected = {"common.json", "native.json"}
    for name, system in (("native", platform.system()), ("common", "portable")):
        manifest = json.loads((ROOT / f"{name}.json").read_bytes())
        if manifest["revision"] != revision or manifest["system"] != system:
            raise ValueError(f"Wrong revision or platform in {name}")
        for key, digest in manifest["files"].items():
            path = ROOT / key
            if (
                key in expected
                or not path.resolve().is_relative_to(ROOT)
                or path.is_symlink()
            ):
                raise ValueError(f"Unexpected path {key}")
            if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
                raise ValueError(f"Changed file {key}")
            expected.add(key)
        manifests[name] = manifest
    actual = {p.relative_to(ROOT).as_posix() for p in ROOT.rglob("*") if p.is_file()}
    if actual != expected:
        raise ValueError(f"Unexpected installation contents {actual ^ expected}")
    return manifests


def exercise(output: Path) -> None:
    """Run trusted test drivers with no checkout, externally selected service or model."""
    if not WINDOWS:
        BINARY.chmod(0o755)
    env = {
        k: v
        for k, v in os.environ.items()
        if k.upper()
        in {
            "SYSTEMROOT",
            "WINDIR",
            "TEMP",
            "TMP",
            "TMPDIR",
            "HOME",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
            "CHROME_PATH",
            "PLAYWRIGHT_BROWSERS_PATH",
            "LANG",
        }
    }
    env.update(
        FORMA_NATIVE_BIN=str(BINARY),
        PYTHONDONTWRITEBYTECODE="1",
        PYTHONUTF8="1",
        PATH=os.pathsep.join(
            [
                str(BINARY.parent),
                str(Path(env["SYSTEMROOT"]) / "System32") if WINDOWS else os.defpath,
            ]
        ),
    )
    if not WINDOWS:
        env["LD_LIBRARY_PATH"] = str(BINARY.parent)

    def run(driver: str, *args: Path | str, report: str | None = None) -> None:
        """Propagate driver failures and preserve structured stdout when requested."""
        print(f"Running {driver}", flush=True)
        result = subprocess.run(
            [sys.executable, ROOT / "scripts" / f"{driver}.py", *args],
            cwd=output,
            env=env,
            check=True,
            timeout=900,
            stdout=subprocess.PIPE if report else None,
        )
        if report:
            json.loads(result.stdout)
            (output / report).write_bytes(result.stdout)

    run("portability/instance_cad", output / "cad")
    run("portability/studio_sessions", "--studio", STUDIO, report="sessions.json")
    run("portability/live_checkpoint", STUDIO, output / "checkpoint")
    verification = output / "verification"
    controls = output / "controls"
    run(
        "verify-locator",
        BINARY,
        verification,
        "--batch",
        ROOT / "fixtures/production/locator/batch.json",
    )
    run("compare-locator", BINARY, verification, controls)
    run("spacer-handoff", BINARY, STUDIO, verification, controls, output / "handoff")


def main() -> None:
    """Keep measured results independent from the immutable installed set."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("revision")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    manifests = verify(args.revision)
    output = args.output.resolve()
    if output.is_relative_to(ROOT):
        raise ValueError("Provide a fresh output directory outside the installation")
    output.mkdir(parents=True)
    exercise(output)
    assert verify(args.revision) == manifests
    report = {
        "platform": platform.platform(),
        "python": platform.python_version(),
        "playwright": version("playwright"),
        "artifacts": manifests,
    }
    for key, path in (
        ("cad", "cad/report.json"),
        ("checkpoint", "checkpoint/report.json"),
        ("sessions", "sessions.json"),
        ("spacers", "handoff/comparison.json"),
    ):
        report[key] = json.loads((output / path).read_bytes())
    # The frozen fixture writer uses host line endings. Preserve its raw hashes
    # in spacers.inputs and compare LF-normalized JSON across operating systems.
    fixture = output / "verification/assembled/fixture"
    normalized = {}
    for name, expected in report["spacers"]["inputs"].items():
        raw = (fixture / name).read_bytes()
        assert hashlib.sha256(raw).hexdigest() == expected
        if name.endswith(".json"):
            raw = raw.replace(b"\r\n", b"\n")
        normalized[name] = hashlib.sha256(raw).hexdigest()
    report["fixture_lf_sha256"] = normalized
    assert report["sessions"]["offline"]
    assert {
        k: v["handoff_conforming"] for k, v in report["spacers"]["arms"].items()
    } == {"present": 2, "removed": 0, "restored": 2}
    (output / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print("Verified", platform.system(), args.revision)


if __name__ == "__main__":
    main()
