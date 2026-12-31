"""Paired offline fleet benchmark. See evidence/render372/capacity.md."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from playwright.sync_api import Page, sync_playwright

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
STUDIO = ROOT / "bindings/studio"
AEGIS = "2484cfe6d5f93f67b0e3008d55b84f26e131d354d64e5d012ec1949e92555ad6"
SIZES = (16, 32, 64, 128, 256)


def instrument(source: Path, n: int, small: bool) -> str:
    """Expand only staging and allocation limits, expose the original tick and render."""
    raw = source.read_bytes()
    if hashlib.sha256(raw).hexdigest() != AEGIS:
        raise ValueError("Expected unmodified Aegis 17")
    html = raw.decode()
    changes = {
        "var fleetLimit15=16;": f"var fleetLimit15={n};",
        "function startPos(d){": "function startPos(d){if(d.i>=16)return stage372(d.i,0);",
        "function qd(i){": "function qd(i){if(i.i>=16)return stage372(i.i,Rn);",
        "function flightTick(d,dt){": "function flightTick(d,dt){flying372++;",
        "const bodies=Zs[f.i];": "broad372++;const bodies=Zs[f.i];",
        "const {pos,index,base,n,buf}=prepare(o);":
            "const {pos,index,base,n,buf}=prepare(o);calls372++;triangles372+=index.length/3;if(owners372.has(o))seen372.add(owners372.get(o));",
        "bindMeter16();of();": (HERE / "aegis.js").read_text() + "\nbindMeter16();of();",
        "}}requestAnimationFrame(af);})();": "}}})();",
    }
    if small:
        changes['<compiler angle="radian"/><worldbody>\'+Ny'] = (
            '<compiler angle="radian"/><size memory="256K"/><worldbody>\'+Ny')
    for old, new in changes.items():
        if html.count(old) != 1:
            raise ValueError(old)
        html = html.replace(old, new)
    return html


def launch(page: Page, folder: Path, source: Path, n: int, small: bool) -> dict[str, Any]:
    """Boot a new file origin, with no network or previous allocation history."""
    path = folder / "fleet.html"
    path.write_text(instrument(source,n,small))
    page.goto(path.as_uri())
    page.wait_for_function("document.body.classList.contains('live') && window.driver")
    return page.evaluate("n=>driver.setup(n)",n)


def rss(page: Page) -> int | None:
    """Read the sole renderer process high-water mark on Linux."""
    session = page.context.browser.new_browser_cdp_session()
    processes = session.send("SystemInfo.getProcessInfo")["processInfo"]
    session.detach()
    pids = [p["id"] for p in processes if p["type"] == "renderer"]
    if len(pids) == 1:
        path = Path(f"/proc/{pids[0]}/status")
        if path.exists():
            for line in path.read_text().splitlines():
                if line.startswith("VmHWM:"):
                    return int(line.split()[1])*1024
    return None


def measure(args: argparse.Namespace, full: bool) -> None:
    """Keep each population in a fresh process to isolate address-space limits."""
    with sync_playwright() as pw, TemporaryDirectory() as tmp:
        for n, small in [(k,False) for k in args.sizes]+[(k,True) for k in args.sizes if k==256]:
            key = f"{n}-{'small' if small else 'default'}"
            flags = ["--enable-precise-memory-info","--disable-features=SpareRendererForSitePerProcess"]
            flags += ["--disable-webgl"] if full else ["--enable-unsafe-swiftshader","--use-angle=swiftshader"]
            browser = pw.chromium.launch(executable_path=args.browser,args=flags)
            page = browser.new_page(offline=True,viewport={"width":1280,"height":720})
            errors: list[str] = []
            page.on("pageerror",lambda error: errors.append(str(error)))
            setup = launch(page,Path(tmp),args.aegis,n,small)
            result = dict(key=key,chromium=browser.version,setup=setup,runs=[])
            if "error" in setup:
                assert n==256 and not small and "allocate memory" in setup["error"]
            else:
                assert setup["arena"] == (262144 if small else 13631488)
                if full:
                    assert page.evaluate("driver.size()")==[1126,634,True]
                    for rep in range(args.repeats):
                        if rep:
                            page.evaluate("n=>driver.setup(n)",n)
                        row = timed(page,args,True)
                        result["runs"].append(row)
                        print(key,rep,len(row["rows"]),row["rss"],flush=True)
                else:
                    paired(page,args,result,n)
            assert not errors,errors
            path=args.out/(("full-" if full else "pair-")+key+".json")
            path.write_text(json.dumps(result,separators=(",",":"),allow_nan=False)+"\n")
            browser.close()


def timed(page: Page, args: argparse.Namespace, full: bool) -> dict[str, Any]:
    """Collect one measured interval after the warmup."""
    row=page.evaluate((HERE/"clock.js").read_text(),dict(full=full,duration=args.duration))
    row["rss"]=rss(page)
    return row


def options() -> argparse.Namespace:
    """Parse the independent full application and paired viewer modes."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode",choices=["full","pair"])
    parser.add_argument("--aegis",type=Path,required=True)
    parser.add_argument("--browser",default=os.environ.get("CHROMIUM"))
    parser.add_argument("--base",default="c8cd84b7b6959d43186bb0dc5a4f8cb585c265ce")
    parser.add_argument("--duration",type=int,default=5000)
    parser.add_argument("--repeats",type=int,default=3)
    parser.add_argument("--sizes",type=int,nargs="+",default=SIZES,choices=SIZES)
    parser.add_argument("--out",type=Path,default=ROOT/"target/fleet")
    args = parser.parse_args()
    args.out.mkdir(parents=True,exist_ok=True)
    return args


def bundle(base: str) -> tuple[str, str]:
    """Bundle the real live viewer, exposing its camera to the pick probe only."""
    file = "bindings/studio/live-viewer.js"
    source = (subprocess.check_output(["git","show",f"{base}:{file}"],cwd=ROOT)
              if base else (ROOT/file).read_bytes())
    digest=hashlib.sha256(source).hexdigest()
    text=source.decode().split("globalThis.launchLiveWorld")[0]
    text=text.replace("import { openWorkerRuntime } from '../browser/index.js';","")
    text="let cameraForTest;\n"+text.replace("camera.up.set","cameraForTest=camera; camera.up.set")
    result=subprocess.run(["node_modules/.bin/esbuild","--bundle","--format=iife","--minify"],
        cwd=STUDIO,input=text+(HERE/"fleet.js").read_text(),text=True,capture_output=True,check=True)
    return result.stdout, digest


def mount(page: Page, code: str, n: int) -> str:
    """Use a clean, visible frame so the original UI cannot alter the fitted canvas."""
    return page.evaluate("""([source,n])=>{
        const host=document.createElement('iframe');
        host.style.cssText='position:fixed;inset:0;width:800px;height:600px;z-index:99999;border:0';
        document.body.append(host);
        const w=host.contentWindow;
        w.document.body.style.margin='0';
        w.document.body.innerHTML='<canvas id="scene" style="width:800px;height:600px"></canvas>'+
          '<div hidden id="inspector"></div><button id="inspect"></button><button id="full"></button>';
        w.driver=window.driver;
        w.eval(source);
        const gpu=w.installFleet(n);
        window.fleetDraw=w.fleetDraw;
        window.checkFrame=w.checkFrame;
        return gpu;
    }""",[code,n])


def paired(page: Page, args: argparse.Namespace, result: dict[str, Any], n: int) -> None:
    """Measure A/B then B/A on fresh documents and compare fixed ticks separately."""
    import base64
    from io import BytesIO

    import numpy as np
    from PIL import Image

    cache={name:bundle(ref) for name,ref in [("before",args.base),("after","")]}
    key=result["key"]
    result["sources"]={k:v[1] for k,v in cache.items()}
    for i, version in enumerate(("before","after","after","before")):
        if i:
            page.reload()
            page.wait_for_function("document.body.classList.contains('live') && window.driver")
            setup = page.evaluate("n=>driver.setup(n)", n)
            assert setup == result["setup"]
        result["renderer"]=mount(page,cache[version][0],n)
        run=timed(page,args,False)
        run["version"]=version
        setup = page.evaluate("n=>driver.setup(n)", n)
        assert setup == result["setup"]
        trace=page.evaluate((HERE/"trace.js").read_text())
        frames=trace.pop("frames")
        images=trace.pop("images")
        assert trace["counts"][1][4]==5*n*(n-1)
        assert trace["counts"][90][1]==6 and trace["counts"][90][-1]==n*90
        if not i:
            result["trace"]=trace
            (args.out/f"poses-{n}.json").write_text(json.dumps(frames,separators=(",",":")))
        assert result["trace"]==trace, "Solver poses, work or decisions diverged"
        run["checks"]=[]
        for j,image in enumerate(images):
            png=base64.b64decode(image.pop("png"))
            path=args.out/f"{key}-{j*15}.png"
            if not i:
                path.write_bytes(png)
            elif i==1:
                path.with_suffix(".after.png").write_bytes(png)
            a=np.array(Image.open(path),dtype=np.int16)
            b=np.array(Image.open(BytesIO(png)),dtype=np.int16)
            diff=np.abs(a-b)
            image.update(pixels=int(np.any(diff,axis=2).sum()),maxDelta=int(diff.max()))
            assert np.any(a!=a[0,0]) and np.any(b!=b[0,0])
            if i:
                assert image.get("hit")==result["runs"][0]["checks"][j].get("hit")
            run["checks"].append(image)
        result["runs"].append(run)
        print(key,i,version,len(run["rows"]),run["checks"][-1],flush=True)


if __name__=="__main__":
    arguments=options()
    measure(arguments,arguments.mode=="full")
