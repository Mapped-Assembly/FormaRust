#!/usr/bin/env python3
"""Build the catalog through offline Studio and audit the actual downloaded files."""
from __future__ import annotations

import argparse
from collections import Counter
from itertools import product
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
import os
from pathlib import Path
import runpy
from typing import Any
import xml.etree.ElementTree as ET

from playwright.sync_api import Page, expect, sync_playwright

HERE = Path(__file__).resolve().parent
RECIPES = json.loads((HERE.parent / "crates/forma-core/src/guided/cad/catalog.json").read_text())


def download(page: Page, selector: str, target: Path) -> None:
    """Use the Studio download control to preserve the original output."""
    with page.expect_download() as result:
        page.locator(selector).click()
    result.value.save_as(target)


def build(app: Path, directory: Path, scale: float, indexes: list[int]) -> None:
    """Exercise the operator path in a new offline Chromium profile."""
    errors: list[str] = []
    external: list[str] = []
    url = app.resolve().as_uri()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        context = browser.new_context(offline=True, service_workers="block",
                                      viewport={"width": 1240, "height": 986})
        context.on("request", lambda r: external.append(r.url[:150])
                   if not r.url.startswith(("blob:", url)) else None)
        for i in indexes:
            recipe = RECIPES[i]
            folder = directory / f"{i+1:02}-{recipe['name'].replace(' ', '-')}"
            folder.mkdir(parents=True, exist_ok=True)
            page = context.new_page()
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.goto(url)
            expect(page.locator("#recipe option")).to_have_count(len(RECIPES))
            page.select_option("#recipe", recipe["name"])
            for selector in ("#partWidth", "#partHeight", "#partDepth", "#partBore"):
                if page.is_visible(selector):
                    page.fill(selector, str(float(page.input_value(selector))*scale))
            page.click("#makePart")
            try:
                expect(page.locator("#state")).to_have_text("Complete", timeout=60000)
                expect(page.locator("#receipt")).to_have_text("4 / 4 actions verified")
                expect(page.locator("#gguf")).to_have_value("")
                for name in ("assembly.step", "model.xml", "cad.json", "frame.json"):
                    download(page, f'a[download="{name}"]', folder/name)
                download(page, "#audit", folder/"simulation.json")
                if scale == 1:
                    page.locator("#stage").screenshot(path=folder/"part.png",
                        style="#tools, #caption { visibility: hidden }")
                if "section" in recipe:
                    page.click("#section")
                    expect(page.locator("#sectionView svg")).to_be_visible()
                    if scale == 1:
                        page.locator("#stage").screenshot(path=folder/"section.png")
                    page.click("#section")
                    expect(page.locator("#explode")).to_be_hidden()
                print(browser.version, folder, flush=True)
                assert not errors and not external, (errors, external)
            except Exception:
                print(folder, errors, external, page.inner_text("#note"), page.inner_text("#partError"))
                page.screenshot(path=folder/"failure.png")
                raise
            finally:
                page.close()
        browser.close()


GUIDED = [
    dict(name="hose barb", size=[42, 42, 78], bore=13),
    dict(name="ported block", size=[130, 90, 44], bore=21),
]


def guided(app: Path, model: Path, directory: Path) -> None:
    """Generate two custom briefs through the library and run automatic motion selection."""
    driver = runpy.run_path(str(HERE/"verify-browser-studio.py"))
    url = app.resolve().as_uri()
    for i, spec in enumerate(GUIDED):
        folder = directory / f"{i+1:02}-{spec['name'].replace(' ', '-')}"
        folder.mkdir(parents=True)
        errors: list[str] = []
        with sync_playwright() as pw:
            browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"),
                                         args=["--enable-unsafe-swiftshader"])
            page = browser.new_context(offline=True, service_workers="block",
                                       viewport={"width": 1450, "height": 1050}).new_page()
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.on("request", lambda r: errors.append(r.url[:150])
                    if not r.url.startswith(("blob:", url)) else None)
            page.goto(url)
            expect(page.locator("#recipe option")).to_have_count(len(RECIPES))
            page.select_option("#recipe", spec["name"])
            page.fill("#partWidth", str(spec["size"][0]))
            page.fill("#partBore", str(spec["bore"]))
            page.click("#asBrief")
            page.select_option("#motion", "")
            page.set_input_files("#gguf", model)
            page.click("#build")
            page.wait_for_function("""() => document.querySelector('#state').textContent === 'Complete'
                || document.querySelector('#note.error')""", timeout=900000)
            assert page.inner_text("#state") == "Complete", page.inner_text("#note")
            expect(page.locator("#receipt")).to_have_text("4 / 4 actions verified")
            (folder/"checkpoint.json").write_text(driver["raw_checkpoint"](page))
            page.screenshot(path=folder/"run.png")
            for name in ("assembly.step", "model.xml", "cad.json", "frame.json",
                         "source.json", "configuration.json", "machine-package.json", "task.json"):
                download(page, f'a[download="{name}"]', folder/name)
            download(page, "#audit", folder/"simulation.json")
            assert not errors, errors
            print(browser.version, folder, page.inner_text("#calls"), flush=True)
            browser.close()


def section_check(solid: Any, design: dict[str, Any], size: list[float], bore: float,
                  helpers: dict[str, Any]) -> dict[str, Any]:
    """Slice across the STEP faces away from seams and verify both meridians."""
    from OCP.BRepAdaptor import BRepAdaptor_Curve
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Section
    from OCP.GeomAbs import GeomAbs_Line
    from OCP.gp import gp_Pln
    from OCP.TopAbs import TopAbs_EDGE
    from OCP.TopoDS import TopoDS

    name = design["name"]
    section = BRepAlgoAPI_Section(solid, gp_Pln(3., -4., 0., 0.))
    if not section.IsDone():
        raise ValueError(f"{name}: cannot section STEP")
    trace = [(size[0]*r/200 if r else bore/2, size[2]*z/100) for r,z in design["section"]]
    expected = Counter()
    for side in [-1, 1]:
        path = [(round(side*r, 6), round(z, 6)) for r,z in trace]
        expected.update(tuple(sorted(pair)) for pair in zip(path, path[1:]+path[:1]))
    actual = Counter()
    for edge in helpers["shapes"](section.Shape(), TopAbs_EDGE):
        c = BRepAdaptor_Curve(TopoDS.Edge_s(edge))
        if c.GetType() != GeomAbs_Line:
            raise ValueError(f"{name}: unexpected curved section")
        pts = [c.Value(u) for u in (c.FirstParameter(), c.LastParameter())]
        actual[tuple(sorted((round(p.X()/0.8,6), round(p.Z(),6)) for p in pts))] += 1
    # Independent design intent, including if the catalog entry itself regresses.
    lands = sum(1 for (x,z),(u,v) in actual if x==u==round(size[0]/2,6) and v>z)
    if name in ("V pulley", "double sheave") and lands != {"V pulley":2, "double sheave":3}[name]:
        raise ValueError(f"{name}: wrong groove count ({lands} outer lands)")
    if actual != expected:
        raise ValueError(f"{name}: axial STEP section differs from requested profile")
    return dict(section_edges=sum(actual.values()), outer_lands=lands)


def milling_check(solid: Any, design: dict[str, Any], size: list[float], bore: float,
                  helpers: dict[str, Any]) -> dict[str, Any]:
    """Match every rounded wall including slot ends, cut depth and hole positions."""
    w,h,t = size
    span = min(w,h)
    name = design["name"]
    expected = Counter()

    def wall(*coords: float) -> tuple[float, ...]:
        """Use a one nanometre coordinate grid to group quarter cylinders."""
        return tuple(round(v,6) for v in coords)

    def contour(x: float, y: float, a: float, b: float, r: float, depth: float) -> None:
        """Predict cylindrical quadrants in stock coordinates independently of the report."""
        for i,j in product([-1,1], repeat=2):
            expected[wall(x+i*(a/2-r), y+j*(b/2-r), r, t/2-depth, t/2)] += 1

    contour(0,0,w,h,span*design["corner"]/100,t)
    if bore:
        contour(0,0,bore,bore,bore/2,t)
    if name == "mounting flange":
        for i in range(8):
            angle = i*math.pi/4
            contour(.38*w*math.cos(angle), .38*w*math.sin(angle), .09*w, .09*w, .045*w,t)
    else:
        for cx,cy,a,b,d in design["cuts"]:
            for x,y in product({-cx,cx},{-cy,cy}):
                contour(x*w/100,y*h/100,a*span/100,b*span/100,min(a,b)*span/200,d*t/100)
    actual = Counter(wall(*c) for c in helpers["cylinders"](solid))
    if actual != expected:
        raise ValueError(f"{name}: STEP wall locations, radii or depths differ")
    return dict(cylindrical_quadrants=sum(actual.values()))


def pin_check(receipts: list[dict[str, Any]], pitch: float) -> dict[str, Any]:
    """Require measured follower motion and opposite loaded contacts, including dwell."""
    forces = []
    for receipt,goal in zip(receipts,[-60,0,75,0],strict=True):
        obs=receipt["observations"]
        yaw=math.degrees(math.atan2(obs["body:follower:rotation_3"],obs["body:follower:rotation_0"]))
        assert abs(yaw-goal)<0.8 and obs["max_penetration_mm"]<=0.02
        assert obs["body:follower:angular_speed_rad_s"]<=0.01
        if goal:
            side="stop_neg" if goal>0 else "stop_pos"
            force=obs[f'contact:["load_pin","{side}"]']
            # Passive spring reaction must balance pin torque at dwell.
            assert math.isclose(pitch*.001*force,.04*abs(math.radians(yaw)),rel_tol=.05)
            forces.append(force)
    return dict(pin_forces_n=forces,pitch_radius_mm=pitch)


def audit(directory: Path, scale: float, designs: list[dict[str, Any]] = RECIPES) -> list[dict[str, Any]]:
    """Read each exported B-rep and verify its envelope, bore, mass and inertia."""
    from OCP.Bnd import Bnd_Box
    from OCP.BRepBndLib import BRepBndLib
    from OCP.STEPControl import STEPControl_Reader
    helpers = runpy.run_path(str(HERE/"verify-profile-step.py"))
    output = []
    for i, recipe in enumerate(designs):
        folder = directory / f"{i+1:02}-{recipe['name'].replace(' ', '-')}"
        cad = json.loads((folder/"cad.json").read_bytes())
        frame = json.loads((folder/"frame.json").read_bytes())
        sim = json.loads((folder/"simulation.json").read_bytes())
        assert frame["complete"] and frame["state"]["files"] == [cad["assembly_sha256"]]
        assert sim["report"]["status"] == "completed"
        receipts = sim["report"]["receipts"]
        assert len(receipts) == 4
        for receipt, angle in zip(receipts, [-60, 0, 75, 0], strict=True):
            obs = receipt["observations"]
            yaw = math.degrees(math.atan2(obs["body:part_0:rotation_3"], obs["body:part_0:rotation_0"]))
            assert abs(yaw-angle) < 0.15 and receipt["dwell_s"] >= 0.199
        step = folder/"assembly.step"
        result = helpers["validate"](step, cad["assembly_sha256"], cad["parts"],
                                     ET.parse(folder/"model.xml").getroot())
        reader = STEPControl_Reader()
        reader.ReadFile(str(step))
        assert reader.TransferRoots() == 1
        solid = reader.OneShape()
        box = Bnd_Box()
        BRepBndLib.AddOptimal_s(solid, box, False, False)
        bounds = box.Get()
        for axis, extent in enumerate(recipe["size"]):
            helpers["compare"](bounds[axis+3]-bounds[axis], extent*scale)
        if recipe["bore"]:
            assert any(math.hypot(x, y) < 1e-7 and abs(2*r-recipe["bore"]*scale) < 1e-7
                       for x, y, r, _, _ in helpers["cylinders"](solid))
        design = next(r for r in RECIPES if r["name"] == recipe["name"])
        size = [v*scale for v in recipe["size"]]
        check = section_check if "section" in design else milling_check
        metrics = check(solid, design, size, recipe["bore"]*scale, helpers)
        accepted, = cad["features_and_mates"]
        assert accepted["role"] == recipe["name"]
        assert accepted["component"]["material"] == recipe.get("material", design["material"])
        screen = cad["manufacturing"]
        assert screen["lower_bound_mm"] >= .5-1e-9
        if recipe["name"] == "mounting flange":
            metrics.update(pin_check(receipts,.38*size[0]))
            assert math.isclose(cad["pin_interface"]["worst_case_clearance_mm"],.04, abs_tol=1e-7)
        output.append(dict(**metrics,minimum_spacing_mm=screen["minimum_spacing_mm"],name=recipe["name"], dimensions_mm=[v*scale for v in recipe["size"]],
                           bore_mm=recipe["bore"]*scale, sha256=result["sha256"], actions=len(receipts),
                           volume_mm3=result["solids"][0]["volume_mm3"], valid=result["validated"]))
    return output


def negative_controls(app: Path, directory: Path) -> None:
    """Challenge the form with a thin flange and the STEP verifier with a coherent wrong part."""
    directory.mkdir()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        page = browser.new_page(offline=True, service_workers="block")
        page.goto(app.resolve().as_uri())
        page.select_option("#recipe", "mounting flange")
        page.fill("#partBore", "88.42")
        page.click("#makePart")
        expect(page.locator("#partError")).to_contain_text("0.0100 mm")
        assert "#" not in page.url
        page.select_option("#recipe", "double sheave")
        page.fill("#partWidth", "120")
        page.fill("#partDepth", "36")
        page.fill("#partBore", "20")
        page.select_option("#alloy", "aluminum")
        page.click("#makePart")
        expect(page.locator("#state")).to_have_text("Complete", timeout=60000)
        for name in ("assembly.step","model.xml","cad.json","frame.json"):
            download(page, f'a[download="{name}"]',directory/name)
        download(page,"#audit",directory/"simulation.json")
        browser.close()


def reject_swap(directory: Path) -> None:
    """Pass a valid, same-envelope two-groove sheave to the one-groove audit."""
    try:
        audit(directory,1.,[dict(name="V pulley",size=[120,120,36],bore=20)])
    except ValueError as exc:
        if "wrong groove count" not in str(exc):
            raise
    else:
        raise AssertionError("Wrong groove count passed independent STEP inspection")


def main() -> None:
    """Test two sizes and require cubic volume scaling for each independent design."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--workers", type=int, choices=range(1, 5), default=1)
    parser.add_argument("--model", type=Path, help="Run the two measured GGUF briefs separately")
    parser.add_argument("--audit-only", action="store_true")
    args = parser.parse_args()
    scales = [("standard", 1.0), ("large", 1.5)]
    digest = hashlib.sha256(args.html.read_bytes()).hexdigest()
    marker = args.output/"html.sha256"
    if args.audit_only:
        if marker.read_text().strip() != digest:
            parser.error("HTML changed since this run")
    else:
        args.output.mkdir(parents=True, exist_ok=False)
        marker.write_text(digest+"\n")
        if args.model:
            guided(args.html, args.model, args.output/"guided")
        with ThreadPoolExecutor(max_workers=args.workers) as pool:
            tasks = [pool.submit(build, args.html, args.output/key, scale,
                                 list(range(offset, len(RECIPES), args.workers)))
                     for key, scale in scales for offset in range(args.workers)]
            for task in tasks:
                task.result()
        controls = args.output/"controls"
        controls.mkdir()
        negative_controls(args.html, controls/"01-V-pulley")
    reject_swap(args.output/"controls")
    data = {key: audit(args.output/key, scale) for key, scale in scales}
    for small, large in zip(data["standard"], data["large"], strict=True):
        assert math.isclose(large["volume_mm3"]/small["volume_mm3"], 1.5**3, rel_tol=1e-8)
    assert len({v["sha256"] for v in data["standard"]}) == len(RECIPES)
    if (args.output/"guided").exists():
        data["guided"] = audit(args.output/"guided", 1., GUIDED)
    data["negative_controls"] = {"web_0.01_mm": "rejected at build", "wrong_groove_count": "rejected on STEP readback"}
    data["html_sha256"] = digest
    (args.output/"results.json").write_text(json.dumps(data, indent=2)+"\n")


if __name__ == "__main__":
    main()
