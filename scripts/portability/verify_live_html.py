"""Qualify installed live HTML export against uninterrupted native execution."""

import argparse
import hashlib
import json
import math
import os
import shutil
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic, perf_counter

from html_cells import write_cell
from instance_motion import SERVICE, Json
from live_checkpoint import cursor, native
from live_inventory import batch
from playwright.sync_api import Browser, Page, expect, sync_playwright
from transfer_recovery import reconcile
from viewer_controls import inspect_controls


def measured_resume(seed: Path, limit: int, output: Path) -> tuple[float, Json]:
    """Time the ordinary CLI and verify an independently measured continuation."""
    started = perf_counter()
    plain = native("resume", seed, limit, output)
    cli_s = perf_counter() - started
    measured = output.with_suffix(".measured.zip")
    sidecar = output.with_suffix(".benchmark.json")
    started = perf_counter()
    result = native("resume", seed, limit, measured, "--benchmark-out", sidecar)
    elapsed = perf_counter() - started
    raw = output.read_bytes()
    assert result == plain and measured.read_bytes() == raw
    cost = json.loads(sidecar.read_bytes())
    assert cost["schema"] == "forma.execution-benchmark.v1"
    assert cost["report_sha256"] == hashlib.sha256(raw).hexdigest()
    assert cost["status"] == plain["status"]
    assert cost["host"] == "native-rust" and cost["engine_version"] == "4.1.0"
    assert cost["render_s"] == 0 and cost["iterations_truncated"] is False
    steps = cursor(output)["tick"] - cursor(seed)["tick"]
    assert 0 < steps == cost["steps"] <= limit
    assert cost["timestep_s"] == 0.002
    assert math.isclose(cost["simulated_s"], steps * cost["timestep_s"], abs_tol=1e-12)
    assert cost["mj_step_s"] > 0 and cost["mj_forward_s"] > 0
    assert 0 < cost["solver_s"] <= cost["wall_s"] <= elapsed
    assert math.isclose(cost["solver_s"], cost["mj_step_s"] + cost["mj_forward_s"])
    return cli_s, cost


def installed(
    root: Path, kit: Path, inputs: list[Path], *, prior: Json | None = None
) -> tuple[bytes, Json]:
    """Build using only the copied executable, solver, data kit and inputs."""
    root.mkdir()
    service = shutil.copy2(SERVICE, root / "forma-service")
    lib = "libmujoco.so.4.1.0"
    shutil.copy2(
        next(
            p / lib
            for p in map(Path, os.environ["LD_LIBRARY_PATH"].split(os.pathsep))
            if (p / lib).is_file()
        ),
        root / lib,
    )
    shutil.copytree(kit, root / "kit")
    for i, path in enumerate(inputs):
        shutil.copy2(path, root / f"{i}.zip")

    tail = [f"{i}.zip" for i in range(2, len(inputs))]
    sequence = ["--sequence", *tail] if tail else []

    def run(output: str, *options: str) -> subprocess.CompletedProcess[str]:
        """Give the exporter no access to external commands via PATH."""
        return subprocess.run(
            [
                service,
                "live",
                "html",
                *options,
                "0.zip",
                "kit",
                output,
                "1.zip",
                *sequence,
            ],
            cwd=root,
            check=False,
            env={"LD_LIBRARY_PATH": str(root), "PATH": str(root)},
            capture_output=True,
            text=True,
            timeout=60,
        )

    build = run("world.html")
    assert build.returncode == 0, build.stderr
    data = (root / "world.html").read_bytes()
    assert str(root).encode() not in data
    manifest = json.loads(build.stdout)
    if prior is not None:
        (root / "prior.json").write_text(json.dumps(prior, indent=2), encoding="utf-8")
        checked = run("checked.html", "--expect-manifest", "prior.json")
        if prior == manifest:
            assert checked.returncode == 0, checked.stderr
            assert (root / "checked.html").read_bytes() == data
        else:
            assert checked.returncode and "stale evidence" in checked.stderr
            assert not (root / "checked.html").exists()
    (root / "1.zip").write_bytes(b"corrupt")
    assert run("bad.html").returncode and not (root / "bad.html").exists()
    shutil.copy2(inputs[1], root / "1.zip")
    worker = root / "kit/worker.gz"
    worker.write_bytes(worker.read_bytes() + b"x")
    assert (
        "digest mismatch" in run("bad.html").stderr and not (root / "bad.html").exists()
    )
    worker.unlink()
    assert run("bad.html").returncode and not (root / "bad.html").exists()
    return data, manifest


def save(page: Page, path: Path) -> None:
    """Capture a tick boundary through the visible download action."""
    with page.expect_download() as download:
        page.click("#save")
    download.value.save_as(path)


def rotary_contact(page: Page, seed: Path, reference: Path, blocked: bool) -> Json:
    """Compare the worker's final live contact with the independent native solve."""
    before = native("observe", seed)
    after = native("observe", reference)
    assert before["contact_pairs"] == []
    assert before["objects"]["pivot-b"] == after["objects"]["pivot-b"]
    assert after["contact_pairs"] == ([["arm", "stop"]] if blocked else [])
    force = after["contact_pair_force_n"][0] if blocked else 0.0
    state = cursor(reference)
    move = state["moves"][0]
    target = move["request"]["parameters"]["position"]
    angle = move["positions"]["axis-pivot-a"]
    peer = move["positions"]["axis-pivot-b"]
    assert target == 72 and peer == 0
    if blocked:
        assert force > 0 and 0 < angle < target - 0.1
        assert move["status"] == "timed_out"
    else:
        assert abs(angle - target) <= 0.1 and move["status"] == "completed"
    snapshot = page.evaluate("window.rotarySnapshot")
    assert snapshot["tick"] == state["tick"]
    assert snapshot["requests"][0]["status"] == move["status"]
    assert len(snapshot["receipts"]) == int(not blocked)
    assert snapshot["feedback"]["positions"] == move["positions"]
    measured = snapshot["feedback"]["observations"]
    assert measured["contact_pairs_complete"] == 1
    assert measured.get('contact:["arm","stop"]', 0.0) == force
    return {
        "target_deg": target,
        "position_deg": angle,
        "peer_deg": peer,
        "stop_force_n": force,
        "exact_contact": True,
    }


def trial(
    browser: Browser, html: Path, root: Path, seed: Path, variant: int, name: str
) -> Json:
    """Resume a one-step download in a fresh document and compare full cursors."""
    yard = name == "yard"
    post = name == "rotary-blocked"
    root = root / f"trial-{variant}"
    root.mkdir()
    reference = root / "reference.zip"
    native_resume_s, benchmark = measured_resume(seed, 3000, reference)
    tick = cursor(reference)["tick"]
    if yard:
        control = root / "control.zip"
        result = batch(reference, control, [reconcile(tick, operation="html-confirm")])[
            0
        ]
        assert result["ok"] == (variant == 0), result
        if variant:
            assert result["error"]["code"] == "UNCONFIRMED"
        reference = control
    errors = []
    page = browser.new_page(
        offline=True,
        viewport={"width": 390, "height": 844}
        if variant
        else {"width": 1200, "height": 800},
        has_touch=bool(variant),
    )
    page.on("pageerror", lambda e: errors.append(str(e)))
    if post:
        # Observe one real worker reply, without issuing extra solver commands.
        page.add_init_script("""
          window.Worker = class extends Worker {
            constructor(...args) {
              super(...args);
              this.addEventListener('message', ({data}) => {
                if (data.snapshot?.status === 'waiting_for_action')
                  window.rotarySnapshot = data.snapshot;
              });
            }
          };
        """)
    page.on(
        "request",
        lambda r: (
            errors.append(r.url)
            if r.url != html.as_uri() and not r.url.startswith(("blob:", "data:"))
            else None
        ),
    )
    page.on("websocket", lambda ws: errors.append(ws.url))

    def open_world() -> None:
        """Select the same initial conditions after a cold page open."""
        page.goto(html.as_uri())
        expect(page.locator("#step")).to_be_enabled(timeout=30000)
        if variant:
            page.select_option("#trial", "1")
            expect(page.locator("#step")).to_be_enabled(timeout=30000)
        expect(page.locator("#tick")).to_have_text("0")
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")

    start = monotonic()
    open_world()
    startup = monotonic() - start
    controls = {}
    if post:
        controls = inspect_controls(
            page, bool(variant), hashlib.sha256(seed.read_bytes()).hexdigest(), 0
        )
        expect(page.locator("#tick")).to_have_text("0")
    if variant:
        page.set_input_files("#load", root.parent / "start-0.zip")
        expect(page.locator("#notice")).to_contain_text(
            "Configuration mismatch", timeout=15000
        )
        expect(page.locator("#tick")).to_have_text("0")
        page.tap("#step")
    else:
        page.click("#step")
    expect(page.locator("#tick")).to_have_text("1")
    step = root / "step.zip"
    save(page, step)
    native("resume", seed, 1, root / "one.zip")
    assert cursor(step) == cursor(root / "one.zip")
    if post and variant:
        # Ignore the reconstructed tick even though the workcell has moved.
        _, partial = measured_resume(step, 20, root / "partial.zip")
        assert partial["steps"] == 20 and partial["status"] == "running"
        rejected = root / "unpublished.zip"
        for existing in (step, rejected):
            native(
                "resume", step, 1, rejected, "--benchmark-out", existing, reject=True
            )
            assert not rejected.exists()
    open_world()
    page.set_input_files("#load", step)
    expect(page.locator("#tick")).to_have_text("1")
    page.click("#resume")
    expect(page.locator("#status")).to_have_text("Stopped", timeout=30000)
    expect(page.locator("#tick")).to_have_text(str(tick))
    contact = rotary_contact(page, seed, reference, bool(variant)) if post else {}
    if yard:
        page.click("#resolve")
        expect(page.locator("#notice")).to_contain_text(
            "UNCONFIRMED" if variant else "Transfer reconciled"
        )
        expect(page.locator("#outcome")).to_have_text(str(1 - variant))
    else:
        expect(page.locator("#outcome")).to_have_text(
            "timed_out" if post and variant else "completed"
        )
    final = root / "return.zip"
    save(page, final)
    a, b = cursor(final), cursor(reference)
    if yard and variant:
        assert (
            a["moves"][-1]["positions"]
            and a["inventory"] == cursor(root / "reference.zip")["inventory"]
        )
    assert a == b, [key for key in a if a[key] != b.get(key)]
    assert native("inspect", final) == native("inspect", reference)
    page.click("#reset")
    expect(page.locator("#tick")).to_have_text("0")
    if yard:
        expect(page.locator("#outcome")).to_have_text("0")
    page.close()
    assert not errors, errors
    return {
        "startup_s": round(startup, 3),
        "native_resume_s": round(native_resume_s, 6),
        "native_benchmark": benchmark,
        "inspection": controls,
        "external_requests": [],
        "tick": tick,
        "move": a["moves"][-1]["status"],
        "dispatches": 1 - variant if yard else None,
        "exact_cursor": True,
        **contact,
    }


def qualify(browser: Browser, kit: Path, out: Path, name: str, root: Path) -> Json:
    """Vary a rigid obstacle or the rotary setpoint through the same exporter."""
    yard = name == "yard"
    seeds = []
    goals = {"yard": (150, 150), "rotary": (72, 30), "rotary-blocked": (72, 72)}
    for i, goal in enumerate(goals[name]):
        folder = root / f"model-{i}"
        write_cell(folder, name, bool(i))
        seed = root / f"start-{i}.zip"
        native("move", folder, "west" if yard else "pivot-a", goal, 0, seed)
        seeds.append(seed)
    data, manifest = installed(root / "a", kit, seeds)
    assert (data, manifest) == installed(root / "b", kit, seeds)
    assert (
        manifest["worlds"][0]["source_sha256"] != manifest["worlds"][1]["source_sha256"]
    )
    html = out / f"{name}.html"
    html.write_bytes(data)
    damaged = root / "damaged.html"
    damaged.write_bytes(data.replace(b'id="world-0">U', b'id="world-0">A', 1))
    page = browser.new_page(offline=True)
    page.goto(damaged.as_uri())
    expect(page.locator("#notice")).to_contain_text("digest mismatch", timeout=15000)
    page.close()
    cases = [trial(browser, html, root, seed, i, name) for i, seed in enumerate(seeds)]
    assert cases[0]["tick"] != cases[1]["tick"]
    return {
        "bytes": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
        "identical_builds": True,
        "manifest": manifest,
        "cases": cases,
    }


def main() -> None:
    """Write the distributable files and machine-readable test report."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kit", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    report = {}
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        for name in ("yard", "rotary", "rotary-blocked"):
            with TemporaryDirectory() as temp:
                report[name] = qualify(browser, args.kit, out, name, Path(temp))
                print(name, report[name]["cases"], flush=True)
        browser.close()
    (out / "report.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
