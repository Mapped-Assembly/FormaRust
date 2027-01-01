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

from production_evidence import PRODUCTION, RESUME_PRODUCTION, production_evidence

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
    for project in (
        "yard", "rotary", "transfer-line", "shipping-yard", "locator", "mill", "microquad", "lab",
        "warehouse", "contention", *PRODUCTION,
    ):
        for name in (
            "project.json",
            "machine-package.json",
            "configuration.json",
            "observation.json",
            "model.xml",
        ):
            checked(bundle / "fixtures/projects126" / project / name)
    for name in ("project.json", "retention.json", "scene.json"):
        checked(bundle / "fixtures/projects126/moisture" / name)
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
        saves = [(f"world-{i}", row) for i, row in enumerate(manifest["worlds"])]
        assert saves
        agent = int(any(row["agent_eligible"] for _, row in saves))
        assert manifest["modes"] == {"live": 1, "agent": agent, "recorded_replay": agent}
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
            if "worlds" in manifest:
                run = json.loads(archive.read("run.json"))
                assert run["profile"] == row["profile"]
                # Only an unforked, tick-zero single goal can start an agent.
                assert row["agent_eligible"] == (
                    run["profile"] in {"interactive-position/1", "interactive-transfer/1"}
                    and run["tick"] == 0
                    and not run.get("lineage")
                    and len(run["moves"]) == 1
                )
            for member in archive.namelist():
                raw = archive.read(member)
                assert not forbidden.search(raw), (key, member)
                if member in row.get("files", {}):
                    assert sha(raw) == row["files"][member]


def exercise(
    bundle: Path, service: Path, output: Path, report: Json,
    group: str | None = None, shards: Path | None = None,
) -> None:
    """Check the installed projects, workcell controls and delivery forks offline."""
    # Bind the shared CLI helpers before their first import. Never fall back
    # to a debug executable from the checkout.
    os.environ["FORMA_NATIVE_BIN"] = str(service)
    os.environ["LD_LIBRARY_PATH"] = str(bundle / "lib")
    from html_rejections import check_rejections
    from instance_motion import SERVICE
    from playwright.sync_api import sync_playwright
    from verify_live_html import qualify
    from verify_projects import verify as verify_projects, write_shard
    from verify_sequence import exercise as run_sequence
    from verify_sequence import export, references

    assert SERVICE.samefile(service)
    kit = bundle / "runtime/live-kit"
    fixtures = bundle / "fixtures/projects126"
    if group is None:
        with TemporaryDirectory() as tmp:
            report["preflight"] = check_rejections(service, kit, Path(tmp))
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        report["chromium"] = browser.version
        if group is not None:
            write_shard(browser, service, kit, fixtures, output / "projects", group)
            browser.close()
            return
        report["projects"] = verify_projects(
            browser, service, kit, fixtures, output / "projects", shards=shards
        )
        assert report["projects"]["runtime"] == report["kits"]["live-kit"]
        for name, variants in PRODUCTION.items():
            assert variants
            for variant in ("clear", *variants):
                case = report["projects"]["cases"][f"{name}-{variant}"]
                assert case["accepted"] == (variant == "clear")
        assert {
            "locator-clear", "locator-missing", "moisture-paired", "moisture-rain-exclusion",
            "mill-clear", "mill-recovered", "mill-blocked", "mill-narrow",
            "mill-missed-film", "mill-missed-pack", "mill-slip", "mill-wrong-stop",
            "microquad-clear", "microquad-missed-drive", "microquad-misaligned",
            "microquad-missing-pin", "microquad-low-shoe",
            "lab-clear", "lab-mixed", "lab-mixed-held", "lab-missing-control",
            "lab-missed-pickup", "lab-blocked-drain",
            "warehouse-clear", "warehouse-priority", "warehouse-recovered",
            "warehouse-blocked", "warehouse-missed-pickup",
            "contention-clear", "contention-reversed", "contention-recovered",
            "contention-blocked", "contention-missing-clamp",
        } <= set(report["projects"]["cases"])
        for case, evidence in report["projects"]["cases"].items():
            folder = output / "projects" / case
            audit_html(folder / "native/world.html", report["kits"]["live-kit"])
            if case in RESUME_PRODUCTION:
                assert evidence["production_resume"]["exact_native_checkpoint"]
                audit_html(folder / "pending/native/world.html", report["kits"]["live-kit"])
            if "retry_fork" in evidence:
                audit_html(folder / "retry/retry.html", report["kits"]["live-kit"])
            if "proof_resume" in evidence:
                audit_html(folder / "proof/native/world.html", report["kits"]["live-kit"])
            if "fill_resume" in evidence:
                audit_html(folder / "fill/native/world.html", report["kits"]["live-kit"])
            if case in {"warehouse-recovered", "contention-recovered"}:
                assert evidence["jam_resume"]["exact_native_checkpoint"]
                audit_html(folder / "jam/native/world.html", report["kits"]["live-kit"])
        for name in ("yard", "rotary", "rotary-blocked"):
            with TemporaryDirectory() as tmp:
                report[name] = qualify(browser, kit, output, name, Path(tmp))
        # The sequence control exercises replay across separate P1 inputs.
        # All shipping-yard evidence comes from the installed batch above.
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            control = references(root, fixtures / "yard")
            html = output / "sequence.html"
            build = export(root, kit, html, fixtures / "yard")
            report["sequence"] = run_sequence(browser, html, root, control)
            report["sequence"]["build"] = build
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


def windows_trials(bundle: Path, service: Path, output: Path) -> Json:
    """Run the installed CLI and export the P3 projects without browser tools."""
    from lab_evidence import lab_evidence
    from microquad_evidence import microquad_evidence
    from mill_evidence import mill_evidence
    from routing_evidence import routing_evidence
    from trial_evidence import locator_evidence, moisture_evidence

    evidence = {}
    kit = bundle / "runtime/live-kit"
    for name in ("locator", "moisture", "mill", "microquad", "lab", "warehouse", "contention", *PRODUCTION):
        project = bundle / "fixtures/projects126" / name
        folder = output / name
        reply = subprocess.check_output(
            [service, "live", "project", project, folder, "--html", kit],
            timeout=180,
        )
        result = json.loads(reply)
        assert result == json.loads((folder / "result.json").read_bytes())
        assert result["accepted"] and (folder / "world.html").stat().st_size > 0
        runs = {}
        for phase in ("start", "final"):
            checkpoint = folder / f"{phase}.forma.zip"
            assert sha(checkpoint.read_bytes()) == result[f"{phase}_sha256"]
            with ZipFile(checkpoint) as archive:
                runs[phase] = json.loads(archive.read("run.json"))
        if name in ("warehouse", "contention"):
            evidence[name] = routing_evidence(project, "clear", runs["start"], runs["final"], result)
        elif name == "lab":
            evidence[name] = lab_evidence(project, "clear", runs["start"], runs["final"], result)
        elif name == "microquad":
            evidence[name] = microquad_evidence(project, "clear", runs["start"], runs["final"], result)
        elif name == "mill":
            evidence[name] = mill_evidence(project, "clear", runs["start"], runs["final"], result)
        elif name in PRODUCTION:
            evidence[name] = production_evidence(project, "clear", runs["start"], runs["final"], result)
        elif name == "locator":
            evidence[name] = locator_evidence(result["program"], missing=False)
        else:
            evidence[name] = moisture_evidence(result["result"])
    return evidence


def summary(report: Json) -> str:
    """Report extra viewer controls separately from installed project parity."""
    sequence = report["sequence"]
    costs = sequence["native_benchmarks"]
    assert len(costs) == 3
    lines = [
        "## Offline viewer controls",
        "",
        "| Fixture | HTML bytes | Cold start (s) | Native resume (s) | Solver only (ms) | Result |",
        "| --- | ---: | ---: | ---: | ---: | --- |",
        (
            f"| Two independent P1 transfers | {sequence['build']['bytes']} | {sequence['startup_s']:.3f} | "
            f"{sum(sequence['native_resume_s'][:2]):.3f} | "
            f"{1000 * sum(c['solver_s'] for c in costs[:2]):.3f} | 2 dispatched |"
        ),
        (
            f"| Obstructed P1 transfer | {sequence['build']['bytes']} | — | "
            f"{sequence['native_resume_s'][2]:.3f} | "
            f"{1000 * costs[2]['solver_s']:.3f} | Dispatch withheld |"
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
            "Native resume includes CLI launch, solver, restore and save.",
            "Solver time sums only native MuJoCo `mj_step` and `mj_forward` calls during continuation.",
            "Each instrumented run produced the same checkpoint bytes as its ordinary CLI run.",
            f"The independent P1 trials took {sequence['browser_sequence_s']:.3f} s in the browser for {sequence['simulated_seconds']:.3f} simulated seconds.",
            f"Maximum sampled replay error was {sequence['max_error_mm']:.6g} mm.",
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
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--project-group")
    selection.add_argument("--project-shards", type=Path)
    args = parser.parse_args()
    bundle, output = args.bundle.resolve(), args.output.resolve()
    output.mkdir(parents=True)
    service = bundle / (
        "bin/forma-service.exe" if os.name == "nt" else "bin/forma-service"
    )
    report = check_package(bundle, service)
    if sys.platform.startswith("linux"):
        exercise(bundle, service, output, report, args.project_group, args.project_shards)
        if args.project_group is not None:
            return
        (output / "summary.md").write_text(summary(report), encoding="utf-8")
    elif os.name == "nt":
        report["native_trials"] = windows_trials(bundle, service, output)
    (output / "report.json").write_text(
        json.dumps(report, indent=2) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
