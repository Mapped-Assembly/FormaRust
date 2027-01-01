"""Exercise native and Studio live HTML downloads against one moving hinge."""

from __future__ import annotations

import hashlib
import json
import math
import os
import subprocess
import sys
from pathlib import Path
from xml.etree import ElementTree as ET

from html_rejections import pin
from instance_motion import ROOT, SERVICE, Json, fixture, write_package
from live_checkpoint import cursor, native, open_archive, save
from playwright.sync_api import Browser, Page, sync_playwright
from studio_sessions import inspect_worker


def cell(kind: str) -> Json:
    """Change only the massless display shape on a physically identical pair of axes."""
    package = fixture("hinge", ("pivot-a", "pivot-b"), 0)
    xml = ET.fromstring(package["model.xml"])
    asset = ET.SubElement(xml, "asset")
    ET.SubElement(
        asset,
        "mesh",
        name="wedge",
        vertex=(
            "-.06 -.03 -.02  .06 -.03 -.02  .06 .03 -.02  -.06 .03 -.02 "
            "-.06 -.03 .02   .06 -.03 -.008  .06 .03 -.008  -.06 .03 .02"
        ),
    )
    ET.SubElement(asset, "material", name="amber", rgba=".98 .32 .035 1")
    if kind == "texture":
        ET.SubElement(asset, "texture", name="paint", type="2d", builtin="checker", width="8", height="8")
        asset.find("material").set("texture", "paint")
    bodies = xml.findall("worldbody/body")
    for body, instance, x in zip(bodies, package["observation.json"]["scene"]["instances"], (-0.14, 0.14)):
        body.set("pos", f"{x} 0 0")
        instance["transform"]["translation_m"][0] = x
        body.find("geom").set("rgba", ".09 .34 .43 1")
        ET.SubElement(
            body,
            "geom",
            type="cylinder",
            size=".024 .006",
            pos="-.048 0 .026",
            contype="0",
            conaffinity="0",
            mass="0",
            rgba=".5 .73 .74 1",
        )
    shape = {"type": "mesh", "mesh": "wedge"} if kind != "box" else {"type": "box", "size": ".06 .03 .02"}
    ET.SubElement(
        bodies[0],
        "geom",
        name="display",
        group="2",
        pos=".041 .008 .04",
        euler="0 0 17",
        material="amber",
        mass="0",
        contype="0",
        conaffinity="0",
        **shape,
    )
    package["model.xml"] = ET.tostring(xml, encoding="unicode")
    pin(package)
    return package


# Read the submitted color pass from the default framebuffer.
# The display is the only unbatched 12-triangle shape in either fixture.
PROBE = """
const draw=WebGL2RenderingContext.prototype.drawElements;
WebGL2RenderingContext.prototype.drawElements=function(...args){
  if(args[1]===36 && this.getParameter(this.FRAMEBUFFER_BINDING)===null) {
    const program=this.getParameter(this.CURRENT_PROGRAM);
    const attr=this.getAttribLocation(program,'position');
    const buffer=this.getVertexAttrib(attr,this.VERTEX_ATTRIB_ARRAY_BUFFER_BINDING);
    const old=this.getParameter(this.ARRAY_BUFFER_BINDING);
    this.bindBuffer(this.ARRAY_BUFFER,buffer);
    const points=new Float32Array(this.getBufferParameter(this.ARRAY_BUFFER,this.BUFFER_SIZE)/4);
    this.getBufferSubData(this.ARRAY_BUFFER,0,points);
    this.bindBuffer(this.ARRAY_BUFFER,old);
    const matrix=this.getUniform(program,this.getUniformLocation(program,'modelMatrix'));
    window.display={matrix:Array.from(matrix),points:Array.from(points)};
  }
  return draw.apply(this,args);
};
const post=Worker.prototype.postMessage;
Worker.prototype.postMessage=function(msg,...args){
  if(msg?.command==='load')this.addEventListener('message',({data})=>{
    if(data.model)window.sceneModel=data.model;
    if(data.frame)window.bodyFrame=data.frame;
  });
  return post.call(this,msg,...args);
};
"""


def geometry(page: Page, kind: str, backend: str) -> Json:
    """Check the actual color pass against authored positions and the live body pose."""
    page.wait_for_function(
        "backend=>document.querySelector('#scene').dataset.renderer===backend", arg=backend
    )
    if backend == "software":
        count = page.eval_on_selector(
            "#scene",
            """canvas=>{
          const pixels=canvas.getContext('2d').getImageData(0,0,canvas.width,canvas.height).data;
          let count=0;
          for(let i=0;i<pixels.length;i+=4)if(pixels[i]>120 && pixels[i]>2*pixels[i+1])count++;
          return count;
        }""",
        )
        assert count > 100, count
        return {"amber_pixels": count}
    page.wait_for_function("window.display && window.bodyFrame")
    draw, body = page.evaluate("[display,bodyFrame.bodies.find(b=>b.index===1)]")
    matrix, points = draw["matrix"], draw["points"]
    assert len(points) == (24 if kind == "mesh" else 72)
    actual = []
    for j in range(0, len(points), 3):
        actual.append(
            [matrix[12 + i] + sum(matrix[4 * k + i] * points[j + k] for k in range(3)) for i in range(3)]
        )
    # Independent of MuJoCo's principal-axis recentering and compiled geom quaternion.
    angle = math.radians(17)
    errors = []
    for x in (-60, 60):
        for y in (-30, 30):
            for z in (-20, -8 if kind == "mesh" and x > 0 else 20):
                local = [
                    41 + x * math.cos(angle) - y * math.sin(angle),
                    8 + x * math.sin(angle) + y * math.cos(angle),
                    40 + z,
                ]
                world = [
                    body["position_mm"][i] + sum(body["rotation"][3 * i + k] * local[k] for k in range(3))
                    for i in range(3)
                ]
                errors.append(min(math.dist(world, p) for p in actual))
    assert max(errors) < 0.001, errors
    return {"corners": len(errors), "max_error_mm": max(errors)}


def studio_export(browser: Browser, studio: Path, archive: Path, reason: str) -> None:
    """Use the real panel and verify that export never changes a paused workcell."""
    page = browser.new_page(offline=True)
    inspect_worker(page)
    page.goto(studio.as_uri())
    page.click("#agentPanel summary")
    open_archive(page, archive)
    before = page.evaluate("snapshot")
    first = archive.with_suffix(".before.zip")
    save(page, first)
    if reason:
        downloads = []
        page.on("download", lambda dl: downloads.append(dl.suggested_filename))
        page.click("#liveHtml")
        page.wait_for_function(
            "msg=>document.querySelector('#agentStatus').textContent.includes(msg)", arg=reason
        )
        assert not downloads and page.is_enabled("#liveSave")
    else:
        with page.expect_download() as download:
            page.click("#liveHtml")
        download.value.save_as(archive.with_suffix(".wasm.html"))
    assert page.evaluate("snapshot") == before
    last = archive.with_suffix(".after.zip")
    save(page, last)
    assert first.read_bytes() == last.read_bytes() == archive.read_bytes()
    assert page.evaluate("loads===1")
    page.close()


def launch(browser: Browser, html: Path, backend: str, final: Path) -> Json:
    """Open the untouched download offline, step once, resume and compare exact ZIPs."""
    page = browser.new_page(offline=True, viewport={"width": 1280, "height": 800})
    errors: list[str] = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.on("request", lambda req: errors.append(req.url) if req.url.startswith("http") else None)
    inspect_worker(page)
    page.add_init_script(PROBE)
    page.goto(html.as_uri())
    page.wait_for_function("['Paused','Unavailable'].includes(document.querySelector('#status').textContent)")
    assert page.inner_text("#status") == "Paused", page.inner_text("#notice")
    kind = html.name.split(".")[0]
    assert page.evaluate("snapshot.frozen && snapshot.tick===25 && snapshot.requests[0].status==='accepted'")
    types = page.evaluate("sceneModel.geoms.map(g=>g.type)")
    assert types == [6, 5, 7 if kind == "mesh" else 6, 6, 5]
    initial = geometry(page, kind, backend)
    with page.expect_download() as saved:
        page.click("#save")
    assert saved.value.path().read_bytes() == html.with_name(kind + ".zip").read_bytes()
    page.click("#step")
    page.wait_for_function("snapshot.frozen && snapshot.tick===26")
    page.click("#resume")
    page.wait_for_function("snapshot.status==='waiting_for_action'")
    page.wait_for_function("document.querySelector('#status').textContent==='Stopped'")
    assert page.evaluate("snapshot.requests[0].status==='completed' && loads===1")
    terminal = geometry(page, kind, backend)
    with page.expect_download() as saved:
        page.click("#save")
    assert saved.value.path().read_bytes() == final.read_bytes()
    assert not errors, errors
    page.close()
    return {"types": types, "initial": initial, "terminal": terminal, "native_final_bytes_equal": True}


def export_pair(browser: Browser, studio: Path, work: Path, kind: str) -> Json:
    """Offer a single frozen capture to both exporters and check publication."""
    kit = ROOT / "target/live-kit"
    archive = work / f"{kind}.zip"
    final = work / f"{kind}.final.zip"
    html = work / f"{kind}.native.html"
    write_package(work / kind, cell(kind))
    native("move", work / kind, "pivot-a", 72, 25, archive)
    run = cursor(archive)
    assert run["profile"] == "interactive-position/1" and run["tick"] == 25
    assert run["moves"][-1]["status"] == "accepted" and run["remaining"] == []
    initial = archive.read_bytes()
    result = subprocess.run(
        [SERVICE, "live", "html", archive, kit, html], capture_output=True, text=True, timeout=45, check=False
    )
    assert archive.read_bytes() == initial
    reason = (
        "model.geom[2].material: textures are unsupported. Use a solid RGBA color."
        if kind == "texture"
        else ""
    )
    studio_export(browser, studio, archive, reason)
    if reason:
        assert result.returncode and reason in result.stderr and not html.exists()
        return {"rejected_by_both": reason, "checkpoint_unchanged": True}
    assert not result.returncode, result.stderr
    assert html.read_bytes() == archive.with_suffix(".wasm.html").read_bytes()
    assert html.stat().st_size < 10_000_000
    native("resume", archive, 2000, final)
    end = cursor(final)
    assert end["moves"][-1]["status"] == "completed"
    return {
        "bytes": html.stat().st_size,
        "sha256": hashlib.sha256(html.read_bytes()).hexdigest(),
        "native_wasm_equal": True,
        "checkpoint_unchanged": True,
        "start_tick": run["tick"],
        "final_tick": end["tick"],
        "move": end["moves"][-1],
    }


def verify(studio: Path, work: Path) -> Json:
    """Generate matched inputs, compare HTML and exercise the texture rejection."""
    report: Json = {}
    with sync_playwright() as pw:
        for backend, flag in (("webgl2", "--enable-unsafe-swiftshader"), ("software", "--disable-webgl")):
            browser = pw.chromium.launch(executable_path=os.getenv("CHROME_PATH"), args=[flag])
            for kind in ("box", "mesh", "texture"):
                if backend == "webgl2":
                    report[kind] = export_pair(browser, studio, work, kind)
                if kind != "texture":
                    # The files are byte-identical. Run one copy on each renderer.
                    host = "native" if backend == "webgl2" else "wasm"
                    source = work / f"{kind}.{host}.html"
                    report[kind][backend] = launch(browser, source, backend, work / f"{kind}.final.zip")
            browser.close()
        report["chromium"] = browser.version
    for suffix in (".zip", ".final.zip"):
        a, b = (cursor(work / (name + suffix)) for name in ("box", "mesh"))
        for key in ("integration", "controls", "moves", "tick", "revision"):
            assert a[key] == b[key], key
    return report


if __name__ == "__main__":
    output = Path(sys.argv[2]).resolve()
    results = verify(Path(sys.argv[1]).resolve(), output)
    (output / "report.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(results, indent=2))
