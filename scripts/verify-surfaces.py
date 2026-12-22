"""Compare native sheet tests against the standalone offline Studio editor."""
from __future__ import annotations

import argparse
from importlib.util import find_spec
import json
import math
import os
from pathlib import Path
import re
from tempfile import TemporaryDirectory
from typing import Any

from playwright.sync_api import sync_playwright

FIXTURES = Path(__file__).resolve().parents[1] / "fixtures" / "surface177"
CASES = ("sleeve", "torus", "loft", "blade")
BUDGETS = (0.35, 0.09)


def measurements(log: Path) -> dict[tuple[str, float], tuple[int, float, int, int]]:
    """Read the native measurements from a successful uncaptured test run."""
    text = log.read_text()
    assert "test result: ok." in text
    rows = re.findall(r"sheet177 (\w+) ([\d.]+) (\d+) ([\d.e+-]+) (\d+) (\d+)", text)
    result = {(name, float(tol)): (int(n), float(err), int(boundary), int(seam))
              for name, tol, n, err, boundary, seam in rows}
    assert len(rows) == len(result) == len(CASES) * len(BUDGETS)
    return result


def exercise(html: Path, log: Path, native_step: Path) -> None:
    """Validate the Rust/Wasm reports and edit a periodic sheet in the browser."""
    expected = measurements(log)
    assert not any(find_spec(name) for name in ("formacad", "opencad", "OCP", "cadquery"))
    with TemporaryDirectory() as tmp, sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        page = browser.new_page(offline=True, viewport={"width": 1540, "height": 960})
        page.set_default_timeout(90000)
        errors: list[str] = []
        page.on("pageerror", lambda exc: errors.append(str(exc)))
        page.on("request", lambda r: errors.append(r.url) if r.url.startswith(("http", "ws")) else None)
        page.on("websocket", lambda ws: errors.append(ws.url))
        page.goto(html.resolve().as_uri())
        if not page.locator("#wb").count():
            page.click("#workbench")

        def status(rejected: bool = False) -> None:
            """Check whether the latest transaction was accepted."""
            assert bool(page.locator("#wb-status.bad").count()) == rejected, page.inner_text("#wb-status")

        def load(path: Path) -> None:
            """Open a saved design through Studio's file picker."""
            page.click("#wb-new")
            page.set_input_files("#wb-file", path)
            page.wait_for_selector("#wb-sheet-report, #wb-curve-evaluate, #wb-status.bad")
            status()

        def save(name: str) -> dict[str, Any]:
            """Download editable geometry and inspect the first sheet."""
            with page.expect_download() as event:
                page.click("#wb-save")
            path = Path(tmp) / name
            event.value.save_as(path)
            return json.loads(path.read_text())["nodes"][0]["feature"]["surface"]

        def apply(rejected: bool = False) -> None:
            """Submit the current inspector and check the result."""
            page.click("#wb-apply")
            status(rejected)

        def step(name: str) -> Path:
            """Export the current sheet with the real STEP download button."""
            with page.expect_download() as event:
                page.click("#wb-step")
            path = Path(tmp) / name
            event.value.save_as(path)
            return path

        def query(op: str, coordinates: list[Any]) -> Any:
            """Run a read-only query on the committed document from Studio."""
            if not page.is_visible("#wb-query-run"):
                page.click("#wb-query summary")
            revision = page.inner_text("#wb-rev")
            page.select_option("#wb-query select", op)
            if not op.startswith("curve-"):
                page.fill("#wb-query textarea", json.dumps(coordinates))
            page.click("#wb-query-run")
            result = page.get_attribute("#wb-query-result", "data-result")
            assert result and page.inner_text("#wb-rev") == revision, page.inner_text("#wb-query-result")
            return json.loads(result)

        results = []
        for name in CASES:
            load(FIXTURES / f"{name}.json")
            for tol in BUDGETS:
                if tol != BUDGETS[0]:
                    page.fill('[data-field="/feature/surface/tolerance_mm"]', str(tol))
                    apply()
                data = json.loads(page.get_attribute("#wb-sheet-report", "data-result") or "{}")
                n, err, boundary, seam = expected[name, tol]
                assert (data["triangles"], data["boundary_edges"], data["seam_edges"]) == (n, boundary, seam), data
                assert math.isclose(data["sampled_error_mm"], err, abs_tol=1e-9) and err <= tol
                results.append(dict(case=name, tolerance_mm=tol, triangles=n, boundary_edges=boundary,
                                    seam_edges=seam, sampled_error_mm=round(err, 9)))
            assert page.is_enabled("#wb-step") and page.is_disabled("#wb-simulate")
            exported = step(f"{name}.step")
            assert exported.read_bytes() == (native_step / exported.name).read_bytes(), name
            load(exported)
            assert step("reopened.step").read_bytes() == exported.read_bytes(), name

        # Perturb only the lifted 3D edge, leaving the surface and UV
        # controls intact. Rejection must preserve the previous document.
        text = exported.read_text()
        pole = re.search(r"B_SPLINE_CURVE\(\d+,\((#\d+),", text)
        assert pole
        corrupted, changes = re.subn(
            rf"(?m)^({pole[1]}=CARTESIAN_POINT\(''\,\()[^,]+", r"\g<1>999.0", text)
        assert changes == 1
        bad_file = Path(tmp) / "inconsistent.step"
        bad_file.write_text(corrupted)
        rev = page.inner_text("#wb-rev")
        page.set_input_files("#wb-file", bad_file)
        page.wait_for_selector("#wb-status.bad")
        assert page.inner_text("#wb-rev") == rev
        assert step("retained.step").read_bytes() == exported.read_bytes()
        center = query("evaluate", [.5, .5])
        assert math.dist(center["point"], [40, 0, 10]) < 1e-8
        target = [40-2/math.sqrt(26), 0, 10+10/math.sqrt(26)]
        projected = query("project", target)
        assert math.dist(projected["point"], [40, 0, 10]) < 1e-7
        assert abs(projected["distance_mm"] - 2) < 1e-9
        hits = query("intersect", [[40, -4.5, 6], [40, 0, 16], [40, 4.5, 6]])
        assert len(hits) == 2
        for hit, side in zip(hits, (-1, 1)):
            assert abs(hit["t"] - .5 - side/math.sqrt(18)) < 1e-8
        assert query("intersect", [[62, 0, -10], [62, 0, 40]]) == []
        tangent, = query("intersect", [[40, -3, 10], [40, 7, 10]])
        assert tangent["kind"] == "tangent" and abs(tangent["t"] - .3) < 1e-8
        assert query("intersect", [[40, -3, 10.000001], [40, 7, 10.000001]]) == []
        near = query("intersect", [[40, -3, 9.999999], [40, 7, 9.999999]])
        assert len(near) == 2 and all(x["kind"] == "crossing" for x in near)
        # Changing the rational control weight changes the opening, and an
        # invalid weight must not replace the committed shape.
        loop = page.locator('details[data-trim="1"]')
        loop.locator("summary").click()
        weight = '[data-field="/feature/surface/trims/0/handles/0/2"]'
        page.fill(weight, "0")
        apply(rejected=True)
        assert step("invalid.step").read_bytes() == exported.read_bytes()
        page.fill(weight, "0.8")
        apply()
        assert step("edited.step").read_bytes() != exported.read_bytes()
        page.click("#wb-undo")
        assert step("restored.step").read_bytes() == exported.read_bytes()
        loop.locator("summary").click()
        loop.get_by_text("Insert after", exact=True).first.click()
        apply()
        split = save("split.json")["trims"][0]
        assert len(split["handles"]) == len(split["points"]) == 5
        u, v = split["points"][1]
        assert abs(math.hypot((u-.75)/.1, (v-.5)/.2)-1) < 1e-10
        load(step("split.step"))
        assert save("reopened-split.json")["trims"][0] == split

        page.click("#wb-new")
        page.locator(".wb-ribbon").get_by_role("button", name="Surface", exact=True).click()
        apply()
        original = save("original.json")
        # Move the wrapped copy of vertex two. It must stay in the next period.
        canvas = page.locator("#wb-trim-map")
        canvas.scroll_into_view_if_needed()
        box = canvas.bounding_box()
        assert box
        y = box["y"] + 0.68 * box["height"]
        page.mouse.move(box["x"] + 0.08 * box["width"], y)
        page.mouse.down()
        page.mouse.move(box["x"] + 0.11 * box["width"], y, steps=5)
        page.mouse.up()
        apply()
        moved = save("moved.json")
        assert 1.09 < moved["trims"][0]["points"][1][0] < 1.13
        page.click("#wb-undo")
        assert save("undo.json") == original
        page.click("#wb-redo")
        assert save("redo.json") == moved
        load(Path(tmp) / "moved.json")
        assert save("reopened.json") == moved
        page.click("#wb-add-opening")
        apply()
        assert len(save("two.json")["trims"]) == 2
        loop = page.locator('details[data-trim="2"]')
        loop.locator("summary").click()
        loop.get_by_text("Insert after", exact=True).first.click()
        apply()
        assert len(save("five.json")["trims"][1]["points"]) == 5
        loop.locator("summary").click()
        loop.get_by_text("Delete loop", exact=True).click()
        apply()
        assert save("one.json") == moved
        page.click('details[data-trim="1"] summary')
        page.fill('[data-field="/feature/surface/trims/0/points/0/1"]', "-0.1")
        rev = page.inner_text("#wb-rev")
        apply(rejected=True)
        assert page.inner_text("#wb-rev") == rev and save("rollback.json") == moved
        foreign = (*CASES, "patch", "circle")
        for name in foreign:
            load(FIXTURES / "occt" / f"{name}.step")
            assert step("foreign.step").read_bytes() == (native_step / "occt" / f"{name}.step").read_bytes(), name

        def evaluate(t: float) -> list[float]:
            """Read the selected curve in its native parameter domain."""
            page.fill("#wb-curve-t", str(t))
            page.click("#wb-curve-evaluate")
            data = page.get_attribute("#wb-curve-result", "data-result")
            assert data, page.inner_text("#wb-curve-result")
            return json.loads(data)["point"]

        def create_curve(preset: str) -> None:
            """Commit a curve from the Studio ribbon."""
            page.locator(".wb-ribbon").get_by_role("button", name="Curve", exact=True).click()
            page.select_option("#wb-curve-preset", label=preset)
            apply()

        rev = page.inner_text("#wb-rev")
        unbound = (FIXTURES / "occt" / "circle.step").read_text().replace(
            "#15 = GEOMETRIC_CURVE_SET", "#999 = GEOMETRIC_CURVE_SET('',(#16));\n#15 = GEOMETRIC_CURVE_SET")
        bad_file.write_text(unbound)
        page.set_input_files("#wb-file", bad_file)
        page.wait_for_selector("#wb-status.bad")
        assert page.inner_text("#wb-rev") == rev
        mid = evaluate(3)
        assert math.dist(mid, [math.sqrt(50), math.sqrt(50), 0]) < 1e-8
        page.click("#wb-curve-insert")
        status()
        assert math.dist(mid, evaluate(3)) < 1e-8
        load(step("refined.step"))
        assert math.dist(mid, evaluate(3)) < 1e-8
        page.fill('[data-field="/feature/curve/controls/0/2"]', "4")
        apply()
        assert evaluate(2)[2] == 4
        page.click("#wb-undo")
        assert evaluate(2)[2] == 0
        page.click("#wb-new")
        create_curve("Periodic ring")
        seam = evaluate(0)
        assert math.dist(seam, evaluate(8)) < 1e-8
        evaluate(.5)
        page.click("#wb-curve-insert")
        status()
        load(step("ring.step"))
        assert math.dist(seam, evaluate(8)) < 1e-8
        load(FIXTURES / "blade.json")
        create_curve("Blade section")
        assert page.is_disabled("#wb-step") and page.is_disabled("#wb-simulate")
        page.click('#wb-tree [data-id="1"]')
        parts = query("curve-2", [])
        assert len(parts) == 2 and all(p["kind"] == "coincident" for p in parts)
        for part, interval in zip(parts, ([2, 3.3], [3.7, 4])):
            assert math.dist(part["range"], interval) < 1e-8
        version = browser.version
        browser.close()
        assert not errors, errors
        print(json.dumps(dict(chromium=version, network_attempts=0, page_errors=0,
                              wrapped_drag=True, undo_redo=True, reopen=True, rollback=True,
                              insert_vertex=True, add_delete_loop=True, curved_split=True,
                              invalid_arc_rollback=True, corrupt_step_rollback=True, step_roundtrip=list(CASES),
                              native_step_bytes_match=True, projected_distance_mm=projected["distance_mm"],
                              intersection_parameters=[hit["t"] for hit in hits], through_hole_hits=0,
                              occt_imports=foreign, circle_midpoint=mid, periodic_curve_refined=True,
                              tangent=tangent["t"], nearby_crossings=[x["t"] for x in near],
                              coincident_ranges=[p["range"] for p in parts], native_wasm=results), indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("native_log", type=Path)
    parser.add_argument("native_step", type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise ValueError("Enable assertions")
    exercise(args.html, args.native_log, args.native_step)
