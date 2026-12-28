"""Exercise knot insertion offline and independently measure exported surfaces."""
from __future__ import annotations

import argparse
from importlib.util import find_spec
import json
import math
import os
from pathlib import Path
from typing import Any

SAMPLES = 32
TOLERANCE = 1e-8


def exercise(html: Path, out: Path) -> None:
    """Use the actual Studio controls in a clean browser with no CAD packages."""
    from playwright.sync_api import sync_playwright

    assert not any(find_spec(name) for name in ("formacad", "opencad", "OCP", "cadquery"))
    out.mkdir(exist_ok=True, parents=True)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        page = browser.new_page(offline=True, viewport={"width": 1540, "height": 960})
        page.set_default_timeout(180000)
        errors: list[str] = []
        page.on("pageerror", lambda exc: errors.append(str(exc)))
        page.on("request", lambda r: errors.append(r.url) if r.url.startswith(("http", "ws")) else None)
        page.on("websocket", lambda ws: errors.append(ws.url))
        page.goto(html.resolve().as_uri())
        if not page.locator("#wb").count():
            page.click("#workbench")
        page.click("#wb-new")
        page.locator(".wb-ribbon").get_by_role("button", name="NURBS", exact=True).click()
        page.click("#wb-apply")

        def download(name: str) -> Path:
            """Save one file from the active design."""
            path = out/name
            with page.expect_download() as event:
                page.click("#wb-step" if name.endswith(".step") else "#wb-save")
            event.value.save_as(path)
            return path

        def insert(axis: str, value: str, reject: bool = False) -> None:
            """Check a committed refinement or an expected validation error."""
            if not page.locator("#wb-knot").is_visible():
                page.click("#wb-refine summary")
            page.fill("#wb-knot", value)
            page.click("#wb-insert-"+axis)
            assert bool(page.locator("#wb-status.bad").count()) == reject, page.inner_text("#wb-status")

        initial = download("original.step")
        insert("u", "0.375")
        first = download("first.step")
        insert("v", "0.625")
        refined = download("refined.step")
        assert initial.read_bytes() != first.read_bytes() != refined.read_bytes()
        patch = json.loads(download("design.json").read_text())["nodes"][0]["feature"]["patch"]
        assert len(patch["net"]) == len(patch["net"][0]) == 5
        assert patch["u"]["knots"][4] == 0.375 and patch["v"]["knots"][4] == 0.625
        insert("u", "1", reject=True)
        assert download("rollback.step").read_bytes() == refined.read_bytes()
        page.click("#wb-undo")
        assert download("undo.step").read_bytes() == first.read_bytes()
        page.click("#wb-redo")
        assert download("redo.step").read_bytes() == refined.read_bytes()
        page.click("#wb-new")
        page.set_input_files("#wb-file", refined)
        page.wait_for_selector("#wb-refine, #wb-status.bad")
        assert not page.locator("#wb-status.bad").count(), page.inner_text("#wb-status")
        download("reopened.step")
        page.fill('[data-field="/feature/patch/net/1/1/2"]', "28")
        insert("v", "0.2", reject=True)
        page.click("#wb-apply")
        assert download("edited.step").read_bytes() != (out/"reopened.step").read_bytes()
        # Rebuild a dependent fitted Boolean from the editable source patch.
        page.click("#wb-spline-pair")
        before = json.loads(page.get_attribute("#wb-boolean", "data-result") or "{}")
        page.click('#wb-tree [data-id="1"]')
        insert("u", "0.375")
        page.click('#wb-tree [data-id="3"]')
        after = json.loads(page.get_attribute("#wb-boolean", "data-result") or "{}")
        assert before["quality"] == after["quality"] == "fitted"
        assert before["surfaces"] == after["surfaces"] == [1, 2]
        assert before["trim_loops"] == after["trim_loops"]
        assert math.isclose(before["volume_mm3"], after["volume_mm3"], rel_tol=1e-8)
        version = browser.version
        browser.close()
        assert not errors, errors
        print(json.dumps(dict(chromium=version, network_attempts=0, page_errors=0,
                              undo_redo=True, rollback=True, pending_edit_preserved=True,
                              original_union_mm3=before["volume_mm3"],
                              refined_union_mm3=after["volume_mm3"])))


def sample(path: Path) -> list[tuple[Any, Any]]:
    """Use OCCT to evaluate the sole rational face and its differential frame."""
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.GeomAbs import GeomAbs_BSplineSurface
    from OCP.gp import gp_Pnt, gp_Vec
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.STEPControl import STEPControl_Reader
    from OCP.TopAbs import TopAbs_FACE
    from OCP.TopExp import TopExp_Explorer
    from OCP.TopoDS import TopoDS

    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone and reader.TransferRoots() == 1
    shape = reader.OneShape()
    assert BRepCheck_Analyzer(shape).IsValid()
    faces = TopExp_Explorer(shape, TopAbs_FACE)
    result = []
    while faces.More():
        surface = BRepAdaptor_Surface(TopoDS.Face_s(faces.Current()))
        if surface.GetType() == GeomAbs_BSplineSurface:
            assert not result
            for i in range(SAMPLES+1):
                for j in range(SAMPLES+1):
                    point, du, dv = gp_Pnt(), gp_Vec(), gp_Vec()
                    surface.D1(i/SAMPLES, j/SAMPLES, point, du, dv)
                    result.append((point, du.Crossed(dv).Normalized()))
        faces.Next()
    assert len(result) == (SAMPLES+1)**2
    return result


def audit(out: Path) -> None:
    """Require all pre-edit surfaces to agree and the height edit to change the shape."""
    reference = sample(out/"original.step")
    for name in ("first", "refined", "reopened", "edited"):
        pairs = list(zip(reference, sample(out/(name+".step")), strict=True))
        position = max(a.Distance(b) for (a, _), (b, _) in pairs)
        normal = max(a.Subtracted(b).Magnitude() for (_, a), (_, b) in pairs)
        assert math.isfinite(position) and math.isfinite(normal)
        if name == "edited":
            assert position > 0.01
        else:
            assert max(position, normal) <= TOLERANCE
        print(json.dumps(dict(stage=name, samples=len(pairs), max_position_mm=position,
                              max_unit_normal_difference=normal)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--html", type=Path, help="Exercise the browser. Omit for the separate STEP audit.")
    args = parser.parse_args()
    if not __debug__:
        raise ValueError("Enable assertions")
    if args.html:
        exercise(args.html, args.out)
    else:
        audit(args.out)
