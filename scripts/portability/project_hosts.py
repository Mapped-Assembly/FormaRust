"""Run one installed project with and without the Three.js viewer, fully offline."""

from __future__ import annotations

import base64
import gzip
import hashlib
import json
import re
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from playwright.sync_api import Browser, Page, expect
from viewer_controls import orbit


def _blank_host(html: Path, seed: Path, destination: Path, start_tick: int) -> dict[str, Any] | None:
    """Copy only inert worker inputs into a document with no viewer or canvas."""
    data = html.read_bytes()

    def payload(name: str) -> bytes:
        """Decode a single base64 field from the shipped HTML."""
        tag = f'id="{name}">'.encode()
        assert data.count(tag) == 1, name
        start = data.index(tag) + len(tag)
        return base64.b64decode(
            data[start : data.index(b"</script>", start)], validate=True
        )

    manifest = json.loads(payload("manifest"))
    (world,) = manifest["worlds"]
    assert world["tick"] == start_tick
    if world["profile"] in {"interactive-program/1", "eco-retention/1"}:
        assert world["goal"] is None
    else:
        assert world["goal"]["status"] == "accepted"
    if world["profile"] in {
        "interactive-production/1",
        "interactive-program/1", "eco-retention/1", "interactive-process/1",
        "interactive-assembly/1", "interactive-assay/1", "interactive-routing/1",
    }:
        assert not world["agent_eligible"]
        assert manifest["modes"] == {"live": 1, "agent": 0, "recorded_replay": 0}
    pins = {
        name: manifest["runtime"]["hashes"][name]
        for name in ("worker", "forma", "mujoco")
    }
    pins["world-0"] = world["source_sha256"]
    with destination.open("xb") as page:
        page.write(b"<!doctype html><title>Worker</title>")
        for name, digest in pins.items():
            raw = payload(name)
            assert hashlib.sha256(raw).hexdigest() == digest, name
            if name == "world-0":
                assert raw == seed.read_bytes()
            if name == "worker":
                # Fail if the renderer gets bundled into the worker itself.
                worker = gzip.decompress(raw)
                assert b"__THREE__" not in worker and b"WebGLRenderer" not in worker
            page.write(f'<script type="application/octet-stream" id="{name}">'.encode())
            page.write(base64.b64encode(raw))
            page.write(b"</script>")
    return world.get("transfer")


def _rendered(page: Page, html: Path, transfer: bool, dest: Path, start_tick: int) -> None:
    """Use the public controls and require real WebGL draws after orbit and resume."""
    page.goto(html.resolve().as_uri())
    expect(page.locator("#status")).to_have_text("Paused", timeout=30000)
    expect(page.locator("#scene")).to_have_attribute(
        "data-engine", re.compile("three.js r[0-9]+")
    )
    canvas = page.locator("#scene")
    first_view = canvas.screenshot()
    before = page.evaluate("projectProbe.draws")
    orbit(page, touch=False)
    assert canvas.screenshot() != first_view, "Orbit did not change the paused view"
    expect(page.locator("#tick")).to_have_text(str(start_tick))
    after = page.evaluate("projectProbe.draws")
    assert after > before > 0
    page.click("#resume")
    expect(page.locator("#status")).to_have_text("Stopped", timeout=180000)
    assert page.evaluate("projectProbe.draws") > after
    if transfer:
        page.click("#resolve")
        expect(page.locator("#notice")).to_have_text(
            re.compile(r"^(Transfer reconciled|UNCONFIRMED)")
        )
    else:
        expect(page.locator("#resolve")).to_be_hidden()
    with page.expect_download() as download:
        page.click("#save")
    download.value.save_as(dest)


def _trial_display(page: Page, final: dict[str, Any]) -> None:
    """Check that each live-only trial displays the worker's measured decision."""
    expect(page.locator("#agent")).to_be_hidden()
    expect(page.locator("#replay")).to_be_hidden()
    trial = final["trial"]
    if "program" in trial:
        verdict = trial["program"]["verdict"]
        peak_mm = 1000 * verdict["ranges"]["x_error_m"][1]
        expect(page.locator("#position")).to_have_text(f"{peak_mm:.3f} mm")
        expect(page.locator("#notice")).to_contain_text("31 hold samples")
    else:
        scenarios = trial["result"]["scenarios"]
        verdict = next(s["summary"] for s in scenarios if s["id"] == final["scenario"])
        gain = verdict["retention_delta_l"]
        expect(page.locator("#position")).to_have_text(f"{gain:+.2f} L")
        expect(page.locator("#progress")).to_contain_text("Synthetic")
    expect(page.locator("#outcome")).to_have_text(verdict["status"])


def _inventory_display(page: Page, stock: dict[str, Any]) -> None:
    """Compare visible project outcomes to the worker's terminal ledger."""
    if "routing" in stock:
        route = stock["routing"]
        ledger = route["stock"]
        held, verified = route["held"], route["verified"]
        events = [e["action"]["kind"] for e in ledger["history"]["events"]]
        if "warehouse" in ledger:
            details = f"{events.count('receive')} received · {events.count('dispatch')} dispatched"
            notice = "Verified · 24 pieces dispatched"
        else:
            details = f"{events.count('transform')} commits · {len(route['conflicts'])} conflicts"
            notice = "Verified · 1000 mg accounted"
        if held:
            notice = f"Blocked · {route['trace'][-1]['cause']} · {held} held"
        expect(page.locator("#agent")).to_be_hidden()
        expect(page.locator("#replay")).to_be_hidden()
        expect(page.locator("#position")).to_have_text(f"{verified} / {verified + held}")
        expect(page.locator("#outcome")).to_have_text(route["status"])
        expect(page.locator("#progress")).to_have_text(
            f"{details} · {len(ledger['reservations'])} reserved"
        )
        expect(page.locator("#notice")).to_have_text(notice)
    elif "assay" in stock:
        assay = stock["assay"]
        benches = assay["benches"]
        waste = sum(b["waste_mg"] for b in benches)
        cell = sum(b["cell_mg"] for b in benches)
        retries = sum(a["retry"] for b in benches for a in b["attempts"])
        expect(page.locator("#agent")).to_be_hidden()
        expect(page.locator("#replay")).to_be_hidden()
        expect(page.locator("#outcome")).to_have_text(assay["status"])
        expect(page.locator("#position")).to_have_text(f"{assay['verified']} / {len(benches)}")
        expect(page.locator("#progress")).to_have_text(
            f"{cell} mg in cells · {waste} mg waste" + (f" · {retries} retries" if retries else "")
        )
        if assay["held"]:
            fault = assay["trace"][-1]["cause"] or next(b["reason"] for b in benches if b["reason"])
            notice = f"Blocked · {fault} · {assay['held']} held"
        else:
            means = " / ".join(f"{b['mean_mg_l']:.3f}" for b in benches)
            notice = f"Verified · {means} mg/L"
        expect(page.locator("#notice")).to_have_text(notice)
    elif "assembly" in stock:
        assembly = stock["assembly"]
        trace = assembly["trace"]
        proof = next((row for row in trace if row["phase"] == "proof"), assembly["measurements"])
        lift = round(proof["lift_mm"], 2) or 0.0
        seated = sum(seat["seated"] for seat in assembly["seats"])
        expect(page.locator("#agent")).to_be_hidden()
        expect(page.locator("#replay")).to_be_hidden()
        expect(page.locator("#outcome")).to_have_text(assembly["status"])
        expect(page.locator("#position")).to_have_text(f"{seated} / {len(assembly['seats'])}")
        expect(page.locator("#progress")).to_have_text(
            f"{lift:.2f} mm lift · {proof['load_n']:.3f} N load"
        )
        expect(page.locator("#notice")).to_have_text(
            f"Verified · {assembly['verified']} parts · {assembly['product']}"
            if assembly["verified"] else f"Blocked · {trace[-1]['phase']} · {trace[-1]['cause']} · {assembly['held']} held"
        )
    elif "production" in stock:
        production = stock["production"]
        receipts = len(production["receipts"])
        held, lots = production["held"], len(production["lots"])
        expect(page.locator("#agent")).to_be_hidden()
        expect(page.locator("#replay")).to_be_hidden()
        expect(page.locator("#outcome")).to_have_text(production["status"])
        expect(page.locator("#position")).to_have_text(f"{receipts} / {receipts + held}")
        expect(page.locator("#progress")).to_have_text(f"{receipts} receipts · {lots} lots")
        expect(page.locator("#notice")).to_have_text(
            f"Blocked · {production['trace'][-1]['cause']} · {held} held"
            if held else f"Verified · {receipts} operations"
        )
    elif "process" in stock:
        process = stock["process"]
        ledger = process["ledger"]
        expect(page.locator("#agent")).to_be_hidden()
        expect(page.locator("#replay")).to_be_hidden()
        expect(page.locator("#outcome")).to_have_text(process["status"])
        expect(page.locator("#position")).to_have_text(
            f"{ledger['yield_ppm'] / 10_000:g}%" if ledger["cloth_mg"] else f"{ledger['feed_mm']} mm"
        )
        progress = page.locator("#progress")
        expect(progress).to_contain_text(f"{ledger['trim_mg'] / 1000:g} g trim")
        expect(progress).to_contain_text(f"{ledger['film_applied_mm']} mm film")
        expect(progress).to_contain_text(f"{ledger['film_waste_mm']} mm offcut")
        expect(page.locator("#notice")).to_contain_text(
            "Dispatched" if ledger["shipped"] else "Blocked"
        )
    else:
        dispatched = sum(
            e["action"]["kind"] == "dispatch" for e in stock["history"]["events"]
        )
        expect(page.locator("#outcome")).to_have_text(str(dispatched))
        expect(page.locator("#notice")).to_contain_text(
            f"Batch {stock['batch']['status']} · {len(stock['reservations'])} reserved"
        )


def compare_hosts(
    browser: Browser, html: Path, seed: Path, work: Path, transfer: bool, *, start_tick: int = 0
) -> dict[str, Any]:
    """Compare independent solver results, command streams, feedback and full ZIPs."""
    errors: list[str] = []
    evidence = []
    for rendered in (False, True):
        page = browser.new_page(offline=True, viewport={"width": 960, "height": 700})
        try:
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.on("websocket", lambda ws: errors.append(ws.url))
            page.on(
                "request",
                lambda r: (
                    errors.append(r.url)
                    if r.url.startswith(("http:", "https:"))
                    else None
                ),
            )
            page.add_init_script(path=Path(__file__).with_name("project-hosts.js"))
            if rendered:
                _rendered(page, html, transfer, work / "three.zip", start_tick)
            else:
                with TemporaryDirectory() as temp:
                    blank = Path(temp) / "worker.html"
                    spec = _blank_host(html, seed, blank, start_tick)
                    assert bool(spec) == transfer
                    page.goto(blank.as_uri())
                    with page.expect_worker() as pending:
                        page.evaluate("openWithoutView()")
                    pending.value.evaluate("""() => {
                        OffscreenCanvas.prototype.getContext = () => {
                            postMessage({error:'Headless worker requested a canvas'});
                            throw Error('Headless worker requested a canvas');
                        };
                    }""")
                    result = page.evaluate("args => runWithoutView(args)", spec)
                (work / "headless.zip").write_bytes(bytes(result))
                assert page.evaluate(
                    "!window.__THREE__ && !document.querySelector('canvas')"
                )
            assert not errors, errors
            probe = page.evaluate(
                "async () => ({...projectProbe, loaded: await projectProbe.loaded})"
            )
            assert (
                "error" not in probe
                and probe["loads"] == 1
                and probe["loaded"][0] == hashlib.sha256(seed.read_bytes()).hexdigest()
            )
            assert probe["initial"]["tick"] == start_tick and probe["initial"]["frozen"]
            assert (
                probe["initial"]["status"] == "running" and probe["final"]["tick"] > start_tick
            )
            if rendered and "trial" in probe["final"]:
                _trial_display(page, probe["final"])
            if rendered and "inventory" in probe["final"]:
                _inventory_display(page, probe["final"]["inventory"])
            evidence.append(probe)
        finally:
            page.close()
    bare, three = evidence
    assert bare["contexts"] == 0 and three["contexts"] > 0
    assert bare["draws"] == 0 and three["draws"] > 0
    for field in ("loaded", "commands", "initial", "final"):
        assert bare[field] == three[field], f"Renderer changed {field}"
    saved = (work / "three.zip").read_bytes()
    assert saved == (work / "headless.zip").read_bytes(), (
        "Renderer changed checkpoint bytes"
    )
    return {
        "webgl_draws": {"three": three["draws"], "headless": bare["draws"]},
        "headless_context_requests": bare["contexts"],
        "camera_changed_at_tick_zero": start_tick == 0,
        "camera_change_tick": start_tick,
        "commands": three["commands"],
        "moves": three["final"]["moves"],
        "lineage": three["final"]["lineage"],
        "receipts": three["final"]["receipts"],
        "inventory": three["final"].get("inventory"),
        "trial": three["final"].get("trial"),
        **({"initial_feedback": three["initial"]["feedback"]} if start_tick else {}),
        "final_feedback": three["final"]["feedback"],
        "external_requests": [],
        "exact_commands": True,
        "exact_feedback": True,
        "tick": three["final"]["tick"],
        "seed_sha256": three["loaded"][0],
        "forma_wasm_sha256": three["loaded"][1],
        "mujoco_wasm_sha256": three["loaded"][2],
        "checkpoint_sha256": hashlib.sha256(saved).hexdigest(),
    }
