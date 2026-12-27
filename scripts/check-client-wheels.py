"""Inspect the actual release archive and installed interpreter for CAD dependencies."""
from __future__ import annotations

from email.parser import BytesParser
import importlib.metadata
import importlib.util
import io
import json
from pathlib import Path
import re
import sys
import tarfile
import zipfile


def check(archive: Path) -> None:
    """Fail on extra wheels, legacy libraries, Python bridges or dependency metadata."""
    forbidden = re.compile(r"^(?:openforma|opencad|formacad|cadquery|occt|ocp|pythonocc|OCC[.]|(?:lib)?TK(?:ernel|STEP|DESTEP|BRep|Geom|Math|TopAlgo|BO))", re.I)
    with tarfile.open(archive) as package:
        names = [item.name for item in package if item.isfile()]
        for name in names:
            if any(forbidden.match(part) for part in Path(name).parts) and not (name.startswith("forma-demo/fixtures/surface177/occt/") and name.endswith(".step")):
                raise ValueError(f"Unexpected CAD payload {name}")
        wheel, = [name for name in names if name.endswith(".whl")]
        stream = package.extractfile(wheel)
        if stream is None:
            raise ValueError("Missing wheel")
        with zipfile.ZipFile(io.BytesIO(stream.read())) as client:
            meta, = [name for name in client.namelist() if name.endswith(".dist-info/METADATA")]
            metadata = BytesParser().parsebytes(client.read(meta))
            if metadata["Name"] != "forma-rust-client" or metadata.get_all("Requires-Dist"):
                raise ValueError("Unexpected package or transitive dependencies")
            for name in client.namelist():
                if name.endswith(("authoring.py", ".pyd", ".dll", ".so")) or forbidden.match(Path(name).name):
                    raise ValueError(name)
    installed = sorted(dist.metadata["Name"] for dist in importlib.metadata.distributions())
    if set(installed) - {"pip", "setuptools", "wheel", "forma-rust-client"} or "forma-rust-client" not in installed:
        raise ValueError(installed)
    for module in ("forma_core", "formacad", "cadquery", "OCP", "OCC", "forma_client.authoring"):
        if importlib.util.find_spec(module) is not None:
            raise ValueError(module)
    print(json.dumps(dict(files=len(names), wheel=wheel, installed=installed)))


if __name__ == "__main__":
    check(Path(sys.argv[1]))
