"""Qualify installed workcell projects on native, offline worker and Three.js hosts."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET

from html_rejections import pin
from instance_motion import Json, write_package
from live_checkpoint import cursor
from playwright.sync_api import Browser, sync_playwright
from project_hosts import compare_hosts
from project_rejections import check_rejections

# Change only a physical stop. The authored goal and predicates stay fixed.
STOPS = {
    "yard": (".//geom[@name='stop']", ".098 0 .04"),
    "rotary": (".//body[@name='rotary-stop']", "-.15 0.081 0"),
}


def digest(file: Path) -> str:
    """Hash original bytes, including every checkpoint attachment."""
    return hashlib.sha256(file.read_bytes()).hexdigest()


def obstruct(project: Path) -> None:
    """Move the stop into the path and renew the workcell's existing content pins."""
    cell = {
        p.name: json.loads(p.read_bytes()) if p.suffix == ".json" else p.read_text()
        for p in project.iterdir()
    }
    selector, position = STOPS[project.name]
    model = ET.fromstring(cell["model.xml"])
    (stop,) = model.findall(selector)
    assert stop.get("pos") != position
    stop.set("pos", position)
    cell["model.xml"] = ET.tostring(model, encoding="unicode") + "\n"
    pin(cell)
    cell["project.json"]["configuration_sha256"] = cell["machine-package.json"][
        "adapter"
    ]["configuration_sha256"]
    write_package(project, cell)


def native(service: Path, kit: Path, project: Path, out: Path) -> Json:
    """Run before installing the viewer. Require identical bytes after adding the kit."""
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        exe = shutil.copy2(service, root / "forma-service")
        lib = "libmujoco.so.4.1.0"
        search = map(Path, os.environ["LD_LIBRARY_PATH"].split(os.pathsep))
        shutil.copy2(next(p / lib for p in search if (p / lib).is_file()), root / lib)
        shutil.copytree(project, root / "inputs")

        def run(dest: str, *flags: str) -> Json:
            """Use no service, browser tools, legacy packages or checkout on PATH."""
            reply = subprocess.run(
                [exe, "live", "project", "inputs", dest, *flags],
                cwd=root,
                env={"LD_LIBRARY_PATH": tmp, "PATH": tmp},
                capture_output=True,
                text=True,
                timeout=90,
                check=False,
            )
            assert reply.returncode == 0, reply.stderr
            return json.loads(reply.stdout)

        result = run("plain")
        shutil.copytree(kit, root / "kit")
        assert run("export", "--html", "kit") == result
        for name in ("start.forma.zip", "final.forma.zip", "result.json"):
            assert (root / "plain" / name).read_bytes() == (
                root / "export" / name
            ).read_bytes()
        assert not (root / "plain/world.html").exists()
        shutil.copytree(root / "export", out)
    assert result == json.loads((out / "result.json").read_bytes())
    assert result["project_sha256"] == digest(project / "project.json")
    assert result["start_sha256"] == digest(out / "start.forma.zip")
    assert result["final_sha256"] == digest(out / "final.forma.zip")
    return result


def trial(
    browser: Browser,
    service: Path,
    kit: Path,
    source: Path,
    out: Path,
    blocked: bool,
) -> Json:
    """Require real motion, independent physical evidence and identical return bytes."""
    out.mkdir()
    project = shutil.copytree(source, out / source.name)
    if blocked:
        obstruct(project)
    spec = json.loads((project / "project.json").read_bytes())
    result = native(service, kit, project, out / "native")
    initial = out / "native/start.forma.zip"
    final = out / "native/final.forma.zip"
    start, end = cursor(initial), cursor(final)
    assert start["tick"] == 0 and end["tick"] == result["tick"] > 0
    assert start["integration"] != end["integration"]
    assert len(start["moves"]) == len(end["moves"]) == 1
    assert start["moves"][0]["request"] == end["moves"][0]["request"]
    assert end["moves"][0]["request"]["parameters"] == {"position": spec["position"]}
    assert start["target"] == end["target"] == result["target"]
    assert start.get("lineage", []) == end.get("lineage", [])
    assert end["target"]["instance_id"] == spec["instance"]
    assert end["target"]["configuration_sha256"] == spec["configuration_sha256"]
    assert result["accepted"] is not blocked
    assert (
        result["motion"]
        == end["moves"][0]["status"]
        == ("timed_out" if blocked else "completed")
    )
    transfer = spec["acceptance"] == "confirmed_transfer"
    if transfer:
        stock = end["inventory"]
        assert stock == result["inventory"]
        assert len(start["inventory"]["reservations"]) == 1
        assert stock["transfer"]["driver_contact"]
        if blocked:
            assert result["rejection"] == "UNCONFIRMED"
            for key in ("reservations", "lots", "history", "receipts", "revision"):
                assert stock[key] == start["inventory"][key]
            assert stock["transfer"]["decision"] is None
        else:
            assert not stock["reservations"] and not stock["lots"]
            assert stock["transfer"]["status"] == "delivered"
            assert stock["transfer"]["stable_samples"] >= 10
            (event,) = stock["history"]["events"]
            assert (
                event["action"]["kind"] == "dispatch" and event["tick"] == end["tick"]
            )
    else:
        assert result["inventory"] is None
        feedback = result["feedback"]
        assert feedback["positions"]["axis-pivot-b"] == 0
        force = feedback["observations"].get('contact:["arm","stop"]', 0)
        assert (force > 0) == blocked
        error = abs(feedback["positions"]["axis-pivot-a"] - spec["position"])
        assert (error > 0.1) == blocked

    worker = out / "wasm"
    worker.mkdir()
    checks = compare_hosts(
        browser, out / "native/world.html", initial, worker, transfer
    )
    assert checks.pop("final_feedback") == result["feedback"], (
        "Native and worker observations diverged"
    )
    assert checks["seed_sha256"] == result["start_sha256"]
    assert checks["checkpoint_sha256"] == result["final_sha256"]
    assert checks["tick"] == result["tick"]
    for save in ("headless.zip", "three.zip"):
        returned = worker / save
        assert returned.read_bytes() == final.read_bytes(), save
        # Native reconstruction replays the receipt and decision rather than
        # trusting a cursor whose inventory was simply copied into a ZIP.
        reply = subprocess.check_output(
            [service, "live", "inspect", returned], timeout=60
        )
        assert json.loads(reply)["tick"] == end["tick"]
    return {
        **checks,
        "acceptance": result["acceptance"],
        "accepted": result["accepted"],
        "motion": result["motion"],
        "rejection": result["rejection"],
        "position": result["feedback"]["positions"][end["target"]["axis"]],
        "unit": spec["unit"],
        "exact_native_checkpoint": True,
    }


def verify(
    browser: Browser, service: Path, kit: Path, fixtures: Path, out: Path
) -> Json:
    """Test both project profiles from one installation with unchanged commands."""
    out.mkdir(parents=True)
    with TemporaryDirectory() as temp:
        rejections = check_rejections(service, fixtures / "yard", Path(temp))
    cases: Json = {}
    summary = [
        "## Renderer independence",
        "",
        "| Project | Tick | Final position | Accepted | Three.js draws | No-view draws | Identical final saves |",
        "| --- | ---: | ---: | --- | ---: | ---: | --- |",
    ]
    for name in STOPS:
        for blocked in (False, True):
            key = name + ("-blocked" if blocked else "-clear")
            case = trial(browser, service, kit, fixtures / name, out / key, blocked)
            cases[key] = case
            draws = case["webgl_draws"]
            summary.append(
                f"| {key} | {case['tick']} | {case['position']:.3f} {case['unit']} | "
                f"{case['accepted']} | {draws['three']} | {draws['headless']} | Yes |"
            )
            print(key, case["tick"], case["checkpoint_sha256"], flush=True)
        assert (
            cases[name + "-clear"]["seed_sha256"]
            != cases[name + "-blocked"]["seed_sha256"]
        )
    report = {
        "schema_id": "forma.renderer-independence/1",
        "service_sha256": digest(service),
        "runtime": json.loads((kit / "runtime.json").read_bytes()),
        "chromium": browser.version,
        "rejected_inputs": rejections,
        "cases": cases,
    }
    summary += [
        "",
        "Three independent live results agree byte for byte, including the native run before the viewer kit was present.",
        f"The CLI rejected all {len(rejections)} invalid requests without publishing a result.",
        "",
    ]
    (out / "report.json").write_text(
        json.dumps(report, indent=2) + "\n", encoding="utf-8"
    )
    (out / "summary.md").write_text("\n".join(summary), encoding="utf-8")
    return report


def main() -> None:
    """Run from a build tree using the same comparison as installed release CI."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("service", type=Path)
    parser.add_argument("kit", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    fixtures = Path(__file__).resolve().parents[2] / "fixtures/projects126"
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        verify(
            browser,
            args.service.resolve(),
            args.kit.resolve(),
            fixtures,
            args.output.resolve(),
        )
        browser.close()


if __name__ == "__main__":
    main()
