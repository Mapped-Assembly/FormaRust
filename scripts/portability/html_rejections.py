"""Exercise the installed live HTML publisher's preflight with repinned inputs."""

from __future__ import annotations

import json
import shutil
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


def check_capabilities(manifest: Json) -> None:
    """Audit only the modes actually reachable from this installed artifact."""
    capabilities = manifest["capabilities"]
    assert capabilities["schema"] == "forma.html-capabilities/1"
    assert capabilities["seed"] == {"applicable": False, "value": None}
    assert capabilities["network_required"] is False
    assert capabilities["model_required"] is False
    checkpoint = capabilities["checkpoint"]
    assert checkpoint["format"] == "forma.scene-package/2"
    if checkpoint["profiles"] == ["eco-retention/1"]:
        assert checkpoint["eco"] == "EcoIR" and "mujoco" not in checkpoint
    else:
        assert checkpoint["mujoco"] == manifest["runtime"]["mujoco"] == "4.1.0"
    assert checkpoint["explicit_resume"] is True and checkpoint["condition"]
    requirements = capabilities["requires"]
    source = capabilities["provenance"]
    modes = capabilities["modes"]
    assert {"Worker", "WebAssembly", "SubtleCrypto", "DecompressionStream"} <= set(
        requirements["live"]
    )
    assert source["live"] == "simulated"
    if manifest["format"] == "forma.delivery-html/1":
        assert manifest["modes"] == ["live", "replay"]
        assert modes == {"live": 1, "agent": 0, "recorded_replay": 1}
        assert checkpoint["profiles"] == ["interactive-transfer/1"]
        assert source["recorded_replay"] == "native_recording"
        assert "Canvas2D" in requirements["recorded_replay"]
        assert {"Worker", "WebAssembly", "WebGL2"}.isdisjoint(
            requirements["recorded_replay"]
        )
    else:
        assert manifest["format"] == "forma.live-html/1"
        worlds = manifest["worlds"]
        can_run = int(any(w["agent_eligible"] for w in worlds))
        assert (
            modes
            == manifest["modes"]
            == {"live": 1, "agent": can_run, "recorded_replay": can_run}
        )
        assert checkpoint["profiles"] == sorted({w["profile"] for w in worlds})
        for world in worlds:
            assert world["requires"] == requirements["live"]
            assert world["engine"] == checkpoint.get("eco", checkpoint.get("mujoco"))
            assert world["checkpoint"] == checkpoint["format"]
            if world["lineage"] or world["tick"]:
                assert not world["agent_eligible"]
        if can_run:
            assert source["recorded_replay"] == "session_recording"
            assert source["agent"] == "simulated_local_policy"
        if manifest["sequence"]:
            assert source["staging"] == "scripted"
    enabled = {name for name, version in modes.items() if version}
    assert set(requirements) == enabled == set(source) - {"staging"}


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
        "capsule": "unsupported visible geometry (type 3). Use a body-local sphere, cylinder, box or mesh.",
        "world": "unsupported visible geometry (type 6). Use a body-local sphere, cylinder, box or mesh.",
        "texture": "material: textures are unsupported. Use a solid RGBA color.",
        "comment": "Remove local paths",
        "binding": ".actuator: Missing actuator binding. Name the corresponding model actuator.",
        "mode": ".control: Control mode does not match the declared axis. Use position control.",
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
            check_capabilities(json.loads(result.stdout))
            output.unlink()
        outcomes[case] = True

    # A continued or forked goal can be advanced manually, but cannot
    # authorize a fresh agent or replay a trace that has never been run.
    original = work / "solid.zip"
    for case, args in (
        ("resumed", ("resume", original, 1)),
        ("fork", ("fork", original)),
    ):
        source = work / f"{case}.zip"
        saved = invoke(*args, source)
        assert saved.returncode == 0, saved.stderr
        output = work / f"{case}.html"
        result = invoke("html", source, kit, output)
        assert result.returncode == 0, result.stderr
        manifest = json.loads(result.stdout)
        check_capabilities(manifest)
        assert manifest["modes"] == {"live": 1, "agent": 0, "recorded_replay": 0}
        assert bool(manifest["worlds"][0]["lineage"]) == (case == "fork")
        output.unlink()
        outcomes[case] = True

    # Reject inconsistent runtime pins before publishing any HTML.
    clone = work / "incompatible"
    shutil.copytree(kit, clone)
    pins = json.loads((kit / "runtime.json").read_bytes())
    for key in ("schema", "mujoco", "version", "revision"):
        (clone / "runtime.json").write_text(
            json.dumps({**pins, key: ""}), encoding="utf-8"
        )
        output = work / f"bad-{key}.html"
        failed = invoke("html", original, clone, output)
        assert failed.returncode and not failed.stdout and not output.exists()
        assert f"runtime.{key}:" in failed.stderr
        assert "install" in failed.stderr.lower() and "kit" in failed.stderr
        outcomes[f"runtime.{key}"] = True
    return outcomes
