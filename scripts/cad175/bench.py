"""Benchmark two production kernels through isolated Linux and offline Chromium hosts."""
from __future__ import annotations

import base64
import gzip
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import platform
from statistics import median
import struct
import subprocess
import sys
from time import perf_counter

from playwright.sync_api import Browser, CDPSession, Page, sync_playwright
from cases import LIMITS, ROOT, Record, cases

OUT = ROOT / "target/cad175"
NATIVE = ROOT / "target/release/examples/cad175_native"
ENGINE = ROOT / "bindings/browser/node_modules/@mujoco/mujoco"
HTML = OUT / "p4.html"


def package() -> Record:
    """Embed both engines and their bindings so no local server participates."""
    parts = {"glue": OUT/"pkg/cad175_browser.js", "rust": OUT/"pkg/cad175_browser_bg.wasm",
             "engine": ENGINE/"mujoco.js", "physics": ENGINE/"mujoco.wasm"}
    encoded = {key: base64.b64encode(gzip.compress(path.read_bytes(), mtime=0)).decode() for key, path in parts.items()}
    source = Path(__file__).with_name("browser.js").read_text()
    HTML.write_text('<!doctype html><meta charset="utf-8"><title>CAD parity</title>'
                    '<script type="module">const payload=' + json.dumps(encoded) + ';\n' + source + '</script>')
    files = {**parts, "offline_html": HTML, "native": NATIVE,
             "shared_engine": Path(os.environ["MUJOCO_DYNAMIC_LINK_DIR"])/"libmujoco.so.4.1.0"}
    return {key: path.stat().st_size for key, path in files.items()}


def renderer_peak(browser: Browser) -> int:
    """Read Linux renderer high-water RSS from the single-page browser."""
    session = browser.new_browser_cdp_session()
    processes = session.send("SystemInfo.getProcessInfo")["processInfo"]
    session.detach()
    peaks = []
    for proc in processes:
        if proc["type"] == "renderer":
            path = Path(f"/proc/{proc['id']}/status")
            if path.exists():
                peaks.extend(int(line.split()[1]) for line in path.read_text().splitlines()
                             if line.startswith("VmHWM:"))
    return max(peaks)


OFFLINE = dict(offline=True, latency=0, downloadThroughput=0, uploadThroughput=0)


def load(page: Page, network: CDPSession, *, reload: bool = False) -> None:
    """Require a cold module initialization on a disconnected file origin."""
    if reload:
        page.reload()
    else:
        page.goto(HTML.as_uri())
    # Chromium tracks navigator connectivity separately from transport emulation.
    network.send("Network.overrideNetworkState", OFFLINE)
    page.wait_for_function("typeof window.bench === 'function'", timeout=15000)
    if page.evaluate("navigator.onLine"):
        raise ValueError("Browser online")


def offline(browser: Browser, name: str, suite: dict[str, Record]) -> Record:
    """Exercise live WASM, with a page reload between publication and retrieval."""
    errors: list[str] = []
    page = browser.new_page(offline=True)
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.on("request", lambda r: errors.append(r.url[:200]) if r.url.startswith(("http:", "https:")) else None)
    page.on("websocket", lambda ws: errors.append(ws.url))
    page.context.route("https://**", lambda route: route.abort())
    page.context.route("http://**", lambda route: route.abort())
    network = page.context.new_cdp_session(page)
    network.send("Network.enable")
    network.send("Network.emulateNetworkConditions", OFFLINE)
    try:
        load(page, network)
        if name == "plate_publication":
            specs = [dict(suite[k]["spec"], material="aluminum") for k in ("plate_v0", "plate_v1", "engraving")]
            result = page.evaluate("specs => window.publish(specs)", specs)
            peak = renderer_peak(browser)
            load(page, network, reload=True)
            result["read_ms"] = page.evaluate("pins => window.reopen(pins)", result["pins"])
            result["peak_kib"] = max(peak, renderer_peak(browser))
        else:
            result = page.evaluate("s => window.bench(s)", json.dumps(suite[name]))
            result["peak_kib"] = renderer_peak(browser)
    finally:
        if errors:
            raise RuntimeError(errors)
    result["network_attempts"] = 0
    return result


def native(name: str, case: Record) -> Record:
    """Use the actual P0 service acceptance test for its filesystem transaction."""
    if name == "plate_publication":
        start = perf_counter()
        command = [sys.executable, str(Path(__file__).with_name("publication.py"))]
        result = subprocess.run(command, text=True, capture_output=True, timeout=180)
        if result.returncode:
            raise ValueError(result.stderr)
        return {"suite_ms": (perf_counter()-start)*1000, **json.loads(result.stdout)}
    run = subprocess.run([NATIVE], input=json.dumps(case), text=True, capture_output=True, timeout=90)
    if run.returncode:
        raise ValueError(run.stderr)
    return json.loads(run.stdout)


def metrics(name: str, host: str, result: Record) -> Record:
    """Keep raw samples, hash exports and integrate signed STL tetrahedra."""
    if "times" not in result:
        return result
    result["median_ms"] = [median(t[i] for t in result["times"][1:]) for i in range(2)]
    if "error" in result:
        return result
    step = result.pop("step").encode()
    (OUT / f"{host}-{name}.step").write_bytes(step)
    stl = bytes(result.pop("stl"))
    if stl:
        if len(stl) != 84 + struct.unpack_from("<I", stl, 80)[0]*50:
            raise ValueError("STL length mismatch")
        volume = 0.
        for tri in struct.iter_unpack("<12fH", stl[84:]):
            a,b,c,d,e,f,g,h,i = tri[3:12]
            volume += (a*(e*i-f*h) + b*(f*g-d*i) + c*(d*h-e*g))/6
        result["stl_volume"] = volume
    result["hashes"] = {key: sha256(data).hexdigest() for key, data in
                        [("step",step), ("tree",result.pop("tree").encode()), ("stl",stl)] if data}
    del result["xml"]
    return result


def delta(a: Record, b: Record) -> list[float]:
    """Maximum absolute differences across both corners and all trajectory samples."""
    def distance(key: str, axis: int) -> float:
        """Reject ragged or missing state samples."""
        return max(abs(x[axis]-y[axis]) for x,y in zip(a[key], b[key], strict=True))
    return [abs(a["volume"]-b["volume"]), max(distance("bounds", i) for i in range(3)),
            distance("motion", 0), distance("motion", 1)]


def check(name: str, case: Record, row: Record) -> None:
    """Gate both hosts against fixed references, then compare them directly."""
    if name == "plate_publication":
        if row["native"]["tests"] != 2 or len(set(row["wasm"]["pins"])) != 2:
            raise ValueError("Incomplete publication evidence")
        return
    if name in LIMITS["reject"]:
        for host in ("native", "wasm"):
            if case["error"] not in row[host].get("error", "") or "motion" in row[host]:
                raise ValueError(f"Wrong rejection on {host}")
        return
    mass = case.get("moving_volume", case["volume_mm3"]) * 2700e-9
    omega = math.sqrt(case["k"] / mass)
    reference = {"volume":case["volume_mm3"], "bounds":[case["lo"],case["hi"]],
                 "mass":mass, "k":case["k"], "count":case.get("count",1),
                 "motion":[[10*(1-math.cos(omega*t)),10*omega*math.sin(omega*t)]
                           for t in (.05,.10,.15,.20)]}
    row["reference"] = reference
    for host in ("native","wasm","host_delta"):
        a,b = (row["native"], row["wasm"]) if host == "host_delta" else (row[host],reference)
        errors = delta(a,b)
        row[host+"_errors"] = errors
        limits = LIMITS["host_delta"] if host == "host_delta" else LIMITS["analytic"][name]
        if any(not 0 <= err <= limit for err,limit in zip(errors,limits,strict=True)):
            raise ValueError(f"{host} exceeds tolerance: {errors}")
        if abs(a["mass"]-b["mass"]) > limits[0]*2700e-9:
            raise ValueError(f"Unexpected moving mass on {host}")
        expected = {"tree", "step"} if "nodes" in case else {"tree", "step", "stl"}
        if set(a["hashes"]) != expected:
            raise ValueError(f"Missing artifact on {host}")
        if a["count"] != case.get("count",1):
            raise ValueError(f"Unexpected solid count on {host}")
        for field in ("preview","stl_volume"):
            if field in a and abs(a[field]/reference["volume"]-1)>LIMITS["preview_relative"]:
                raise ValueError(f"{host} {field} differs by more than 1%")
    row["byte_equal"] = {key: val == row["wasm"]["hashes"].get(key)
                         for key,val in row["native"]["hashes"].items()}
    if not all(row["byte_equal"].values()):
        raise ValueError("Cross-host export mismatch")


def main() -> int:
    """Continue through case failures and retain evidence even on a failing run."""
    suite = cases()
    report: Record = {"rustc":subprocess.check_output(["rustc", "--version"],text=True).strip(),
                      "revision":subprocess.check_output(["git","rev-parse","HEAD"],cwd=ROOT,text=True).strip(),
                      "packages_bytes":package(), "system":platform.platform(), "limits":LIMITS,
                      "inputs_sha256":sha256(json.dumps(suite,sort_keys=True).encode()).hexdigest(),
                      "engine":"4.1.0", "cases":{}, "failures":[]}
    with sync_playwright() as pw:
        for name, case in suite.items():
            row: Record = {"kind":"holdout" if name in ("pump_cover", "manifold", "assembly", "linear_stage", "freeform") else "pinned"}
            if "error" in case:
                row["kind"] = "expected rejection"
            elif name == "plate_publication":
                row["scope"] = "native service versus offline test-only IndexedDB, no browser service API"
            else:
                row["approximations"] = ["mass-only slide, no contacts", "display tessellation"]
                if name == "freeform":
                    row["approximations"].append("mesh-derived mass")
                if "nodes" in case:
                    row["unsupported"] = ["solid worker STL for direct Workbench nodes"]
            report["cases"][name] = row
            for host in ("native","wasm"):
                try:
                    if host == "native":
                        result = native(name,case)
                    else:
                        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"))
                        try:
                            report["chromium"] = browser.version
                            result = offline(browser,name,suite)
                        finally:
                            browser.close()
                    row[host] = metrics(name,host,result)
                except Exception as error:
                    report["failures"].append(f"{name} {host}: {error}")
            if "native" in row and "wasm" in row:
                try:
                    check(name,case,row)
                except Exception as error:
                    report["failures"].append(f"{name}: {error}")
            print(name, [f for f in report["failures"] if f.startswith(name)],flush=True)
            (OUT/"results.json").write_text(json.dumps(report, indent=2, allow_nan=False)+"\n")
    return int(bool(report["failures"]))


if __name__ == "__main__":
    sys.exit(main())
