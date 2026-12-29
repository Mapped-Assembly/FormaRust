"""Qualify two physical forks and read-only playback in an installed offline export."""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import math
import os
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic

from delivery_branch_fixture import build
from playwright.sync_api import Browser, expect, sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "portability"))
from instance_motion import Json, encode
from live_checkpoint import cursor
from transfer_recovery import reconcile
from viewer_controls import inspect_controls

BRANCHES = ("blocked", "recovered")
NAME = "FormaRust-Delivery.html"


def sha(path: Path) -> str:
    """Digest the original bytes rather than a reserialized checkpoint."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def cli(service: Path, *args: object, inputs: list[Json] | None = None) -> Json:
    """Execute a public native operation with no persistent service."""
    reply = subprocess.run(
        [service, "live", *map(str, args)],
        check=False,
        input=encode(inputs) if inputs is not None else None,
        capture_output=True,
        text=True,
        timeout=90,
    )
    assert reply.returncode == 0, (args, reply.stderr)
    return json.loads(reply.stdout)


def moves(service: Path, seed: Path, dest: Path, program: list[Json]) -> None:
    """Issue each move independently, restoring the previous exact solver state."""
    assert program
    for i, goal in enumerate(program):
        path = dest if i == len(program) - 1 else dest.with_suffix(f".{i}.zip")
        reply = cli(service, "move", seed, "west", encode(goal), 10000, path)
        assert reply["status"] == "waiting_for_action", reply["status"]
        seed = path


def sources(service: Path, out: Path) -> list[Path]:
    """Generate one measured parent and two distinct children of those exact bytes."""
    cell = out / "fixture"
    plan = build(cell)
    data = out / "plan.json"
    data.write_text(encode(plan), encoding="utf-8")
    parent = out / "parent.forma.zip"
    moves(service, cell, parent, plan["parent"])
    initial = cursor(parent)
    previous = cli(service, "inspect", parent)["receipts"]
    assert previous[0]["observations"]['body_contact:["carton","stage-west"]'] > 0
    assert initial["inventory"]["transfer"]["decision"] is None
    assert [g["axis-west"] for g in plan["blocked"]] == [
        g["axis-west"] for g in plan["recovered"]
    ]
    assert initial["inventory"]["reservations"]["pull-1"]["owner"] == "west"
    children = []
    for branch in BRANCHES:
        child = out / f"{branch}.forma.zip"
        fork = cli(service, "fork", parent, child)
        edge = fork["lineage"][-1]
        assert edge["parent_sha256"] == sha(parent)
        assert edge["parent_run_id"] == initial["target"]["run_id"]
        assert edge["fork_tick"] == initial["tick"] == fork["tick"]
        assert fork["run_id"] == edge["run_id"]
        saved = cursor(child)
        for key in ("integration", "inventory", "controls", "revision", "remaining"):
            assert saved[key] == initial[key], key
        children.append(child)
    assert len({cursor(p)["target"]["run_id"] for p in [parent, *children]}) == 3
    return [parent, *children, data]


def installed(service: Path, kit: Path, inputs: list[Path], html: Path) -> Json:
    """Export outside the checkout with only the installed CLI, library, kit and data."""
    with TemporaryDirectory() as temp:
        root = Path(temp)
        exe = shutil.copy2(service, root / "forma-service")
        lib = "libmujoco.so.4.1.0"
        search = map(Path, os.environ["LD_LIBRARY_PATH"].split(os.pathsep))
        shutil.copy2(next(p / lib for p in search if (p / lib).is_file()), root / lib)
        shutil.copytree(kit, root / "kit")
        for path in inputs:
            shutil.copy2(path, root / path.name)
        files = [path.name for path in inputs]

        def export(paths: list[str], output: str, reject: bool = False) -> Json:
            """Check publication and ensure failures leave the destination unchanged."""
            dest = root / output
            before = sha(dest) if dest.exists() else None
            run = subprocess.run(
                [exe, "live", "html", "--delivery", *paths, "kit", output],
                check=False,
                env={"PATH": temp, "LD_LIBRARY_PATH": temp},
                cwd=root,
                capture_output=True,
                text=True,
                timeout=90,
            )
            assert (run.returncode != 0) == reject, (paths, run.stderr)
            if reject:
                assert (sha(dest) if dest.exists() else None) == before
                return {}
            assert dest.is_file() and temp.encode() not in dest.read_bytes()
            return json.loads(run.stdout)

        manifest = export(files, NAME)
        if not html.exists():
            export(files, NAME, reject=True)
            parent, left, right, plan = files
            export([parent, left, left, plan], "duplicate.html", reject=True)
            export([left, left, right, plan], "wrong-parent.html", reject=True)
            changed = json.loads((root / plan).read_bytes())
            changed["recovered"][1]["axis-west"] -= 1
            (root / plan).write_text(encode(changed), encoding="utf-8")
            export(files, "changed-stroke.html", reject=True)
            shutil.copy2(inputs[-1], root / plan)
            worker = root / "kit/worker.gz"
            worker.write_bytes(worker.read_bytes() + b"x")
            export(files, "tampered.html", reject=True)
            shutil.copy2(root / NAME, html)
        else:
            assert sha(html) == sha(root / NAME)
        return manifest


def recordings(html: Path, manifest: Json) -> None:
    """Check every recorded pose against its source tick and measured carton position."""
    page = html.read_bytes()

    def payload(name: str, pin: str) -> bytes:
        """Read a single inert payload and compare its digest to native output."""
        data = page.split(f'id="{name}">'.encode(), 1)[1].split(b"</script>", 1)[0]
        raw = base64.b64decode(data, validate=True)
        assert hashlib.sha256(raw).hexdigest() == pin
        return raw

    model = json.loads(payload("geometry", manifest["geometry_sha256"]))
    carton = next(b["index"] for b in model["bodies"] if b["name"] == "carton")
    parent = manifest["parent_tick"]
    for name in BRANCHES:
        reference = manifest["branches"][name]
        payload(f"fork-{name}", reference["source_sha256"])
        rows = json.loads(payload(f"record-{name}", reference["recording_sha256"]))
        final = reference["final_tick"]
        ticks = [*range(parent, final, manifest["recording_stride"]), final]
        assert len(rows) == reference["recorded_samples"] == len(ticks)
        for row, tick in zip(rows, ticks, strict=True):
            sample, frame = row["sample"], row["frame"]
            assert sample["tick"] == tick
            assert abs(frame["time_s"] - tick * manifest["timestep_s"]) < 1e-9
            body = next(b for b in frame["bodies"] if b["index"] == carton)
            assert body["position_mm"][0] == sample["x_mm"]
            assert sample["result"] == (reference["result"] if tick == final else None)


def native_control(service: Path, out: Path, branch: str, reference: Json) -> Path:
    """Independently verify motion, measured settlement and exactly-once dispatch."""
    seed = out / f"{branch}.forma.zip"
    final = out / f"{branch}-native.forma.zip"
    proof = reference["result"]
    assert reference["run_id"] == cursor(seed)["target"]["run_id"]
    assert reference["source_sha256"] == sha(seed)
    plan = json.loads((out / "plan.json").read_bytes())
    program = plan[branch]
    ready = out / f"{branch}-landed.forma.zip"
    moves(service, seed, ready, program)
    decision = reconcile(cursor(ready)["tick"])
    # Simulate a lost acknowledgement. A retry must never dispatch a second piece.
    result = cli(service, "inventory", ready, final, inputs=[decision, decision])
    original, retry = result["inventory_replies"]
    assert original == retry and original["run_id"] == reference["run_id"]
    assert result["tick"] == reference["final_tick"] > cursor(seed)["tick"]
    assert sha(final) == reference["final_sha256"]
    assert proof["run_id"] == original["run_id"]
    assert proof["receipt"] == original.get("receipt")
    inv = cursor(final)["inventory"]
    assert inv["transfer"]["driver_contact"] and proof["peak_push_n"] > 0
    assert inv["transfer"]["stable_samples"] == proof["stable_samples"]
    delivered = branch == "recovered"
    assert original["ok"] == delivered
    assert len(inv["history"]["events"]) == proof["credit"] == int(delivered)
    assert len(inv["receipts"]) == inv["revision"] == 1 + int(delivered)
    assert bool(inv["reservations"]) == proof["reserved"] == (not delivered)
    latest = result["receipts"][-len(program) :]
    assert all(
        r["run_id"] == reference["run_id"] and r["run_id"] in r["request_id"]
        for r in latest
    )
    assert len({r["request_id"] for r in latest}) == len(program)
    observations = latest[-1]["observations"]
    point = [observations[f"body:carton:{axis}_mm"] for axis in "xyz"]
    assert (
        math.dist(point, plan["destination_mm"]) <= plan["tolerance_mm"]
    ) == delivered
    assert point[0] == proof["x_mm"]
    assert (
        observations['body_contact:["bed","carton"]']
        == proof["support_n"]
        >= plan["minimum_support_n"]
    )
    assert (
        observations.get('body_contact:["carton","link-west"]', 0)
        == proof["push_n"]
        == 0
    )
    if delivered:
        assert proof["code"] == inv["transfer"]["status"] == "delivered"
        assert proof["stable_samples"] >= 10 and not inv["lots"]
        assert inv["history"]["events"][0]["action"]["kind"] == "dispatch"
        assert original["receipt"]["mode"] == "mujoco"
    else:
        assert proof["code"] == original["error"]["code"] == "UNCONFIRMED"
        # The carton briefly reaches the destination under load. Granting credit
        # on position alone would lose the piece when the gate springs back.
        loaded = latest[-2]["observations"]
        assert (
            abs(loaded["body:carton:x_mm"] - plan["destination_mm"][0])
            <= plan["tolerance_mm"]
        )
        assert (
            proof["peak_gate_n"] >= loaded['body_contact:["carton","stage-west"]'] > 0
        )
        assert loaded['body_contact:["carton","link-west"]'] > 0
        assert inv["transfer"]["decision"] is None
        assert inv["reservations"] == cursor(seed)["inventory"]["reservations"]
        assert inv["lots"] == cursor(seed)["inventory"]["lots"]
    return final


def trial(
    browser: Browser,
    html: Path,
    service: Path,
    branch: str,
    manifest: Json,
    control: Path,
) -> Json:
    """Use the actual controls on a cold offline launch and verify the returned ZIP."""
    touch = branch == "recovered"
    page = browser.new_page(
        offline=True,
        has_touch=touch,
        viewport={"width": 390, "height": 844}
        if touch
        else {"width": 1280, "height": 820},
    )
    errors: list[str] = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.on(
        "request",
        lambda r: (
            errors.append(r.url)
            if r.url != html.as_uri() and not r.url.startswith(("data:", "blob:"))
            else None
        ),
    )
    page.on("websocket", lambda ws: errors.append(ws.url))
    page.add_init_script("""
      window.probe = {created:0, messages:0, active:0};
      window.Worker = class extends Worker {
        constructor(...args) { super(...args); probe.active++; probe.created++; }
        postMessage(...args) { probe.messages++; return super.postMessage(...args); }
        terminate() { if (!this.stopped) probe.active--; this.stopped=true; super.terminate(); }
      };
    """)
    click = page.tap if touch else page.click
    app = page.locator("#app")
    seed = manifest["parent_tick"]
    reference = manifest["branches"][branch]
    finish = reference["final_tick"]
    evidence = reference["result"]

    def paused(mode: str, selected: str) -> None:
        """Wait for both the selected source and its exact starting tick."""
        page.locator(
            f'#app[data-mode="{mode}"][data-branch="{selected}"][data-ready="true"]'
            f'[data-state="paused"][data-tick="{seed}"]'
        ).wait_for(timeout=60000)
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")

    started = monotonic()
    page.goto(html.as_uri())
    paused("live", "blocked")
    startup = round(monotonic() - started, 3)
    if touch:
        click("#recovered")
        paused("live", branch)
    assert page.evaluate("probe.active") == 1
    expect(page.locator("#reserved")).to_have_text("1")
    expect(page.locator("#credit")).to_have_text("0")
    expect(page.locator("#scene")).to_be_visible()
    click("#step")
    expect(app).to_have_attribute("data-tick", str(seed + 1), timeout=15000)
    expect(app).to_have_attribute("data-state", "paused")
    click("#reset")
    paused("live", branch)
    page.select_option("#speed", "0.5")
    click("#play")
    page.wait_for_function(
        "tick => +document.querySelector('#app').dataset.tick > tick", arg=seed
    )
    click("#play")
    expect(app).to_have_attribute("data-state", "paused")
    stopped = app.get_attribute("data-tick")
    assert seed < int(stopped or 0) < finish
    page.evaluate(
        "() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))"
    )
    assert app.get_attribute("data-tick") == stopped
    page.select_option("#speed", "4")
    click("#play")
    page.locator('#app:is([data-state="complete"],[data-state="error"])').wait_for(
        timeout=90000
    )
    assert app.get_attribute("data-state") == "complete", page.inner_text("#notice")
    expect(app).to_have_attribute("data-tick", str(finish))
    expect(app).to_have_attribute("data-match", "true", timeout=15000)
    expect(page.locator("#credit")).to_have_text(str(evidence["credit"]))
    expect(page.locator("#reserved")).to_have_text(str(int(evidence["reserved"])))
    readings = [
        "#position",
        "#peakGate",
        "#peakPush",
        "#support",
        "#stable",
        "#credit",
        "#reserved",
    ]
    measured = [page.inner_text(selector) for selector in readings]
    assert int(measured[4]) == evidence["stable_samples"]
    with page.expect_download() as download:
        click("#download")
    returned = html.parent / f"{branch}-wasm.forma.zip"
    download.value.save_as(returned)
    assert returned.read_bytes() == control.read_bytes()
    assert cli(service, "inspect", returned) == cli(service, "inspect", control)
    page.screenshot(path=html.parent / f"{branch}.png")

    # A replay must neither acquire a new solver nor contact the old one.
    before = page.evaluate("probe.created")
    click("#replay")
    paused("replay", branch)
    probe = page.evaluate("probe")
    assert probe["created"] == before and probe["active"] == 0
    controls = inspect_controls(page, touch, reference["recording_sha256"], seed)
    expect(page.locator("#lineage")).to_contain_text(reference["run_id"])
    assert page.evaluate("probe") == probe
    button = page.locator("#download")
    assert not button.is_visible() or button.is_disabled()
    click("#play")
    page.wait_for_function(
        "tick => +document.querySelector('#app').dataset.tick > tick", arg=seed
    )
    page.locator("#seek").evaluate(
        "s => { s.value=s.max; s.dispatchEvent(new Event('input', {bubbles:true})); }"
    )
    expect(app).to_have_attribute("data-tick", str(finish))
    assert [page.inner_text(selector) for selector in readings] == measured
    assert not button.is_visible() or button.is_disabled()
    assert page.evaluate("probe") == probe
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    click("#evidence")
    expect(page.locator("#compare")).to_contain_text("Matched")
    expect(page.locator("#compare")).to_contain_text("Not run")
    expect(page.locator("#proof")).to_contain_text(reference["run_id"])
    click("#close")
    # Selecting the other recorded branch cannot continue or overwrite this run.
    other = next(name for name in BRANCHES if name != branch)
    click(f"#{other}")
    paused("replay", other)
    expect(page.locator("#credit")).to_have_text("0")
    assert page.evaluate("probe") == probe
    page.close()
    assert not errors, errors
    return {
        "startup_s": startup,
        "viewport": "touch" if touch else "desktop",
        "external_requests": [],
        "exact_checkpoint": True,
        "read_only_replay": True,
        "inspection": controls,
        "run_id": reference["run_id"],
        "final_sha256": sha(returned),
        "final_tick": finish,
        "result": evidence,
    }


def require_explicit_replay(browser: Browser, html: Path) -> None:
    """A missing worker must fail live mode until the user explicitly selects replay."""
    page = browser.new_page(offline=True)
    page.add_init_script(
        "window.Worker = class {constructor() {throw Error('Worker disabled');}}"
    )
    page.goto(html.as_uri())
    app = page.locator("#app")
    expect(app).to_have_attribute("data-state", "error", timeout=30000)
    expect(app).to_have_attribute("data-mode", "live")
    page.click("#replay")
    expect(app).to_have_attribute("data-mode", "replay")
    expect(app).to_have_attribute("data-state", "paused", timeout=30000)
    page.close()


def reject_damaged_data(browser: Browser, html: Path) -> None:
    """Neither solver input nor a replay with a bad digest can be displayed."""
    with TemporaryDirectory() as temp:
        damaged = Path(temp) / "damaged.html"
        data = html.read_bytes()
        for key in ("fork-blocked", "record-blocked"):
            marker = f'id="{key}">'.encode()
            start = data.index(marker) + len(marker)
            data = (
                data[:start] + (b"A" if data[start] != 65 else b"B") + data[start + 1 :]
            )
        damaged.write_bytes(data)
        page = browser.new_page(offline=True)
        page.goto(damaged.as_uri())
        for mode, key in (("live", "fork-blocked"), ("replay", "record-blocked")):
            if mode == "replay":
                page.click("#replay")
            expect(page.locator("#notice")).to_contain_text(
                f"Invalid {key} digest", timeout=30000
            )
            expect(page.locator("#app")).to_have_attribute("data-mode", mode)
            expect(page.locator("#play")).to_be_disabled()
            expect(page.locator("#download")).to_be_disabled()
        page.close()


def main() -> None:
    """Emit the self-contained experiment and its native and WASM acceptance evidence."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("service", type=Path)
    parser.add_argument("kit", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    service, kit, out = (p.resolve() for p in (args.service, args.kit, args.output))
    out.mkdir(parents=True)
    inputs = sources(service, out)
    html = out / NAME
    manifest = installed(service, kit, inputs, html)
    assert manifest == installed(service, kit, inputs, html)
    assert manifest["format"] == "forma.delivery-html/1"
    assert manifest["parent_sha256"] == sha(inputs[0])
    assert manifest["parent_tick"] == cursor(inputs[0])["tick"]
    assert manifest["parent_run_id"] == cursor(inputs[0])["target"]["run_id"]
    assert manifest["initial_inventory"] == cursor(inputs[0])["inventory"]
    assert manifest["plan_sha256"] == sha(inputs[-1])
    recordings(html, manifest)
    report: Json = {
        "bytes": html.stat().st_size,
        "sha256": sha(html),
        "identical_installed_builds": True,
        "runtime": manifest["runtime"],
        "mujoco": manifest["engine"],
        "recording_stride": manifest["recording_stride"],
        "plan_sha256": manifest["plan_sha256"],
        "parent_sha256": manifest["parent_sha256"],
        "parent_tick": manifest["parent_tick"],
        "parent_run_id": manifest["parent_run_id"],
        "branches": {},
    }
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        report["chromium"] = browser.version
        for branch in BRANCHES:
            control = native_control(service, out, branch, manifest["branches"][branch])
            report["branches"][branch] = trial(
                browser, html, service, branch, manifest, control
            )
        require_explicit_replay(browser, html)
        reject_damaged_data(browser, html)
        report["rejects_damaged_data"] = True
        report["explicit_replay_required"] = True
        browser.close()
    assert sha(inputs[0]) == report["parent_sha256"]
    (out / "report.json").write_text(
        json.dumps(report, indent=2) + "\n", encoding="utf-8"
    )
    print(encode(report))


if __name__ == "__main__":
    main()
