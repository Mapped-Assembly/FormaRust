"""Compare native and standalone Rust workbench exports without a CAD dependency."""
import argparse
import copy
import importlib.util
import json
import math
import os
import subprocess
from pathlib import Path
from typing import Any

from playwright.sync_api import Page, expect, sync_playwright

Node = dict[str, Any]
MULTI = json.loads(Path("fixtures/boolean176/multiaxis.json").read_text())
FORK = json.loads(Path("fixtures/boolean176/clevis.json").read_text())
LIMIT = json.loads(Path("fixtures/boolean176/limits.json").read_text())


def cylinder(i: int, r: float, angle: float, h: float, y: float = 0, z: float = 0) -> list[Node]:
    """Place a cylinder by midpoint and axis in the XZ plane."""
    a = math.radians(angle)
    return [
        dict(id=i, feature=dict(kind="circle", radius=r, x=0, y=0)),
        dict(id=i+1, feature=dict(kind="extrude", profile=i, height=h),
             pose=dict(pitch=angle, x=-math.sin(a)*h/2, y=y, z=z-math.cos(a)*h/2)),
    ]


def op(i: int, left: int, right: int, mode: str = "cut", strict: bool = False) -> Node:
    """Construct a document operation using the same API as the editor."""
    return dict(id=i, feature=dict(kind="boolean", mode=mode, left=left, right=right,
                                   exact=strict, preview_steps=LIMIT["preview_steps"][0]))


def third_tool(i: int, r: float, pitch: float, yaw: float, center: list[float],
               length: float) -> list[Node]:
    """Orient a finite cutter about its midpoint."""
    nodes = cylinder(i, r, pitch, length)
    pose = nodes[1]["pose"]
    a = math.radians(yaw)
    x, y, z = center
    pose.update(x=x+pose["x"]*math.cos(a), y=y+pose["x"]*math.sin(a), z=z+pose["z"], yaw=yaw)
    return nodes


def multiaxis() -> dict[str, tuple[list[Node], float | None]]:
    """Construct independently oriented finite cylinders and mixed-profile stock."""
    result = {}
    h = MULTI["length_mm"]
    for family in ("orthogonal", "unequal", "offset"):
        a, b, r = MULTI["orthogonal_radii_mm" if family == "orthogonal" else "unequal_radii_mm"]
        pose = MULTI["third_axis"] if family == "offset" else dict(pitch=90, yaw=90, center_mm=[0, 0, 0])
        equal = family == "orthogonal"
        shared = 8*(2-math.sqrt(2))*a**3
        volume = math.pi*a*a*h
        pair = 16*a**3/3
        for mode, expected in (("intersect", shared), ("union", 3*volume-3*pair+shared),
                               ("cut", volume-2*pair+shared)):
            nodes = cylinder(1, a, 0, h)+cylinder(3, b, 90, h)+[op(5, 2, 4, mode, equal)]
            nodes += third_tool(6, r, pose["pitch"], pose["yaw"], pose["center_mm"], h)
            result[family+"-"+mode] = (nodes+[op(8, 5, 7, mode, equal)], expected if equal else None)
    w, d, t = MULTI["block_mm"]
    for name, radius in (("block", 0), ("rounded", 6), ("edited", 6)):
        nodes = [dict(id=1, feature=dict(kind="rectangle", x=0, y=0, width=w, height=d)),
                 dict(id=2, feature=dict(kind="extrude", profile=1, height=t), pose=dict(z=-t/2))]
        if radius:
            nodes.append(dict(id=3, feature=dict(kind="fillet", radius=radius, body=2, corner=0)))
        for i, size in enumerate(MULTI["block_bores_mm"]):
            k = len(nodes)+1
            drill = size+1 if i == 2 and name == "edited" else size
            nodes += third_tool(k, drill, 90 if i else 0, 90 if i == 2 else 0, [0, 0, 0], h)
            nodes.append(op(k+2, k-1, k+1, strict=i == 0))
        result[name] = (nodes, None)
    for name in ("block", "rounded", "orthogonal-intersect", "offset-cut"):
        for scale in MULTI["scales"]:
            if scale == 1:
                continue
            nodes, expected = copy.deepcopy(result[name])
            for node in nodes:
                for item in (node["feature"], node.get("pose", {})):
                    for field in ("radius", "height", "width", "x", "y", "z"):
                        if field in item:
                            item[field] *= scale
            result[f"{name}_x{scale}"] = (nodes, None if expected is None else expected*scale**3)
    return result


def grazing_volume(depth: float) -> float:
    """Integrate the product of the two chord lengths in their narrow overlap."""
    # y = 10 - depth*sin(t)^2 keeps both ends smooth. This independent
    # Simpson calculation uses distances from the poles, avoiding cancellation.
    n = 1024
    delta = math.pi / (2*n)
    terms = []
    for i in range(1, n):
        s, c = math.sin(i*delta), math.cos(i*delta)
        p, q = depth*s*s, depth*c*c
        area = 4*math.sqrt(p*(20-p)*q*(12-q))
        terms.append((4 if i % 2 else 2)*area*2*depth*s*c)
    return math.fsum(terms)*delta/3


def concave_cases() -> dict[str, tuple[list[Node], float | None]]:
    """Drill both arms of a clevis, then approach external cylinder contact."""
    result = {}
    for scale in LIMIT["scales"]:
        w, d, t, slot, length, r, h, y = (
            FORK[key+"_mm"]*scale for key in
            ("width", "depth", "thickness", "slot_width", "slot_depth",
             "pin_radius", "pin_length", "pin_y")
        )
        pitch = FORK["pitch_deg"]
        arm = (w-slot)/2
        path = [(w, 0), (d, 90), (arm, 180), (length, -90),
                (slot, 180), (length, 90), (arm, 180)]
        for rounded in (False, True):
            if not rounded and scale != 1:
                continue
            segments = [dict(length=v, angle=a, sweep=-180 if rounded and i == 4 else 0)
                        for i, (v, a) in enumerate(path)]
            stock = [dict(id=1, feature=dict(kind="path", x=-w/2, y=-d/2, segments=segments, closing=0)),
                     dict(id=2, feature=dict(kind="extrude", profile=1, height=t), pose=dict(z=-t/2))]
            volume = (w*d - slot*length - (math.pi*slot**2/8 if rounded else 0))*t
            area = math.pi*r*r
            overlap = 2*arm*area/math.sin(math.radians(pitch))
            key = "clevis" if rounded else "fork"
            for mode, expected in (("cut", volume-overlap), ("intersect", overlap),
                                   ("union", volume+h*area-overlap)):
                nodes = stock+cylinder(3, r, pitch, h, y)+[op(5, 2, 4, mode, True)]
                result[f"{key}-{mode}-{scale}"] = (nodes, expected)
            if rounded and scale == 1:
                # Moving the pin into the slot end needs a non-conic trim.
                result["slot-wall"] = (stock+cylinder(3, r, pitch, h, -8)+[op(5, 2, 4)], None)
    # Oblique, non-axis-aligned sides create many irrelevant intersections
    # between their supporting planes. Exercise the per-face budget fallback.
    for teeth in (6, 10):
        points = []
        for i in range(2*teeth):
            angle = 0.35 + math.pi*i/teeth
            radius = 12 if i % 2 else 25
            points.append((radius*math.cos(angle), radius*math.sin(angle)))
        segments = []
        for (x, y), (u, v) in zip(points, points[1:]):
            segments.append(dict(length=math.hypot(u-x, v-y),
                                 angle=math.degrees(math.atan2(v-y, u-x)), sweep=0))
        profile = dict(kind="path", x=points[0][0], y=points[0][1], segments=segments, closing=0)
        stock = [dict(id=1, feature=profile),
                 dict(id=2, feature=dict(kind="extrude", profile=1, height=6), pose=dict(z=-3))]
        nodes = stock+cylinder(3, 2, 23, 40)+[op(5, 2, 4, strict=True)]
        area = teeth*12*25*math.sin(math.pi/teeth)
        result[f"star-{teeth}"] = (nodes, 6*(area-4*math.pi/math.cos(math.radians(23))))
    for depth in FORK["overlap_mm"]:
        shared = grazing_volume(depth)
        pair = cylinder(1, 10, 0, 100)+cylinder(3, 6, 90, 100, 16-depth)
        for mode, expected in (("cut", 10000*math.pi-shared), ("intersect", shared),
                               ("union", 13600*math.pi-shared)):
            result[f"grazing-{mode}-{depth}"] = (pair+[op(5, 2, 4, mode)], expected)
    return result


def cases() -> dict[str, tuple[list[Node], float | None]]:
    """Pin geometry and analytic expectations independently of exported data."""
    result = {}
    for k in LIMIT["scales"]:
        r, h = LIMIT["radius_mm"]*k, LIMIT["length_mm"]*k
        full = math.pi*r*r*h
        for angle in LIMIT["angles_deg"]:
            common = 16*r**3/(3*math.sin(math.radians(angle)))
            for mode, v in [("intersect", common), ("union", 2*full-common), ("cut", full-common)]:
                pair = cylinder(1, r, 0, h) + cylinder(3, r, angle, h)
                result[f"{angle}-{mode}-{k}"] = (pair+[op(5, 2, 4, mode, True)], v)
    for mode in ("cut", "intersect", "union"):
        result["skew-"+mode] = (cylinder(1, 10, 0, 100)+cylinder(3, 8, 47, 100, 3)
                                +[op(5, 2, 4, mode)], None)
    result["short"] = (cylinder(1, 10, 0, 24)+cylinder(3, 10, 37, 24)
                       +[op(5, 2, 4, "intersect", True)], None)
    result["cavity"] = (cylinder(1, 16, 0, 80)+cylinder(3, 5, 37, 16)
                        +[op(5, 2, 4, strict=True)], math.pi*(16**2*80-5**2*16))
    result["cross"] = (cylinder(1, 10, 0, 100)+cylinder(3, 6, 90, 100)
                       +[op(5, 2, 4)]+cylinder(6, 3, 37, 100, z=19)+[op(8, 5, 7)], None)
    result["tube"] = (cylinder(1, 16, 0, 80)+cylinder(3, 10, 0, 90)
                      +[op(5, 2, 4)]+cylinder(6, 6, 37, 100)+[op(8, 5, 7)], None)
    plate = [dict(id=1, feature=dict(kind="rectangle", x=0, y=0, width=66, height=42)),
             dict(id=2, feature=dict(kind="extrude", profile=1, height=14), pose=dict(z=-7))]
    result["plate"] = (plate+cylinder(3, 4, 41, 60, 7)+[op(5, 2, 4, strict=True)],
                       66*42*14-16*math.pi*14/math.cos(math.radians(41)))
    # Rotate and translate the entire pair before intersection, including
    # both input placements. This exercises axes with no world alignment.
    turned = copy.deepcopy(result["37-intersect-1"][0])
    for node in (turned[1], turned[3]):
        angle = node["pose"]["pitch"] + 21
        tilt, azimuth = math.radians(angle), math.radians(53)
        node["pose"] = dict(yaw=53, pitch=angle, x=100-50*math.sin(tilt)*math.cos(azimuth),
                            y=70-50*math.sin(tilt)*math.sin(azimuth), z=-30-50*math.cos(tilt))
    result["turned"] = (turned, result["37-intersect-1"][1])
    for name in ("skew-cut", "skew-union", "skew-intersect", "tube", "cross", "cavity", "plate"):
        for scale in LIMIT["scales"]:
            if scale == 1:
                continue
            nodes, expected = copy.deepcopy(result[name])
            for node in nodes:
                for item in (node["feature"], node.get("pose", {})):
                    for field in ("radius", "height", "width", "x", "y", "z"):
                        if field in item:
                            item[field] *= scale
            result[f"{name}_x{scale}"] = (nodes, None if expected is None else expected*scale**3)
    return result


def save(page: Page, path: Path) -> None:
    """Download a STEP file or editable JSON via the public controls."""
    with page.expect_download() as pending:
        page.click("#wb-step" if path.suffix == ".step" else "#wb-save")
        assert not page.locator("#wb-status.bad").count(), page.inner_text("#wb-status")
    pending.value.save_as(path)


def run(page: Page, out: Path, native: Path) -> dict[str, Any]:
    """Exercise identical documents through the native example and browser UI."""
    if not page.locator("#wb").count():
        page.click("#workbench")
    page.wait_for_selector("#wb-ink")
    assert page.evaluate("!navigator.onLine")
    page.click("#wb-manifold")
    expect(page.locator("#wb-boolean")).to_contain_text("Bounded")
    save(page, out/"Manifold.step")
    save(page, out/"Manifold.forma.json")
    page.screenshot(path=out/"Manifold.png")
    page.check("#wb-exact")
    page.click("#wb-apply")
    expect(page.locator("#wb-status.bad")).to_contain_text("Exact Boolean")
    save(page, out/"rollback.step")
    assert (out/"rollback.step").read_bytes() == (out/"Manifold.step").read_bytes()
    page.click("#wb-junction")
    expect(page.locator("#wb-boolean")).to_contain_text("Bounded")
    save(page, out/"Three-Axis-Block.step")
    save(page, out/"Three-Axis-Block.forma.json")
    page.screenshot(path=out/"Three-Axis-Block.png")
    page.check("#wb-exact")
    page.click("#wb-apply")
    expect(page.locator("#wb-status.bad")).to_contain_text("Exact Boolean")
    save(page, out/"prior.step")
    original = (out/"Three-Axis-Block.step").read_bytes()
    assert (out/"prior.step").read_bytes() == original
    page.click('#wb-tree [data-id="10"]')
    page.fill('[data-field="/feature/radius"]', '7')
    page.click("#wb-apply")
    assert not page.locator("#wb-status.bad").count(), page.inner_text("#wb-status")
    save(page, out/"rebuilt.step")
    assert (out/"rebuilt.step").read_bytes() != original
    page.click("#wb-undo")
    save(page, out/"undone.step")
    assert (out/"undone.step").read_bytes() == original
    page.click("#wb-clevis")
    expect(page.locator("#wb-boolean")).to_contain_text("Exact")
    save(page, out/"Clevis.step")
    save(page, out/"Clevis.forma.json")
    page.screenshot(path=out/"Clevis.png")
    page.select_option('[data-field="/feature/mode"]', "intersect")
    page.click("#wb-apply")
    report = json.loads(page.get_attribute("#wb-boolean", "data-result") or "{}")
    assert report["solid_count"] == 2 and report["quality"] == "exact"
    save(page, out/"Pin-Intersection.step")
    results = {}
    for key, (nodes, expected) in (concave_cases() | multiaxis() | cases()).items():
        print(key, flush=True)
        args = json.dumps(dict(op="load", nodes=nodes))
        proc = subprocess.run([native.resolve()], input=args, capture_output=True, text=True)
        assert proc.returncode == 0, proc.stderr
        info = json.loads(proc.stderr)
        (out/f"{key}.native.step").write_text(proc.stdout)
        design = out/f"{key}.json"
        design.write_text(json.dumps(dict(version=1, nodes=nodes)))
        page.click("#wb-new")
        page.set_input_files("#wb-file", design)
        page.wait_for_selector("#wb-boolean, #wb-status.bad")
        assert not page.locator("#wb-status.bad").count(), page.inner_text("#wb-status")
        observed = json.loads(page.get_attribute("#wb-boolean", "data-result") or "{}")
        assert observed["quality"] == info["quality"] and observed["quality"] != "faceted"
        assert observed["solid_count"] == info["solid_count"]
        if key.startswith(("fork-", "clevis-", "star-")):
            assert observed["quality"] == "exact"
            assert observed["solid_count"] == (2 if "-intersect-" in key else 1)
        if key.startswith("grazing-") or key == "slot-wall":
            assert observed["quality"] == "bounded"
        assert observed["surfaces"] == info["surfaces"]
        if info["quality"] == "bounded":
            assert observed["trim_tolerance_mm"] == LIMIT["trim_mm"]
        volume = info["volume_mm3"]
        assert math.isclose(observed["volume_mm3"], volume, rel_tol=LIMIT["native_relative"])
        if expected is not None:
            assert math.isclose(volume, expected, rel_tol=LIMIT["native_relative"])
        first = out/f"{key}.step"
        save(page, first)
        page.fill('[data-field="/feature/preview_steps"]', str(LIMIT["preview_steps"][1]))
        page.click("#wb-apply")
        assert not page.locator("#wb-status.bad").count(), page.inner_text("#wb-status")
        save(page, out/"fine.step")
        assert (out/"fine.step").read_bytes() == first.read_bytes()
        results[key] = dict(quality=info["quality"], solids=info["solid_count"],
                            native=volume, wasm=observed["volume_mm3"], reference=expected)
    for suffix in ("", "_x0.1", "_x10"):
        k = 1 if not suffix else float(suffix[2:])
        for platform in ("native", "wasm"):
            shared = results["skew-intersect"+suffix][platform]
            cut = results["skew-cut"+suffix][platform]
            union = results["skew-union"+suffix][platform]
            assert math.isclose(cut+shared, math.pi*10000*k**3, rel_tol=LIMIT["native_relative"])
            assert math.isclose(union+shared, math.pi*16400*k**3, rel_tol=LIMIT["native_relative"])
    for depth in FORK["overlap_mm"]:
        for platform in ("native", "wasm"):
            shared = results[f"grazing-intersect-{depth}"][platform]
            for mode, total in (("cut", 10000*math.pi), ("union", 13600*math.pi)):
                removed = total - results[f"grazing-{mode}-{depth}"][platform]
                assert math.isclose(removed, shared, rel_tol=FORK["removal_relative"])
    return results


def main() -> None:
    """Require a clean runtime, zero browser requests and no renderer errors."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("native", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise ValueError("Assertions must be enabled")
    for module in ("OCP", "cadquery", "OCC", "opencad"):
        assert importlib.util.find_spec(module) is None, f"Run in a clean environment without {module}"
    args.out.mkdir(parents=True, exist_ok=True)
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        page = browser.new_page(offline=True, viewport={"width": 1540, "height": 960})
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("crash", lambda _: errors.append("Chromium crashed"))
        page.on("request", lambda r: errors.append(r.url) if r.url.startswith(("http", "ws")) else None)
        page.on("websocket", lambda ws: errors.append(ws.url))
        page.set_default_timeout(12000)
        cdp = page.context.new_cdp_session(page)
        cdp.send("Network.enable")
        offline = dict(offline=True, latency=0, downloadThroughput=0, uploadThroughput=0)
        cdp.send("Network.emulateNetworkConditions", offline)
        page.goto(args.html.resolve().as_uri())
        cdp.send("Network.overrideNetworkState", offline)
        try:
            data = run(page, args.out, args.native)
        finally:
            page.screenshot(path=args.out/"last.png")
        assert not errors, errors
        report = dict(chromium=browser.version, network_attempts=0, page_errors=0,
                      rejected_exact_edit_preserved_step=True, preview_step_identical=True,
                      three_axis_edit_undo_identical=True, limits=LIMIT, multiaxis=MULTI, clevis=FORK, cases=data)
        (args.out/"native-wasm.json").write_text(json.dumps(report, indent=2)+"\n")
        browser.close()


if __name__ == "__main__":
    main()
