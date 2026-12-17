"""Reject ambiguous client packages and incompatible authoring before startup."""
from __future__ import annotations

from email.parser import BytesParser
import hashlib
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import zipfile

from package_demo import build_client
from forma_portable import environment_python


def verify_client(root: Path, pin: str | None) -> Path:
    """Inspect the packaged optional dependency without importing the source tree."""
    client = build_client(root, pin)
    wheel, = root.glob("forma_rust_client-*.whl")
    with zipfile.ZipFile(wheel) as archive:
        path, = [name for name in archive.namelist() if name.endswith(".dist-info/METADATA")]
        headers = BytesParser().parsebytes(archive.read(path))
    assert hashlib.sha256(wheel.read_bytes()).hexdigest() == client["sha256"]
    assert headers["Version"] == client["version"] and headers["Version"] in wheel.name
    requirements = [value.replace(" ", "").replace("'", '"') for value in headers.get_all("Requires-Dist", [])]
    assert requirements == [f'openforma=={client["openforma_version"]};extra=="authoring"'], requirements
    return wheel


def main(release: Path) -> None:
    """Install the mismatched pair offline and verify a separate release wheel."""
    with TemporaryDirectory() as directory:
        root = Path(directory)
        preview = verify_client(root / "standalone", None)
        version = release.name.split("-")[1]
        bundled = verify_client(root / "bundled", version)
        assert bundled.name != preview.name
        environment = root / "client"
        subprocess.run([sys.executable, "-m", "venv", str(environment)], check=True)
        python = environment_python(environment)
        subprocess.run([str(python), "-m", "pip", "install", "--no-index", "--no-deps",
                        str(preview), str(release)], check=True, cwd=root)
        check = subprocess.run([str(python), "-I", "-m", "forma_client.authoring", "--check"],
                               cwd=root, capture_output=True, text=True, timeout=30)
        assert check.returncode and "DEPENDENCY_VERSION" in check.stderr, check
        assert f"imported {version}" in check.stderr and "fresh environment" in check.stderr, check
        assert "0.4.3+assetjobs.1" in check.stderr, check
        print(check.stderr.strip())
        print(json.dumps({"standalone": preview.name, "bundled": bundled.name}))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
