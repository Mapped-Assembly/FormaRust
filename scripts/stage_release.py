"""Stage the installer manifest and standalone client from a tested workspace."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import tarfile


def stage(archive: Path) -> Path:
    """Verify the clean-test receipt, package identity and wheel before staging."""
    receipt = json.loads(archive.with_suffix(".asset-slide.json").read_bytes())
    with archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if receipt["archive_sha256"] != digest:
        raise ValueError("Archive differs from the installed test")
    with tarfile.open(archive) as package:
        source = package.extractfile("forma-demo/manifest.json")
        if source is None:
            raise ValueError("Missing build manifest")
        build = json.load(source)
        version = build["forma_version"]
        launcher = build["workspace_launcher"]
        platform = launcher["platform"]
        names = {"linux-x86_64": "workspace.json", "windows-x86_64": "workspace-windows-x86_64.json"}
        if (platform not in names or archive.name != f"forma-workspace-{platform}.tar.gz"
                or launcher["python"] != "3.12" or build["protocol"] != "1"
                or not re.fullmatch(r"\d+\.\d+\.\d+", version)
                or build["python_client"]["version"] != version
                or receipt["revision"] != build["runtime"]["forma_revision"]):
            raise ValueError("Inconsistent platform, version or revision")
        filename = f"forma_rust_client-{version}-py3-none-any.whl"
        source = package.extractfile(f"forma-demo/wheels/{filename}")
        if source is None:
            raise ValueError("Missing client")
        wheel = source.read()
        if hashlib.sha256(wheel).hexdigest() != build["python_client"]["sha256"]:
            raise ValueError("Client checksum mismatch")
    url = f"https://github.com/Mapped-Assembly/FormaRust/releases/download/v{version}/{archive.name}"
    manifest = {"schema": 1, "protocol": "1", "python": "3.12",
                "platform": platform, "url": url, "sha256": digest}
    path = archive.with_name(names[platform])
    path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    if platform == "linux-x86_64":
        archive.with_name(filename).write_bytes(wheel)
    return path


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    print(stage(parser.parse_args().archive))
