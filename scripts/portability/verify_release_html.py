"""Qualify offline HTML using only the installed release for export and simulation."""

from __future__ import annotations

import argparse
import base64
import gzip
import hashlib
import io
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any
from zipfile import ZipFile

Json = dict[str, Any]
ASSETS = {"viewer", "worker", "forma", "mujoco", "notices"}
PROFILES = ("live-kit", "delivery-kit")


def sha(data: bytes) -> str:
    """Return the digest of the exact published bytes."""
    return hashlib.sha256(data).hexdigest()


def check_package(bundle: Path, service: Path) -> Json:
    """Verify both kits against the installed files and release manifest."""
    build = json.loads((bundle / "manifest.json").read_bytes())
    runtime = build["runtime"]
    files = runtime["files"]

    def checked(path: Path) -> bytes:
        """Use the same release pins as the workspace installer."""
        data = path.read_bytes()
        key = path.relative_to(bundle).as_posix()
        assert sha(data) == files[key], key
        return data

    assert sha(checked(service)) == runtime["native_sha256"]
    assert runtime["native_mujoco"] == runtime["wasm_mujoco_package"] == "4.1.0"
    for project in ("yard", "rotary"):
        for name in (
            "project.json",
            "machine-package.json",
            "configuration.json",
            "observation.json",
            "model.xml",
        ):
            checked(bundle / "fixtures/projects126" / project / name)
    engine = checked(bundle / "runtime/node_modules/@mujoco/mujoco/mujoco.wasm")
    profiles = {}
    for name in PROFILES:
        kit = bundle / "runtime" / name
        meta = json.loads(checked(kit / "runtime.json"))
        assert meta["schema"] == f"forma.{name}/1"
        assert meta["version"] == build["forma_version"]
        assert meta["revision"] == runtime["forma_revision"]
        assert meta["mujoco"] == runtime["native_mujoco"]
        assert set(meta["hashes"]) == ASSETS
        for asset, digest in meta["hashes"].items():
            data = checked(kit / f"{asset}.gz")
            assert sha(data) == digest
            raw = gzip.decompress(data)
            assert raw
            if asset == "forma":
                assert sha(raw) == runtime["wasm_sha256"]
                assert not re.search(
                    rb"/(?:home|Users|workspace)/|[A-Za-z]:[\\/]Users[\\/]", raw
                )
            elif asset == "mujoco":
                assert raw == engine
            elif asset == "notices":
                assert b"three.js" in raw and b"Apache License" in raw
        profiles[name] = meta
    return {
        "revision": runtime["forma_revision"],
        "native_sha256": runtime["native_sha256"],
        "wasm_sha256": runtime["wasm_sha256"],
        "kits": profiles,
    }


def audit_html(path: Path, kit: Json) -> None:
    """Independently verify the embedded runtime, checkpoints and disclosure boundary."""
    from html_rejections import check_capabilities

    html = path.read_bytes()

    def payload(name: str) -> bytes:
        """Decode the inert base64 payload exactly once."""
        marker = f'id="{name}">'.encode()
        assert html.count(marker) == 1, name
        start = html.index(marker) + len(marker)
        return base64.b64decode(
            html[start : html.index(b"</script>", start)], validate=True
        )

    manifest = json.loads(payload("manifest"))
    check_capabilities(manifest)
    assert manifest["runtime"] == kit
    for name, digest in kit["hashes"].items():
        assert sha(payload(name)) == digest
    if "worlds" in manifest:
        assert manifest["modes"] == {"live": 1, "agent": 1, "recorded_replay": 1}
        saves = [(f"world-{i}", row) for i, row in enumerate(manifest["worlds"])]
    else:
        assert manifest["format"] == "forma.delivery-html/1"
        saves = [(f"fork-{name}", row) for name, row in manifest["branches"].items()]
    forbidden = re.compile(
        rb'"/?(?:session_id|control_authority|access_token|api_key|client_secret|password)"\s*:'
        rb"|private-marker|/home/|/Users/|/workspace/|[A-Za-z]:[\\/]+Users[\\/]",
        re.IGNORECASE,
    )
    assert not forbidden.search(payload("manifest"))
    for key, row in saves:
        data = payload(key)
        assert sha(data) == row["source_sha256"], key
        with ZipFile(io.BytesIO(data)) as archive:
            assert "run.json" in archive.namelist()
            for member in archive.namelist():
                raw = archive.read(member)
                assert not forbidden.search(raw), (key, member)
                if member in row.get("files", {}):
                    assert sha(raw) == row["files"][member]


def exercise(bundle: Path, service: Path, output: Path, report: Json) -> None:
    """Compare both release workcells and the two delivery forks offline on Linux."""
    # Bind the shared CLI helpers before their first import. Never fall back
    # to a debug executable from the checkout.
    os.environ["FORMA_NATIVE_BIN"] = str(service)
    os.environ["LD_LIBRARY_PATH"] = str(bundle / "lib")
    from html_rejections import check_rejections
    from instance_motion import SERVICE
    from playwright.sync_api import sync_playwright
    from verify_live_html import qualify
    from verify_projects import verify as verify_projects
    from verify_yard import exercise as run_visit
    from verify_yard import export, references

    assert SERVICE.samefile(service)
    kit = bundle / "runtime/live-kit"
    with TemporaryDirectory() as tmp:
        report["preflight"] = check_rejections(service, kit, Path(tmp))
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        report["chromium"] = browser.version
        report["projects"] = verify_projects(
            browser, service, kit, bundle / "fixtures/projects126", output / "projects"
        )
        assert report["projects"]["runtime"] == report["kits"]["live-kit"]
        for html in (output / "projects").glob("*/native/world.html"):
            audit_html(html, report["kits"]["live-kit"])
        for name in ("yard", "rotary", "rotary-blocked"):
            with TemporaryDirectory() as tmp:
                report[name] = qualify(browser, kit, output, name, Path(tmp))
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            control = references(root)
            html = output / "dock.html"
            build = export(root, kit, html)
            visit = run_visit(browser, html, root, control)
            visit["build"] = build
            report["visit"] = visit
        browser.close()
    for path in output.glob("*.html"):
        audit_html(path, report["kits"]["live-kit"])

    # Reuse the fork test, including byte-for-byte comparison of both return saves.
    delivery = output / "delivery"
    subprocess.run(
        [
            sys.executable,
            Path(__file__).resolve().parents[1] / "html/verify_delivery_branches.py",
            service,
            bundle / "runtime/delivery-kit",
            delivery,
        ],
        check=True,
        timeout=480,
    )
    audit_html(delivery / "FormaRust-Delivery.html", report["kits"]["delivery-kit"])
    report["delivery_sha256"] = sha((delivery / "FormaRust-Delivery.html").read_bytes())
    report["inference"] = {"policy": "deterministic local", "model_calls": 0}


def summary(report: Json) -> str:
    """Separate file and startup measurements from solver and replay observations."""
    visit = report["visit"]
    costs = visit["native_benchmarks"]
    assert len(costs) == 9
    lines = [
        "## Installed offline HTML",
        "",
        "| Fixture | HTML bytes | Cold start (s) | Native resume (s) | Solver only (ms) | Result |",
        "| --- | ---: | ---: | ---: | ---: | --- |",
        (
            f"| Eight handoffs | {visit['build']['bytes']} | {visit['startup_s']:.3f} | "
            f"{sum(visit['native_resume_s'][:8]):.3f} | "
            f"{1000 * sum(c['solver_s'] for c in costs[:8]):.3f} | 8 dispatched |"
        ),
        (
            f"| Obstructed handoff | {visit['build']['bytes']} | — | "
            f"{visit['native_resume_s'][8]:.3f} | "
            f"{1000 * costs[8]['solver_s']:.3f} | Dispatch withheld |"
        ),
    ]
    for name in ("yard", "rotary", "rotary-blocked"):
        case = report[name]
        for i, result in enumerate(case["cases"]):
            lines.append(
                f"| {name} variant {i} | {case['bytes']} | {result['startup_s']:.3f} | "
                f"{result['native_resume_s']:.3f} | "
                f"{1000 * result['native_benchmark']['solver_s']:.3f} | {result['move']} |"
            )
    lines.extend(
        [
            "",
            "Native resume includes CLI launch, solver, restore and save. The yard total covers the eight nominal legs.",
            "Solver time sums only native MuJoCo `mj_step` and `mj_forward` calls during continuation.",
            "Each instrumented run produced the same checkpoint bytes as its ordinary CLI run.",
            f"The browser visit took {visit['browser_visit_s']:.3f} s for {visit['simulated_seconds']:.3f} simulated seconds.",
            f"Maximum sampled yard replay error was {visit['max_error_mm']:.6g} mm across 16 comparisons.",
            "The deterministic local policy required zero model calls.",
            "",
        ]
    )
    return "\n".join(lines)


def main() -> None:
    """Check an already installed workspace after its dashboard has stopped."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    bundle, output = args.bundle.resolve(), args.output.resolve()
    output.mkdir(parents=True)
    service = bundle / (
        "bin/forma-service.exe" if os.name == "nt" else "bin/forma-service"
    )
    report = check_package(bundle, service)
    if sys.platform.startswith("linux"):
        exercise(bundle, service, output, report)
        (output / "summary.md").write_text(summary(report), encoding="utf-8")
    (output / "report.json").write_text(
        json.dumps(report, indent=2) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
