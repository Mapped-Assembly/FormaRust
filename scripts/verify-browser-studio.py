#!/usr/bin/env python3
"""Prove local inference, CAD authoring, recovery and simulation in an offline Chromium tab."""

import argparse
import hashlib
import json
import math
import os
import time
from pathlib import Path
from typing import Any

from playwright.sync_api import Page, expect, sync_playwright

BRIEF = (
    "Design a mechanical linear positioning stage. Start with a solid steel base "
    "260 mm wide, 110 mm high and 16 mm thick. Mount an aluminum carriage "
    "100 mm wide, 80 mm high and 22 mm thick on the top face of the base with "
    "a shallow rectangular pocket. Centre the carriage on the base."
)


CAROUSEL = "Build a mechanical rotary tool carousel. Stack these parts in order from bottom to top. Start with a flared steel pedestal 230 mm wide, 230 mm high and 114 mm thick with a recessed bearing seat. Fit a brass bushing 96 mm wide, 96 mm high and 38 mm thick in the pedestal. Fit a stepped steel spindle 104 mm wide, 104 mm high and 136 mm thick through the bushing. Mount a dished aluminum carrier 308 mm wide, 308 mm high and 58 mm thick with a ring of 8 sockets on the spindle. Fit a tapered steel tool holder 46 mm wide, 46 mm high and 86 mm thick in each socket. Index every tool in turn."

XYC = (
    "Build a mechanical XYC inspection stage with X and Y slides and a rotary C table. Stack "
    "these parts in order from bottom to top. Start with a rounded steel bed 560 mm wide, 420 "
    "mm high and 24 mm thick with a 4 by 2 grid of obround through slots. Mount a rounded "
    "aluminum X slide 300 mm wide, 400 mm high and 28 mm thick with a 2 by 4 grid of round "
    "through holes on the bed. Mount a solid rounded steel Y slide 268 mm wide, 228 mm high "
    "and 22 mm thick on the X slide. Mount a circular brass turntable 216 mm wide, 216 mm high "
    "and 24 mm thick with a ring of 16 round through holes on the Y slide. Fit a circular "
    "nylon inspection tray 182 mm wide, 182 mm high and 16 mm thick with a ring of 12 circular "
    "pockets on the turntable. Align every pocket to the inspection point over the bed center."
)

RECTANGULAR = (
    "Build a mechanical XYC inspection stage with X and Y slides and a rotary C table. Stack "
    "these parts in order from bottom to top. Start with a steel bed 560 mm wide, 420 mm high "
    "and 24 mm thick with a 4 by 2 grid of narrow through slots. Mount a solid aluminum X "
    "slide 300 mm wide, 400 mm high and 28 mm thick on the bed. Mount a solid steel Y slide "
    "268 mm wide, 228 mm high and 22 mm thick on the X slide. Mount a solid brass turntable "
    "164 mm wide, 136 mm high and 24 mm thick on the Y slide. Fit a nylon inspection tray 150 "
    "mm wide, 120 mm high and 16 mm thick with a 4 by 3 grid of rectangular pockets on the "
    "turntable. Align every pocket to the inspection point over the bed center."
)


def raw_checkpoint(page: Page) -> str:
    """Read only the checkpoint committed to IndexedDB before the current request."""
    raw = page.evaluate("""async () => {
      const db=await new Promise(r=>indexedDB.open('forma-studio-v1').onsuccess=e=>r(e.target.result));
      const row=await new Promise(r=>db.transaction('projects').objectStore('projects')
        .get(location.hash.slice(1)).onsuccess=e=>r(e.target.result));
      db.close();
      return row.checkpoint;
    }""")
    assert isinstance(raw, str)
    return raw


def checkpoint(page: Page) -> dict[str, Any]:
    """Decode persisted state without trusting the progress indicator."""
    return json.loads(raw_checkpoint(page))["state"]


def download(page: Page, selector: str, output: Path) -> None:
    """Use the same export buttons available during ordinary interactive use."""
    with page.expect_download() as dl:
        page.locator(selector).click()
    dl.value.save_as(output)


def exercise(page: Page, app: Path, weights: Path, out: Path, interrupt: bool, xyc: bool, rectangular: bool, carousel: bool = False) -> None:
    """Start with an empty profile, optionally reload during the final feature and finish twice."""
    page.goto(app.as_uri())
    expect(page.locator("#engine")).to_contain_text("Browser WASM")
    expect(page.locator("#brief")).to_have_value("")
    expect(page.locator("#projects option")).to_have_count(1)
    expect(page.locator("#view")).to_be_hidden()
    page.set_input_files("#gguf", weights)
    page.fill("#brief", CAROUSEL if carousel else RECTANGULAR if rectangular else XYC if xyc else BRIEF)
    page.click("#build")
    page.wait_for_url("**#*")
    deadline = time.monotonic() + 1200
    prior = None
    completed_parts = 4 if xyc or carousel else 1
    last = ""
    while page.inner_text("#state") != "Complete":
        status = page.inner_text("#hint")
        if (key := (page.inner_text('#calls'), status.split(' · ')[0])) != last:
            print(page.inner_text("#calls"), page.input_value("#motion"), status, page.inner_text("#note")[:140], flush=True)
            last = key
            # Preserve diagnostic bytes if the headless process exits unexpectedly.
            (out / "pending.json").write_text(raw_checkpoint(page))
        if page.locator("#note.error").count() or time.monotonic() > deadline:
            (out / "stopped.json").write_text(raw_checkpoint(page))
            page.screenshot(path=out / "error.png")
            raise AssertionError(page.inner_text("#note"))
        if interrupt and prior is None and status.startswith("feature/"):
            row = checkpoint(page)
            if len(row["solids"]) == completed_parts and len(row["cad"]["state"]["attempts"]) > completed_parts:
                prior = row
                page.reload()
                expect(page.locator("#resume")).to_be_visible()
                page.set_input_files("#gguf", weights)
                page.click("#resume")
                expect(page.locator("#note.error")).to_have_count(0)
        page.wait_for_timeout(300)
    assert prior or not interrupt
    raw = raw_checkpoint(page)
    saved = json.loads(raw)["state"]
    (out / "checkpoint.json").write_text(raw)
    if prior:
        assert prior["source"] == saved["source"]
        assert prior["solids"] == saved["solids"][:completed_parts]
        before = prior["cad"]["state"]["attempts"]
        after = saved["cad"]["state"]["attempts"]
        assert before[-1]["outcome"] == "interrupted"
        assert before == after[:len(before)] and len(after) > len(before)
        assert all(a["task"] == before[-1]["task"] for a in after[len(before):])
    expect(page.locator("#receipt")).to_have_text("9 / 9 actions verified" if carousel else "13 / 13 actions verified" if xyc else "4 / 4 actions verified")
    page.screenshot(path=out / "studio.png")
    for name in ("cad.json", "assembly.step", "source.json", "frame.json", "model.xml",
                 "configuration.json", "machine-package.json", "task.json"):
        download(page, f'a[download="{name}"]', out / name)
    download(page, "#audit", out / "simulation.json")
    page.reload()
    expect(page.locator("#state")).to_have_text("Complete", timeout=90000)
    expect(page.locator("#gguf")).to_have_value("")
    if xyc:
        expect(page.locator("#datum")).to_be_visible()
        expect(page.locator("#reading")).to_contain_text("C ")
        expect(page.locator("#track i")).to_have_count(3)
    if carousel:
        expect(page.locator("#track i")).to_have_count(1)
        expect(page.locator("#datum")).to_be_visible()
        page.click("#explode")
        expect(page.locator("#datum")).to_be_hidden()
        page.click("#section")
        expect(page.locator("#sectionView svg")).to_be_visible()
        page.click("#section")
        page.click("#explode")
        expect(page.locator("#datum")).to_be_visible()
    assert checkpoint(page) == saved
    page.click("#new")
    expect(page.locator("#brief")).to_have_value("")
    expect(page.locator("#view")).to_be_hidden()


def verify(out: Path) -> dict[str, Any]:
    """Verify cut geometry, parent pose, measured carriage movement and dwell checks."""
    cad = json.loads((out / "cad.json").read_bytes())
    step = (out / "assembly.step").read_bytes()
    assert step.startswith(b"ISO-10303-21;")
    assert hashlib.sha256(step).hexdigest() == cad["assembly_sha256"]
    assert cad["motion"] == "linear"
    base, carriage = cad["features_and_mates"]
    assert base["component"]["dimensions_mm"] == [260, 110, 16]
    assert "steel" in base["component"]["material"].lower() and not base["features"]
    assert carriage["component"]["dimensions_mm"] == [100, 80, 22]
    assert "alumin" in carriage["component"]["material"].lower()
    assert [f["kind"] for f in carriage["features"]] == ["pocket"]
    assert carriage["volume_mm3"] < 100 * 80 * 22
    assert carriage["mates"][base["component"]["id"]]["parent_face"] == "top"
    sim = json.loads((out / "simulation.json").read_bytes())
    assert sim["report"]["status"] == "completed"
    positions = []
    for receipt, target in zip(sim["report"]["receipts"], [64, 0, -64, 0], strict=True):
        obs = receipt["observations"]
        assert abs(obs["body:part_0:x_mm"]) < 1e-9
        assert abs(obs["body:part_1:x_mm"] - target) < 0.15
        assert receipt["status"] == "completed" and receipt["dwell_s"] >= 0.199
        positions.append(obs["body:part_1:x_mm"])
    frame = json.loads((out / "frame.json").read_bytes())
    assert frame["complete"] and frame["state"]["assembly_sha256"] == cad["assembly_sha256"]
    return dict(brief=BRIEF, assembly_sha256=cad["assembly_sha256"], engine=sim["engine"],
                mass_kg=cad["mass_kg"], observed_x_mm=positions, pocket=carriage["features"][0],
                seconds=sim["report"]["feedback"]["time_s"],
                feature_attempts=frame["state"]["attempts"])


def verify_xyc(out: Path, rectangular: bool = False) -> dict[str, Any]:
    """Transform each local pocket by the measured tray pose, independent of targets."""
    cad = json.loads((out / "cad.json").read_bytes())
    step = (out / "assembly.step").read_bytes()
    assert step.count(b"=MANIFOLD_SOLID_BREP(") == 5
    assert hashlib.sha256(step).hexdigest() == cad["assembly_sha256"]
    assert cad["motion"] == "xyc"
    frame = json.loads((out / "frame.json").read_bytes())
    assert frame["complete"] and frame["state"]["assembly_sha256"] == cad["assembly_sha256"]
    assert frame["state"]["files"] == cad["component_sha256"]
    solids = json.loads((out / "checkpoint.json").read_bytes())["state"]["solids"]
    assert [hashlib.sha256(v.encode()).hexdigest() for v in solids] == cad["component_sha256"]
    config = json.loads((out / "configuration.json").read_bytes())
    for artifact in config["artifacts"]:
        assert artifact["path"] in {"model.xml", "assembly.step", "cad.json"}
        assert hashlib.sha256((out / artifact["path"]).read_bytes()).hexdigest() == artifact["sha256"]
    dims = [[560, 420, 24], [300, 400, 28], [268, 228, 22], [164, 136, 24], [150, 120, 16]]
    if not rectangular:
        dims[3:] = [[216, 216, 24], [182, 182, 16]]
        assert b"CYLINDRICAL_SURFACE(" in step and b"=CIRCLE(" in step
    materials = ["steel", "aluminum", "steel", "brass", "nylon"]
    parts = cad["features_and_mates"]
    assert [p["component"]["dimensions_mm"] for p in parts] == dims
    assert [p["component"]["material"] for p in parts] == materials
    assert [len(p["features"]) for p in parts] == ([8, 0, 0, 0, 12] if rectangular else [8, 8, 0, 16, 12])
    for i, (part, (w, h, t)) in enumerate(zip(parts, dims, strict=True)):
        if rectangular:
            volume = w * h * t
        elif i < 3:
            radius = part["profile"]["corner_radius_mm"]
            assert 0 < radius < min(w, h)/2
            volume = (w*h - (4-math.pi)*radius**2)*t
        else:
            assert part["profile"]["diameter_mm"] == w == h
            volume = math.pi*(w/2)**2*t
        if i:
            parent = parts[i-1]["component"]["id"]
            assert part["mates"][parent]["parent_face"] == "top"
            assert part["contact_area_mm2"][parent] > 0
        for f in part["features"]:
            assert f["kind"] == ("through" if i < 4 else "pocket")
            area = f["width_mm"] * f["height_mm"]
            if not rectangular:
                assert f["shape"] == ("obround" if i == 0 else "circle")
                area -= (4-math.pi)*f["radius_mm"]**2
            volume -= area * f.get("depth_mm", t)
        assert math.isclose(volume, part["volume_mm3"])
    axes = cad["axes"]
    assert [a["axis_id"] for a in axes] == ["x", "y", "yaw"]
    assert [a["limit"] for a in axes] == [117, 77, 100]
    for index in (0, 1):
        moving = sum(p["mass_kg"] for p in cad["parts"][index+1:])
        assert math.isclose(moving, axes[index]["moving_mass_kg"])
    sim = json.loads((out / "simulation.json").read_bytes())
    assert sim["report"]["status"] == "completed"
    receipts = sim["report"]["receipts"]
    assert len(receipts) == 13
    errors = []
    positions = []
    for i, receipt in enumerate(receipts):
        obs = receipt["observations"]
        assert receipt["status"] == "completed" and receipt["dwell_s"] >= 0.199
        assert obs["body:part_0:travel_mm"] < 1e-9
        x, y = obs["body:part_4:x_mm"], obs["body:part_4:y_mm"]
        c, s = obs["body:part_4:rotation_0"], obs["body:part_4:rotation_3"]
        yaw = math.degrees(math.atan2(s, c))
        positions.append([round(v, 6) for v in (x, y, yaw)])
        assert abs(obs["body:part_1:y_mm"]) < 1e-8
        assert abs(obs["body:part_2:rotation_0"] - 1) < 1e-8
        assert abs(obs["body:part_3:rotation_3"] - s) < 1e-8
        assert all(abs(obs[f"body:part_{j}:x_mm"] - x) < 1e-8 for j in (1, 2, 3))
        assert all(abs(obs[f"body:part_{j}:y_mm"] - y) < 1e-8 for j in (2, 3))
        if i == 12:
            assert receipt["action_id"] == "home" and max(abs(x), abs(y), abs(yaw)) < 0.15
            continue
        assert receipt["action_id"] == f"align_{i+1:02}"
        assert abs(yaw - (30 if i % 2 == 0 else -30)) < 0.15
        u, v = parts[-1]["features"][i]["offset_mm"]
        if rectangular:
            assert math.isclose(u, (i % 4 - 1.5) * 37.5)
            assert math.isclose(v, (i // 4 - 1) * 40)
        else:
            radius = parts[-1]["profile"]["pitch_radius_mm"]
            assert abs(u - radius * math.cos(i*math.pi/6)) < 1e-7
            assert abs(v - radius * math.sin(i*math.pi/6)) < 1e-7
        errors.append(math.hypot(x + c * u - s * v, y + s * u + c * v))
    assert max(errors) < 0.15, errors
    return dict(brief=RECTANGULAR if rectangular else XYC, assembly_sha256=cad["assembly_sha256"], engine=sim["engine"],
                mass_kg=cad["mass_kg"], axes=axes, measured_xy_mm_c_deg=positions,
                actions=len(receipts), max_alignment_error_mm=max(errors),
                seconds=sim["report"]["feedback"]["time_s"],
                feature_attempts=frame["state"]["attempts"])


def verify_carousel(out: Path) -> dict[str, Any]:
    """Verify tool locations at rest against the actual CAD pitch circle."""
    cad = json.loads((out / "cad.json").read_bytes())
    step = (out / "assembly.step").read_bytes()
    assert hashlib.sha256(step).hexdigest() == cad["assembly_sha256"]
    assert step.count(b"=MANIFOLD_SOLID_BREP(") == 12 and b"CONICAL_SURFACE" in step
    assert cad["motion"] == "carousel" and len(cad["parts"]) == 12
    assert [p["component"]["material"] for p in cad["features_and_mates"]] == [
        "steel", "brass", "steel", "aluminum", "steel"]
    assert [p["component"]["dimensions_mm"] for p in cad["features_and_mates"]] == [
        [230, 230, 114], [96, 96, 38], [104, 104, 136], [308, 308, 58], [46, 46, 86]]
    frame = json.loads((out / "frame.json").read_bytes())
    assert frame["complete"] and frame["state"]["assembly_sha256"] == cad["assembly_sha256"]
    assert frame["state"]["files"] == cad["component_sha256"]
    for artifact in json.loads((out / "configuration.json").read_bytes())["artifacts"]:
        assert artifact["path"] in {"model.xml", "assembly.step", "cad.json"}
        assert hashlib.sha256((out / artifact["path"]).read_bytes()).hexdigest() == artifact["sha256"]
    pitch = cad["features_and_mates"][3]["features"][0]["offset_mm"][0]
    sim = json.loads((out / "simulation.json").read_bytes())
    receipts = sim["report"]["receipts"]
    assert sim["report"]["status"] == "completed" and len(receipts) == 9
    errors = []
    for i, receipt in enumerate(receipts):
        obs = receipt["observations"]
        assert receipt["status"] == "completed" and receipt["dwell_s"] >= 0.199
        assert all(obs[f"body:part_{j}:travel_mm"] < 1e-8 for j in (0, 1))
        assert receipt["action_id"] == ("home" if i == 8 else f"socket_{i+1:02}")
        body = f"body:part_{4+i%8}:"
        errors.append(math.hypot(obs[body+"x_mm"]-pitch, obs[body+"y_mm"]))
    assert max(errors) < 0.15, errors
    return dict(brief=CAROUSEL, assembly_sha256=cad["assembly_sha256"], engine=sim["engine"],
                mass_kg=cad["mass_kg"], pitch_mm=pitch, alignment_errors_mm=errors, actions=len(receipts))


def main() -> None:
    """Run without a web server, native model process or network access."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("gguf", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--carousel", action="store_true")
    parser.add_argument("--xyc", action="store_true")
    parser.add_argument("--rectangular", action="store_true", help="Original rectangular XYC example")
    parser.add_argument("--interrupt", action="store_true")
    args = parser.parse_args()
    args.xyc = args.xyc or args.rectangular
    if args.carousel and args.xyc:
        parser.error("Select one machine profile")
    args.output.mkdir(parents=True, exist_ok=False)
    requests: list[str] = []
    errors: list[str] = []
    start = time.monotonic()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        context = browser.new_context(offline=True, service_workers="block",
                                      viewport={"width": 1440, "height": 1024})
        context.on("request", lambda r: requests.append(r.url))
        page = context.new_page()
        page.on("pageerror", lambda e: errors.append(str(e)))
        exercise(page, args.html.resolve(), args.gguf.resolve(), args.output, args.interrupt, args.xyc, args.rectangular, args.carousel)
        version = browser.version
        browser.close()
    assert not errors, errors
    external = [r for r in requests if not (r.startswith("blob:") or
                r.split("#")[0] == args.html.resolve().as_uri())]
    assert not external, external
    result = verify_carousel(args.output) if args.carousel else verify_xyc(args.output, args.rectangular) if args.xyc else verify(args.output)
    with args.gguf.open("rb") as f:
        result.update(html_sha256=hashlib.sha256(args.html.read_bytes()).hexdigest(),
                      wall_seconds=round(time.monotonic()-start, 1),
                      model_sha256=hashlib.file_digest(f, "sha256").hexdigest(),
                      chromium=version, offline=True, external_requests=external,
                      interrupted=args.interrupt, reloaded_without_model=True)
    (args.output / "results.json").write_text(json.dumps(result, indent=2) + "\n")
    (args.output / "pending.json").unlink(missing_ok=True)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
