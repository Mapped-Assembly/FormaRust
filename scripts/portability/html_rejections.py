"""Exercise the installed live HTML publisher's preflight with repinned inputs."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile

from instance_motion import Json, digest, encode, fixture, write_package


def pin(cell: Json) -> None:
    """Keep the original machine, observation and XML hashes internally consistent."""
    config = cell["configuration.json"]
    config["artifacts"][0]["sha256"] = digest(cell["model.xml"])
    revision = digest(encode(config))
    cell["machine-package.json"]["adapter"]["configuration_sha256"] = revision
    cell["observation.json"]["identity"]["configuration_sha256"] = revision


def model(case: str) -> Json:
    """Build a native-valid checkpoint with one changed display feature."""
    cell = fixture("hinge", ("pivot-a", "pivot-b"), 0)
    xml = ET.fromstring(cell["model.xml"])
    world = xml.find("worldbody")
    body = world.find("body")
    if case in ("capsule", "hidden", "transparent"):
        # The shape only appears after MuJoCo resolves the default class.
        default = ET.SubElement(
            ET.SubElement(xml, "default"), "default", {"class": "cap"}
        )
        ET.SubElement(default, "geom", type="capsule")
        ET.SubElement(
            body,
            "geom",
            {"class": "cap"},
            size=".01 .02",
            group="3" if case == "hidden" else "0",
            rgba=".1 .2 .4 0" if case == "transparent" else ".1 .2 .4 1",
        )
    elif case == "world":
        ET.SubElement(world, "geom", type="box", size=".01 .02 .03")
    elif case in ("solid", "texture"):
        asset = ET.SubElement(xml, "asset")
        material = ET.SubElement(asset, "material", name="paint", rgba=".1 .3 .8 1")
        if case == "texture":
            ET.SubElement(
                asset,
                "texture",
                name="pattern",
                type="2d",
                builtin="checker",
                width="8",
                height="8",
            )
            material.set("texture", "pattern")
        body.find("geom").set("material", "paint")
    elif case == "comment":
        xml.append(ET.Comment(" exported from /home/private-marker/design "))
    else:
        raise ValueError(case)
    cell["model.xml"] = ET.tostring(xml, encoding="unicode")
    pin(cell)
    return cell


def altered(source: Path, dest: Path, case: str) -> None:
    """Repin a legacy one-model cursor to exercise semantic checks after ZIP checks."""
    with ZipFile(source) as archive:
        files = {name: archive.read(name).decode() for name in archive.namelist()}
    manifest = json.loads(files.pop("package.json"))
    cell = {
        key: json.loads(value) if key.endswith(".json") else value
        for key, value in files.items()
        if key != "run.json"
    }
    if case in {"binding", "mode"}:
        axis = cell["configuration.json"]["bindings"]["axis-pivot-a"]
        if case == "binding":
            axis.pop("actuator")
        else:
            axis["control"] = "velocity"
        pin(cell)
    else:
        cell["machine-package.json"]["metadata"] = {
            "credential": {"client_secret": "private-marker"},
            "session": {"session_id": "private-marker"},
            "host": {"source": "C:\\Users\\private-marker\\fixture"},
        }[case]
    with ZipFile(dest, "w", ZIP_DEFLATED) as archive:
        for name, value in cell.items():
            files[name] = value if isinstance(value, str) else encode(value)
        for name, data in files.items():
            archive.writestr(name, data)
            manifest["files"][name] = {
                "bytes": len(data.encode()),
                "sha256": digest(data),
            }
        archive.writestr("package.json", encode(manifest))


def check_rejections(service: Path, kit: Path, work: Path) -> dict[str, bool]:
    """Require specific rejections, no partial publication and no leaked input markers."""

    def invoke(*args: object) -> subprocess.CompletedProcess[str]:
        """Run the packaged binary with the test directory as its only working tree."""
        return subprocess.run(
            [service, "live", *map(str, args)],
            capture_output=True,
            text=True,
            cwd=work,
            timeout=60,
            check=False,
        )

    outcomes = {}
    errors = {
        "solid": "",
        "hidden": "",
        "transparent": "",
        "capsule": "unsupported visible geometry",
        "world": "unsupported visible geometry",
        "texture": "textures are unsupported",
        "comment": "Remove local paths",
        "binding": "Missing actuator binding",
        "mode": "Control mode does not match",
        "credential": "Remove credentials",
        "session": "live session authority",
        "host": "Remove local paths",
    }
    for case, reason in errors.items():
        archive = work / f"{case}.zip"
        if case in {"binding", "mode", "credential", "session", "host"}:
            altered(work / "solid.zip", archive, case)
        else:
            folder = work / case
            write_package(folder, model(case))
            saved = invoke("move", folder, "pivot-a", 72, 0, archive)
            assert saved.returncode == 0, (case, saved.stderr)
        output = work / f"{case}.html"
        result = invoke("html", archive, kit, output)
        assert "private-marker" not in result.stderr + result.stdout
        if reason:
            assert result.returncode and reason in result.stderr, (case, result.stderr)
            assert not output.exists() and not result.stdout
        else:
            assert result.returncode == 0 and output.is_file(), (case, result.stderr)
            output.unlink()
        outcomes[case] = True
    return outcomes
