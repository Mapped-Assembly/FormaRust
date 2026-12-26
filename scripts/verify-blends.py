"""Drive the real offline Studio editor and compare native STEP output and bindings."""
from __future__ import annotations

import argparse
from hashlib import sha256
from importlib.util import find_spec
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic, sleep
from typing import Any, TextIO

from playwright.sync_api import Browser, CDPSession, Page, sync_playwright

ROOT = Path(__file__).resolve().parents[1] / "fixtures" / "blends178"
OUTER_BRIDGE = ("long-seven", "long-inward", "dense-12p5deg")
REPEATED_REORDER = ("repeat-four", "repeat-inward", "repeat-chain", "repeat-oblique")
LINKED_REORDER = ("uneven-tree", "curved-tree", "oblique-tree", "oblique-double-exit",
                  "oblique-loop", "mixed-forks")
RENUMBERED = {
    "inside-upright": "inside-shifted",
    "rim-flush": "rim-stepped",
    "seam-hidden": "seam-exposed",
}
CASES = ("branch-straight", "branch-bent", "grid-repeat",
         "rim-flush", "rim-stepped", "seam-hidden", "seam-exposed",
         "inside-upright", "inside-shifted", "shifted-chain", "tilted-chain", "mirrored-chain", "tilted-center",
         "chain-1deg", "chain-3deg", "chain-4deg", "chain-6deg", "chain-7deg",
         "chain-8deg", "chain-9deg", "chain-10deg", "chain-11deg", "chain-12deg",
         "chain-13deg", "chain-14deg", "chain-15deg",
         "chain-7p5deg", "chain-8p5deg", "chain-11p5deg", "chain-12p5deg",
         "long-four", "long-seven", "long-inward", "dense-union", "dense-inward",
         "dense-11p5deg", "dense-12p5deg", "dense-13p5deg", "dense-14p5deg",
         "dense-12deg", "dense-14deg",
         "repeat-four", "repeat-inward", "repeat-chain", "repeat-oblique", "repeat-offset",
         "curved-loop", "curved-valley", "curved-tree", "curved-five", "curved-six",
         "mixed-forks", "mixed-valleys", "double-four", "five-spoke", "six-spoke",
         "linked-forks", "bowed-bridge", "fork-chain", "fork-ladder",
         "oblique-loop", "oblique-tree", "oblique-double-exit",
         "obtuse-loop", "uneven-tree", "pentagon-valley",
         "return-fold", "warped-fold", "multispan-fold", "smooth-fold",
         "cubic-fork", "skew-notch", "skew-plinth", "rational-fork", "fork", "notch", "plinth", "cross-crest", "cross-valley", "terrace", "duo", "three-roofs", "tapered-l", "mixed", "pyramid", "boss", "variable", "bore", "junction", "corner", "rail",
         "oblique", "ring-chain", "rail-chain", "ridge", "valley",
         "network", "crown", "trough", "tee", "cross", "passage",
         "equal-tee", "equal-cross", "reentrant", "asymmetric", "loop", "split",
         "offset-loop", "offset-valley", "twin-loops", "angled-tee",
         "fold-contact", "fold", "saddle-fork", "loft-all", "mixed-l", "mixed-members",
         "independent-notch", "pinch", "quartic", "section-return", "river", "weave",
         "twin-forks", "twin-valleys", "fold-stations")


def pick_upper_rim(page: Page) -> None:
    """Click the topmost highlighted circular edge in the actual 3D viewport."""
    canvas = page.locator("#wb-ink")
    x, y = canvas.evaluate("""canvas => {
        const {width:w,height:h}=canvas, d=canvas.getContext('2d').getImageData(0,0,w,h).data;
        for(let i=0;i<d.length;i+=4)
          if(d[i]===85 && d[i+1]===230 && d[i+2]===204 && d[i+3]>150)
            return [i/4%w*canvas.clientWidth/w,Math.floor(i/4/w)*canvas.clientHeight/h];
        throw Error('Missing circular edge overlay');
    }""")
    canvas.click(position={"x": x, "y": y})


# In-page counters retain no WebGL objects, WASM instances or document strings.
# Studio uses one WebGL2 ARRAY_BUFFER, reallocated on draw, and exports memory
# from an async WebAssembly instantiation. Capacity is not live allocation.
PROBE = """() => {
  const stats = {buffersCreated:0, buffersDeleted:0, uploads:0, uploadBytes:0,
                 contextLosses:0, urlsCreated:0, urlsRevoked:0};
  const memories = new Set();
  for (const key of ['instantiate', 'instantiateStreaming']) {
    const original = WebAssembly[key];
    WebAssembly[key] = async function(...args) {
      const result = await original.apply(this, args);
      const memory = (result.instance || result).exports.memory;
      if (memory) memories.add(new WeakRef(memory));
      return result;
    };
  }
  const gl = WebGL2RenderingContext.prototype;
  function count(obj, key, counter) {
    const original = obj[key];
    obj[key] = function(...args) {
      const result = original.apply(this, args);
      stats[counter]++;
      if (key === 'bufferData') stats.uploadBytes += args[1]?.byteLength || 0;
      return result;
    };
  }
  count(gl, 'createBuffer', 'buffersCreated');
  count(gl, 'deleteBuffer', 'buffersDeleted');
  count(gl, 'bufferData', 'uploads');
  count(URL, 'createObjectURL', 'urlsCreated');
  count(URL, 'revokeObjectURL', 'urlsRevoked');
  document.addEventListener('webglcontextlost', () => stats.contextLosses++, true);
  window.__blendStats = () => {
    const wasmBytes = [];
    for (const weak of memories) {
      const memory = weak.deref();
      if (memory) wasmBytes.push(memory.buffer.byteLength);
      else memories.delete(weak);
    }
    return {...stats, wasmBytes, canvases:document.querySelectorAll('canvas').length};
  };
}"""


def process_stats(cdp: CDPSession) -> list[dict[str, Any]]:
    """Sample all browser-reported renderers and GPU processes, including spares."""
    rows = []
    for proc in cdp.send("SystemInfo.getProcessInfo")["processInfo"]:
        if proc["type"] not in ("renderer", "GPU"):
            continue
        root = Path("/proc") / str(proc["id"])
        try:
            for line in (root / "status").read_text().splitlines():
                if line.startswith(("VmRSS:", "VmHWM:", "Threads:")):
                    key, value, *_ = line.split()
                    proc[key[:-1]] = int(value)
            proc["fds"] = len(list((root / "fd").iterdir()))
        except OSError:
            pass  # No /proc, permissions, or a process exited between samples.
        rows.append(proc)
    return rows


class Trace:
    """Flush progress before each operation and measure resources at stable boundaries."""

    def __init__(self, stream: TextIO, mode: str, browser: Browser) -> None:
        """Attach a browser-level crash listener that survives page failure."""
        self.stream = stream
        self.start = monotonic()
        self.location: dict[str, Any] = dict(mode=mode, chromium=browser.version)
        self.peaks: dict[str, int] = {}
        self.browser = browser.new_browser_cdp_session()
        self.browser.on("Target.targetCrashed", lambda data: self.emit("target_crash", **data))
        self.browser.send("Target.setDiscoverTargets", {"discover": True})

    def emit(self, event: str, **fields: Any) -> None:
        """Keep the last attempted operation even if Chromium exits immediately."""
        row = dict(self.location, event=event, seconds=round(monotonic() - self.start, 3), **fields)
        print(json.dumps(row), file=self.stream, flush=True)

    def attach(self, page: Page) -> None:
        """Instrument a new page before the offline application starts."""
        self.cdp = page.context.new_cdp_session(page)
        self.location["target"] = self.cdp.send("Target.getTargetInfo")["targetInfo"]["targetId"]
        page.add_init_script(f"({PROBE})()")

        def crashed(_: Page) -> None:
            """Close the dead target to unblock pending CDP calls, preserving the failure."""
            self.emit("page_crash")
            page.close()

        page.on("crash", crashed)
        self.emit("page_open")

    def sample(self, page: Page) -> None:
        """Collect V8, Blink and process counters without forcing garbage collection."""
        stats = page.evaluate("window.__blendStats()")
        heap = self.cdp.send("Runtime.getHeapUsage")
        dom = self.cdp.send("Memory.getDOMCounters")
        processes = process_stats(self.browser)
        self.emit("sample", app=stats, heap=heap, dom=dom, processes=processes)
        metrics = {"js_bytes": heap["usedSize"], "nodes": dom["nodes"],
                   "listeners": dom["jsEventListeners"]}
        if stats["wasmBytes"]:
            metrics["wasm_capacity_bytes"] = sum(stats["wasmBytes"])
        for kind in ("renderer", "GPU"):
            rss = [p["VmRSS"] for p in processes if p["type"] == kind and "VmRSS" in p]
            if rss:
                metrics[kind + "_rss_kib"] = sum(rss)
        for key, value in metrics.items():
            self.peaks[key] = max(self.peaks.get(key, 0), value)
        if stats["contextLosses"]:
            raise RuntimeError("WebGL context lost")


def exercise(html: Path, native: Path, cases: tuple[str, ...] = CASES, *,
             log: TextIO | None = None, fresh: bool = False, rounds: int = 1,
             load_only: bool = False) -> dict[str, Any]:
    """Run the same ordered workload in a persistent page or a fresh page per design."""
    if not __debug__:
        raise ValueError("Run with assertions enabled")
    assert not any(find_spec(k) for k in ("formacad", "opencad", "OCP", "cadquery"))
    with TemporaryDirectory() as tmp, sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        mode = "fresh" if fresh else "persistent"
        trace = Trace(log, mode, browser) if log else None
        failures: list[str] = []
        rows = []

        def fail(reason: str) -> None:
            """Record asynchronous failures even if a later operation times out."""
            failures.append(reason)
            if trace:
                trace.emit("error", reason=reason)

        def phase(name: str, sample: bool = False) -> None:
            """Mark a transaction, optionally measuring a completed step."""
            if trace:
                trace.location["phase"] = name
                trace.emit("phase")
                if sample:
                    trace.sample(page)
            if failures:
                raise RuntimeError(str(failures))

        def open_page() -> Page:
            """Use a clean offline context so autosave cannot leak into a control."""
            current = browser.new_page(offline=True, viewport={"width": 1540, "height": 960})
            current.set_default_timeout(90000)
            current.on("pageerror", lambda e: fail(f"pageerror: {e}"))
            current.on("request", lambda r: fail(r.url) if r.url.startswith(("http", "ws")) else None)
            current.on("websocket", lambda ws: fail(ws.url))
            current.on("crash", lambda _: fail("renderer crashed"))
            if trace:
                trace.attach(current)
            current.goto(html.resolve().as_uri())
            current.wait_for_selector("#wb, #workbench")
            if not current.locator("#wb").count():
                current.click("#workbench")
            return current

        def load(path: Path) -> None:
            """Open a design through the normal file input."""
            phase("load " + path.name)
            page.click("#wb-new")
            page.set_input_files("#wb-file", path)
            # A discarded ElementHandle keeps the first tree button and its
            # listener alive in the renderer after the next tree rebuild.
            handle = page.wait_for_selector("#wb-tree [data-id], #wb-status.bad")
            assert handle is not None
            handle.dispose()
            assert not page.locator("#wb-status.bad").count(), page.inner_text("#wb-status")

        next_download = 0.

        def download(button: str, path: str) -> Path:
            """Save an editor download to a private temporary directory."""
            nonlocal next_download
            # Chromium can drop the eleventh download in a one-second burst.
            # Pace clicks in the driver, keeping each real download mandatory.
            delay = next_download - monotonic()
            if delay > 0:
                sleep(delay)
            phase("download " + path)
            with page.expect_download() as event:
                page.click("#wb-" + button)
            output = Path(tmp) / path
            event.value.save_as(output)
            next_download = monotonic() + .11
            return output

        def apply() -> None:
            """Commit a valid edit and check the transaction result."""
            page.click("#wb-apply")
            assert not page.locator("#wb-status.bad").count(), page.inner_text("#wb-status")

        def key(path: Path) -> str:
            """Extract the persistent target from a saved feature."""
            return json.loads(path.read_text())["nodes"][-1]["feature"]["edge_ref"]

        def refs(path: Path) -> list[str]:
            """Collect every persistent fillet target in history order."""
            return [node["feature"]["edge_ref"] for node in json.loads(path.read_text())["nodes"]
                    if node["feature"]["kind"] == "fillet"]

        def verify(name: str) -> dict[str, Any]:
            """Replay one fixture, including rollback, undo and resize where applicable."""
            doc = json.loads((ROOT / f"{name}.json").read_text())
            chain = []
            while doc["nodes"][-1]["feature"]["kind"] == "fillet":
                chain.append(doc["nodes"].pop()["feature"])
            source = Path(tmp) / f"{name}.json"
            source.write_text(json.dumps(doc))
            load(native / f"{name}.json" if load_only else source)
            phase("loaded", True)
            if load_only:
                chain.clear()
            for number, feature in enumerate(reversed(chain), 1):
                phase(f"fillet {number}")
                page.locator(".wb-ribbon").get_by_role("button", name="Fillet", exact=True).click()
                if name == "boss":
                    pick_upper_rim(page)
                else:
                    page.select_option("#wb-blend-pick", str(feature["corner"]))
                assert int(page.input_value('[data-field="/feature/corner"]')) == feature["corner"], name
                page.fill('[data-field="/feature/radius"]', str(feature["radius"]))
                if "network_radii" in feature:
                    page.check("#wb-variable")
                    if feature["corner"] == 600000:
                        page.check("#wb-fork-arms")
                    # Populate the whole law through Studio's number inputs.
                    # Bubble once so a 100-field network needs one redraw.
                    page.eval_on_selector_all('[data-field^="/feature/network_radii/"]', """(fields,law)=>{
                        if(fields.length!==law.edges.length+law.vertices.length) throw Error("missing control");
                        fields.forEach((input,i)=>{
                            const [, , ,group,index]=input.dataset.field.split('/');
                            input.value=law[group][index];
                            input.dispatchEvent(new Event("input",{bubbles:i===fields.length-1}));
                        });
                    }""", feature["network_radii"])
                if "end_radius" in feature:
                    page.check("#wb-variable")
                    page.fill('[data-field="/feature/end_radius"]', str(feature["end_radius"]))
                if "lower_rim_radius" in feature:
                    page.check("#wb-split-rims")
                    page.fill('[data-field="/feature/lower_rim_radius"]', str(feature["lower_rim_radius"]))
                if "axial_radii" in feature:
                    page.check("#wb-custom-uprights")
                    for i, radius in enumerate(feature["axial_radii"]):
                        page.fill(f'[data-field="/feature/axial_radii/{i}"]', str(radius))
                apply()
            if chain:
                phase("edited", True)
            step = download("step", f"{name}.step").read_bytes()
            reference = (native / f"{name}.step").read_bytes()
            assert step == reference, (name, "native STEP", sha256(step).hexdigest(),
                                       sha256(reference).hexdigest())
            saved = download("save", f"{name}-saved.json")
            target = key(saved)
            assert refs(saved) == refs(native / f"{name}.json"), name
            load(saved)
            assert download("step", "again.step").read_bytes() == step
            row = dict(case=name, edge_ref=target, fillets=len(chain),
                       native_step_bytes_match=True, reopened=True)
            if trace:
                row["step_sha256"] = sha256(step).hexdigest()
            if "/free/linked/" in target or "/fold/[" in target or "/fold/sheet/" in target:
                # Reopening must expose the complete persisted law for subsequent edits.
                law = json.loads(saved.read_text())["nodes"][-1]["feature"]["network_radii"]
                assert page.is_checked("#wb-variable" if "/fold/" in target else "#wb-fork-arms"), name
                for group, values in law.items():
                    selector = f'[data-field^="/feature/network_radii/{group}/"]'
                    inputs = page.locator(selector).evaluate_all("fields => fields.map(f => f.valueAsNumber)")
                    assert len(inputs) == len(values) and all(
                        abs(actual - expected) <= 5.01e-7 for actual, expected in zip(inputs, values)
                    ), (name, group)
            if load_only:
                return row
            if name in ("corner", "junction", "angled-tee", "split", "twin-loops"):
                phase("history and topology")
                if name == "corner":
                    page.click('#wb-tree [data-id="1"]')
                    page.fill('[data-field="/feature/width"]', "46")
                    apply()
                    updated = download("step", "resized-corner.step").read_bytes()
                    assert updated != step
                    resized = download("save", "resized-corner.json")
                    assert key(resized) == target
                    # Reopen both orders of two independent sketches. The
                    # face binding must survive without re-picking an edge.
                    data = json.loads(resized.read_text())
                    data["nodes"].insert(0, {"id": 40, "feature": {
                        "kind": "circle", "x": 110, "y": 0, "radius": 2}})
                    for i in range(2):
                        path = Path(tmp) / f"reordered-{i}.json"
                        path.write_text(json.dumps(data))
                        load(path)
                        assert key(download("save", "ordered.json")) == target
                        assert download("step", "ordered.step").read_bytes() == updated
                        nodes = data["nodes"]
                        nodes[0], nodes[1] = nodes[1], nodes[0]
                    row["resized_and_reordered"] = True
                elif name == "split":
                    # Keep the numeric index but change two crossings to one.
                    # A rejected load must preserve the active design.
                    other = json.loads((ROOT / "crown.json").read_text())
                    other["nodes"][-1]["feature"]["edge_ref"] = refs(saved)[0]
                    path = Path(tmp) / "merged-crossings.json"
                    path.write_text(json.dumps(other))
                    rev = page.inner_text("#wb-rev")
                    page.set_input_files("#wb-file", path)
                    page.locator("#wb-status.bad").wait_for(timeout=5000)
                    assert "Reselect" in page.inner_text("#wb-status.bad")
                    assert page.inner_text("#wb-rev") == rev
                    assert download("step", "retained.step").read_bytes() == step
                    row["ambiguous_crossing_rejected"] = True
                else:
                    # The coaxial shoulder disappears at 20 and collides at
                    # 18. On the angled branch, R3 reaches the end cap.
                    if name == "junction":
                        page.click('#wb-tree [data-id="3"]')
                    invalid, recovery = {
                        "junction": ((("20", "Reselect"), ("18", "Edge 100002")), "9"),
                        "angled-tee": ((("3", "Edge 500000"),), "1.5"),
                        "twin-loops": ((("80", "Edge 600001"),), "2"),
                    }[name]
                    rev = page.inner_text("#wb-rev")
                    for value, diagnostic in invalid:
                        page.fill('[data-field="/feature/radius"]', value)
                        page.click("#wb-apply")
                        message = page.inner_text("#wb-status.bad")
                        assert diagnostic in message and (name != "angled-tee" or "end cap" in message), message
                        assert page.inner_text("#wb-rev") == rev
                        assert download("step", "retained.step").read_bytes() == step
                    page.fill('[data-field="/feature/radius"]', recovery)
                    apply()
                    recovered = download("step", "recovered.step").read_bytes()
                    assert recovered != step
                    assert key(download("save", "recovered.json")) == target
                    page.click("#wb-undo")
                    assert download("step", "undo.step").read_bytes() == step
                    page.click("#wb-redo")
                    assert download("step", "redo.step").read_bytes() == recovered
                    row["rejected_edits"] = len(invalid)
                    row["recovered_undo_redo"] = True
            if name in ("cross-valley", "cross-crest", "grid-repeat"):
                phase("regroup crossing roofs by the other axis")
                changed = json.loads(saved.read_text())
                nodes = changed["nodes"]
                nodes[1], nodes[3] = nodes[3], nodes[1]
                nodes[2]["feature"]["right"] = 4
                nodes[5]["feature"]["left"] = 2
                moved = Path(tmp) / f"regrouped-{name}.json"
                moved.write_text(json.dumps(changed))
                load(moved)
                rebound = download("save", f"rebound-{name}.json")
                assert refs(rebound) == refs(saved)
                after = json.loads(rebound.read_text())["nodes"]
                count = len(nodes)-7
                for i, node in enumerate(nodes[7:]):
                    handle = 600000+(i+count//2)%count
                    assert after[7+i]["feature"] == dict(node["feature"], corner=handle)
                assert download("step", "regrouped.step").read_bytes() == step
                load(rebound)
                assert download("step", "reopened-grid.step").read_bytes() == step
                row["regrouped_chains"] = count
                if name == "grid-repeat":
                    phase("reject lost grid crossings")
                    merged = json.loads((ROOT / "cross-valley.json").read_text())
                    merged["nodes"][7] = nodes[7]
                    path = Path(tmp) / "merged-grid.json"
                    path.write_text(json.dumps(merged))
                    rev = page.inner_text("#wb-rev")
                    page.set_input_files("#wb-file", path)
                    page.locator("#wb-status.bad").wait_for(timeout=5000)
                    assert "Reselect" in page.inner_text("#wb-status.bad")
                    assert page.inner_text("#wb-rev") == rev
                    assert download("step", "retained-grid.step").read_bytes() == step
                    row["merged_grid_rejected"] = True
            if name in ("branch-straight", "branch-bent"):
                phase("change crossing geometry with four saved fillets")
                other = "branch-bent" if name == "branch-straight" else "branch-straight"
                changed = json.loads(saved.read_text())
                changed["nodes"][:2] = json.loads((ROOT / f"{other}.json").read_text())["nodes"][:2]
                moved = Path(tmp) / f"moved-{name}.json"
                moved.write_text(json.dumps(changed))
                load(moved)
                rebound = download("save", f"rebound-{name}.json")
                expected_nodes = json.loads((native / f"{other}.json").read_text())["nodes"]
                actual_nodes = json.loads(rebound.read_text())["nodes"]
                assert [n["feature"] for n in actual_nodes[3:]] == [n["feature"] for n in expected_nodes[3:]]
                expected = (native / f"{other}.step").read_bytes()
                assert expected != step and download("step", "moved.step").read_bytes() == expected
                load(rebound)
                assert download("step", "reopened-moved.step").read_bytes() == expected
                row["crossing_laws_preserved"] = True
            if name in RENUMBERED:
                phase("reopen with a renumbered edge")
                alternate = RENUMBERED[name]
                changed = json.loads(saved.read_text())
                shifted = json.loads((ROOT / f"{alternate}.json").read_text())
                # Replace only the upstream definitions. Leave both the saved
                # reference and the stale numeric handle on the final fillet.
                changed["nodes"][:-1] = shifted["nodes"][:-1]
                expected_pick = shifted["nodes"][-1]["feature"]["corner"]
                assert changed["nodes"][-1]["feature"]["corner"] != expected_pick
                moved = Path(tmp) / f"moved-{name}.json"
                moved.write_text(json.dumps(changed))
                load(moved)
                rebound = download("save", f"rebound-{name}.json")
                assert key(rebound) == target
                assert json.loads(rebound.read_text())["nodes"][-1]["feature"]["corner"] == expected_pick
                expected = (native / f"{alternate}.step").read_bytes()
                assert expected != step and download("step", "moved.step").read_bytes() == expected
                load(rebound)
                assert download("step", "reopened-moved.step").read_bytes() == expected
                row["renumbered_pick"] = expected_pick
                if name == "inside-upright":
                    row["renumbered_upright"] = True
            if name in LINKED_REORDER or name in REPEATED_REORDER:
                phase("reorder linked roofs with saved junction and arm radii")
                changed = json.loads(saved.read_text())
                nodes = changed["nodes"]
                other = 5 if name in REPEATED_REORDER else 3
                nodes[1], nodes[other] = nodes[other], nodes[1]
                for i in (1, other):
                    nodes[i+1]["feature"]["right"] = nodes[i]["id"]
                path = Path(tmp) / f"reordered-{name}.json"
                path.write_text(json.dumps(changed))
                load(path)
                expected = native / "reordered"
                rebound = download("save", f"rebound-{name}.json")
                assert refs(rebound) == refs(expected / f"{name}.json")
                law = json.loads((expected / f"{name}.json").read_text())["nodes"][-1]["feature"]["network_radii"]
                load(rebound)
                for group, values in law.items():
                    inputs = page.locator(f'[data-field^="/feature/network_radii/{group}/"]').evaluate_all(
                        "fields => fields.map(f => f.valueAsNumber)")
                    assert len(inputs) == len(values) and all(
                        abs(a-b) <= 5.01e-7 for a, b in zip(inputs, values)), (name, group)
                assert download("step", "reordered.step").read_bytes() == (expected / f"{name}.step").read_bytes()
                row["linked_radii_reordered"] = True
                load(saved)
            if name in ("uneven-tree", "curved-tree", "mixed-forks", "repeat-chain", "tilted-chain",
                        *OUTER_BRIDGE):
                phase("edit linked junction")
                rev = page.inner_text("#wb-rev")
                field, recovery = (("edges/8", "0.65") if name in ("uneven-tree", "curved-tree")
                                   else ("edges/16", "0.39") if name in OUTER_BRIDGE
                                   else ("edges/9", "0.42") if name in ("repeat-chain", "tilted-chain")
                                   else ("vertices/0", "0.45"))
                selector = f'[data-field="/feature/network_radii/{field}"]'
                page.fill(selector, "800" if name in OUTER_BRIDGE else "80")
                page.click("#wb-apply")
                message = page.inner_text("#wb-status.bad")
                assert "Edge 600000" in message and "Junction" in message, message
                assert page.inner_text("#wb-rev") == rev
                assert download("step", "retained-tree.step").read_bytes() == step
                page.fill(selector, recovery)
                apply()
                recovered = download("step", "recovered-tree.step").read_bytes()
                assert recovered != step
                assert key(download("save", "recovered-tree.json")) == target
                page.click("#wb-undo")
                assert download("step", "undo-tree.step").read_bytes() == step
                page.click("#wb-redo")
                assert download("step", "redo-tree.step").read_bytes() == recovered
                row["rejected_edits"] = 1
                row["recovered_undo_redo"] = True
            if name in ("mixed", "pyramid", "tapered-l", "smooth-fold", "boss"):
                phase("post-reopen edits")
            if name in ("mixed", "pyramid", "tapered-l", "smooth-fold"):
                law = chain[0]["network_radii"]
                for group, values in law.items():
                    for i, radius in enumerate(values):
                        selector = f'[data-field="/feature/network_radii/{group}/{i}"]'
                        assert float(page.input_value(selector)) == radius
                rev = page.inner_text("#wb-rev")
                edge = '[data-field="/feature/network_radii/edges/0"]'
                page.fill(edge, "80")
                page.click("#wb-apply")
                diagnostic = "Edge 400000" if name == "smooth-fold" else "Network edge 1"
                assert diagnostic in page.inner_text("#wb-status.bad")
                assert page.inner_text("#wb-rev") == rev
                assert download("step", "rejected.step").read_bytes() == step
                page.fill(edge, str(law["edges"][0]+.1))
                apply()
                updated = download("step", "recovered.step").read_bytes()
                assert updated != step
                page.click("#wb-undo")
                assert download("step", "undo.step").read_bytes() == step
                page.click("#wb-redo")
                assert download("step", "redo.step").read_bytes() == updated
            if name == "tapered-l":
                page.fill('[data-field="/feature/network_radii/edges/13"]', "1.3")
                apply()
                page.fill('[data-field="/feature/network_radii/vertices/4"]', "1.4")
                apply()
                page.click('#wb-tree [data-id="3"]')
                page.fill('[data-field="/feature/height"]', "18")
                apply()
                revised = download("step", "resized-loft.step").read_bytes()
                design = download("save", "resized-loft.json")
                assert key(design) == target
                load(design)
                assert download("step", "restored-loft.step").read_bytes() == revised
            if name == "boss":
                rev = page.inner_text("#wb-rev")
                page.fill('[data-field="/feature/radius"]', "13")
                page.click("#wb-apply")
                assert "Edge 100001" in page.inner_text("#wb-status.bad")
                assert page.inner_text("#wb-rev") == rev
                assert download("step", "rejected.step").read_bytes() == step
                page.fill('[data-field="/feature/radius"]', "4")
                apply()
                page.click("#wb-undo")
                assert download("step", "undo.step").read_bytes() == step
                page.click("#wb-redo")
                assert download("step", "redo.step").read_bytes() != step
                page.click('#wb-tree [data-id="1"]')
                page.fill('[data-field="/feature/radius"]', "23")
                apply()
                assert key(download("save", "resized.json")) == target

            return row

        try:
            if trace:
                trace.emit("start", cases=cases, rounds=rounds, load_only=load_only,
                           html_sha256=sha256(html.read_bytes()).hexdigest())
            for index, name in enumerate(cases * rounds):
                if trace:
                    trace.location.update(index=index, case=name, round=1 + index // len(cases))
                if fresh or not index:
                    if trace:
                        trace.location.pop("target", None)
                    phase("open")
                    page = open_page()
                    phase("ready", True)
                phase("begin")
                row = verify(name)
                phase("complete", True)
                if trace:
                    trace.emit("verified", **row)
                rows.append(row)
                if fresh:
                    page.close()
            if failures:
                raise RuntimeError(str(failures))
        except Exception as exc:
            if trace:
                trace.emit("failed", error=type(exc).__name__, detail=str(exc)[:2000])
            raise
        finally:
            if browser.is_connected():
                browser.close()
        assert not failures, failures
        edited = set() if load_only else set(cases)
        checks = bool({"boss", "tapered-l", "pyramid", "mixed", "smooth-fold", "junction", "angled-tee", "twin-loops",
                       "mixed-forks", "uneven-tree", "curved-tree", "repeat-chain", "tilted-chain",
                       *OUTER_BRIDGE} & edited)
        result = dict(chromium=browser.version, network_attempts=0, page_errors=0,
                    viewport_pick="boss" in edited,
                    atomic_rejection=checks or "split" in edited,
                    undo_redo=checks,
                    resized=bool({"boss", "tapered-l", "corner"} & edited), cases=rows)
        if trace:
            result.update(sampled_peaks=trace.peaks, pages=len(rows) if fresh else 1)
            trace.emit("finished", sampled_peaks=trace.peaks, verified=len(rows))
        return result


def compare(args: argparse.Namespace, cases: tuple[str, ...]) -> dict[str, Any]:
    """Run independent arms even if the first browser crashes. Never retry a case."""
    modes = ("persistent", "fresh") if args.mode == "both" else (args.mode,)
    reports = {}
    errors = {}
    with args.session_log.open("x", encoding="utf-8") as log:
        for mode in modes:
            try:
                report = exercise(args.html, args.native, cases, log=log, fresh=mode == "fresh",
                                  rounds=args.rounds, load_only=args.load_only)
                assert tuple(row["case"] for row in report["cases"]) == cases * args.rounds
                reports[mode] = report
            except Exception as exc:
                errors[mode] = repr(exc)
                print(json.dumps(dict(mode=mode, event="arm_failed", error=repr(exc)[:2000])),
                      file=log, flush=True)
    if errors:
        raise RuntimeError(f"See {args.session_log} for session failures: {errors}")
    if len(reports) == 2 and reports["persistent"]["cases"] != reports["fresh"]["cases"]:
        raise AssertionError("Workloads produced different STEP or binding results")
    return reports


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("native", type=Path)
    parser.add_argument("--batch-size", type=int,
                        help="Start a fresh offline Chromium process after this many designs")
    parser.add_argument("--session-log", type=Path, help="Create a new JSONL trace for the regression")
    parser.add_argument("--mode", choices=("both", "persistent", "fresh"), default="both")
    parser.add_argument("--rounds", type=int, default=1, help="Repeat the ordered cases per arm")
    parser.add_argument("--cases", nargs="+", choices=CASES, metavar="NAME",
                        help="Ordered subset, duplicates allowed. Default: " + " ".join(CASES))
    parser.add_argument("--load-only", action="store_true",
                        help="Load native JSON and re-export/reopen without the fillet edits")
    args = parser.parse_args()
    if args.rounds < 1 or (args.batch_size is not None and args.batch_size < 1):
        parser.error("rounds and batch size must be positive")
    if args.session_log and args.batch_size is not None:
        parser.error("session runs cannot restart the browser in batches")
    if not __debug__:
        raise ValueError("Run with assertions enabled")
    cases = tuple(args.cases or CASES)
    if args.cases is None:
        exported = {p.stem for p in args.native.glob("*.step")}
        if len(set(cases)) != len(cases) or set(cases) != exported:
            raise ValueError("Full browser run must cover every standard STEP export exactly once")
    if args.session_log:
        print(json.dumps(compare(args, cases), indent=2))
    else:
        if args.rounds != 1 or args.mode != "both" or args.load_only:
            parser.error("--rounds, --mode and --load-only require --session-log")
        size = args.batch_size or len(cases)
        reports = [exercise(args.html, args.native, cases[i:i+size])
                   for i in range(0, len(cases), size)]
        summary = reports[0].copy()
        summary["browser_sessions"] = len(reports)
        for field in ("viewport_pick", "atomic_rejection", "undo_redo", "resized"):
            summary[field] = any(report[field] for report in reports)
        summary["cases"] = [row for report in reports for row in report["cases"]]
        assert tuple(row["case"] for row in summary["cases"]) == cases
        print(json.dumps(summary, indent=2))
