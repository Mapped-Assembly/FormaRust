"""Run the Rust feature and mating workflow through separate CLI processes."""
from __future__ import annotations

import hashlib
import importlib.util
import json
import os
import shutil
import subprocess
import tempfile
import threading
import unittest
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
BINARY = os.environ.get("FORMA_SERVICE_BIN", str(ROOT / "target/debug/forma-service"))
SAMPLE = ROOT / "evidence/guided-frame"


class FrameTest(unittest.TestCase):
    """Validate feature recovery and independent geometric measurements."""

    def test_interface_retry(self) -> None:
        """Inject an individually feasible but incompatible cut on the second plate."""
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        out = Path(tmp.name)
        source = SAMPLE / "source.json"
        before = source.read_bytes()
        requests: list[dict[str, Any]] = []
        dispatches: list[list[dict[str, Any]]] = []
        port = os.environ.get("FORMA_TEST_LLAMA_PORT")
        recorded = json.loads((SAMPLE / "requests.json").read_bytes()) if not port else []

        class Probe(BaseHTTPRequestHandler):
            """Record the raw model answers and change only the second one."""

            def do_POST(self) -> None:
                """Use the real llama.cpp endpoint when enabled, otherwise a fixture."""
                data = self.rfile.read(int(self.headers["Content-Length"]))
                prompt = json.loads(json.loads(data)["messages"][-1]["content"])
                if port:
                    client = HTTPConnection("127.0.0.1", int(port), timeout=90)
                    try:
                        client.request("POST", self.path, data, {"Content-Type": "application/json"})
                        content = json.loads(client.getresponse().read())["choices"][0]["message"]["content"]
                    finally:
                        client.close()
                else:
                    content = recorded[len(requests)]["raw_content"]
                entry = {"prompt": prompt, "raw_content": content}
                requests.append(entry)
                if len(requests) == 2:
                    changed = dict(prompt["inputs"]["required_window_mm"])
                    changed["width_mm"] -= 1
                    entry["injected"] = changed
                    content = json.dumps(changed)
                self.send_response(200)
                self.end_headers()
                self.wfile.write(json.dumps({"choices": [{"message": {"content": content}}]}).encode())

        server = ThreadingHTTPServer(("127.0.0.1", 0), Probe)
        self.addCleanup(server.server_close)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.shutdown)

        def run(*args: str) -> dict[str, Any]:
            """Capture inference and export dispatches for one process."""
            proc = subprocess.run([BINARY, "guided", "assemble", "window-stack", str(source),
                                   str(out), str(server.server_port), "qwen-local", *args],
                                  text=True, capture_output=True)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            dispatches.append([json.loads(line) for line in proc.stderr.splitlines()])
            state = json.loads(proc.stdout)
            self.assertEqual(state, json.loads((out / "frame.json").read_bytes()))
            return state

        failed = run("2")
        self.assertEqual(failed["remaining_attempts"], 1)
        self.assertIn("Interface mismatch", failed["findings"][0])
        self.assertEqual(len(failed["accepted"]), 1)
        base, = out.glob("*.step")
        stamp = base.stat().st_mtime_ns
        contents = base.read_bytes()
        fixed = run("1")
        self.assertEqual(len(fixed["accepted"]), 2)
        self.assertFalse((out / "assembly.step").exists())
        self.assertEqual(fixed["accepted"][0], failed["accepted"][0])
        self.assertEqual([d["dispatch"] for d in dispatches[1]], ["through_window", "generate_step"])
        final = run()
        self.assertTrue(final["complete"])
        self.assertEqual(run(), final)
        self.assertEqual(dispatches[-1], [])
        ids = [p["component"]["id"] for p in final["accepted"]]
        self.assertEqual([e["prompt"]["inputs"]["component"] for e in requests],
                         [ids[0], ids[1], ids[1], ids[2]])
        self.assertEqual(requests[1]["prompt"]["inputs"], requests[2]["prompt"]["inputs"])
        self.assertEqual(requests[2]["prompt"]["findings"], failed["findings"])
        self.assertEqual(json.loads(requests[1]["raw_content"]), requests[1]["prompt"]["inputs"]["required_window_mm"])
        self.assertEqual(base.stat().st_mtime_ns, stamp)
        self.assertEqual(base.read_bytes(), contents)
        self.assertEqual(source.read_bytes(), before)
        self.assertEqual(hashlib.sha256((out / "assembly.step").read_bytes()).hexdigest(),
                         final["state"]["assembly_sha256"])
        if not port:
            self.assertEqual(requests, recorded)
            self.assertEqual(final, json.loads((SAMPLE / "frame.json").read_bytes()))
            for file in SAMPLE.glob("*.step"):
                self.assertEqual((out / file.name).read_bytes(), file.read_bytes())
        if port and (folder := os.environ.get("FORMA_FRAME_EVIDENCE")):
            dest = Path(folder)
            dest.mkdir(parents=True, exist_ok=True)
            for path in [*out.glob("*.step"), out / "frame.json"]:
                shutil.copyfile(path, dest / path.name)
            for name, obj in (("requests", requests), ("failed", failed), ("dispatches", dispatches)):
                (dest / f"{name}.json").write_text(json.dumps(obj, indent=2) + "\n", encoding="utf-8")
        middle, = out.glob("002-*.step")
        original = middle.read_bytes()
        middle.write_bytes(b"broken")
        self.assertEqual(run(), final)
        self.assertEqual(dispatches[-1], [{"component": ids[1], "dispatch": "generate_step"}])
        self.assertEqual(middle.read_bytes(), original)
        self.assertEqual(len(requests), 4)
        (out / "assembly.step").unlink()
        self.assertEqual(run(), final)
        self.assertEqual(dispatches[-1], [])
        self.assertEqual(len(requests), 4)
        final["accepted"][0]["placement"]["origin_mm"][0] = 900
        (out / "frame.json").write_text(json.dumps(final), encoding="utf-8")
        proc = subprocess.run([BINARY, "guided", "assemble", "window-stack", str(source),
                               str(out), str(server.server_port), "qwen-local"],
                              text=True, capture_output=True)
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("Damaged frame checkpoint", proc.stderr)
        self.assertEqual(len(requests), 4)


    @unittest.skipUnless(importlib.util.find_spec("OCP"), "optional Open Cascade reader")
    def test_imported_assembly(self) -> None:
        """Read independent and bundled STEP geometry, including each real opening."""
        from OCP.Bnd import Bnd_Box
        from OCP.BRepBndLib import BRepBndLib
        from OCP.BRepCheck import BRepCheck_Analyzer
        from OCP.BRepClass3d import BRepClass3d_SolidClassifier
        from OCP.BRepGProp import BRepGProp
        from OCP.GProp import GProp_GProps
        from OCP.gp import gp_Pnt
        from OCP.IFSelect import IFSelect_RetDone
        from OCP.STEPControl import STEPControl_Reader
        from OCP.TopAbs import TopAbs_IN, TopAbs_OUT, TopAbs_SOLID
        from OCP.TopExp import TopExp_Explorer

        state = json.loads((SAMPLE / "frame.json").read_bytes())
        windows = [p["placement"]["window_mm"] for p in state["accepted"]]
        self.assertEqual(windows, [windows[0]] * 3)
        x, y = windows[0]
        expected = [(0, 0, 0, 120, 80, 6), (5, 5, 6, 115, 75, 14), (10, 10, 14, 110, 70, 17)]
        paths = sorted(SAMPLE.glob("*.step"))
        self.assertEqual(len(paths), 4)
        for i, path in enumerate(paths):
            reader = STEPControl_Reader()
            self.assertEqual(reader.ReadFile(str(path)), IFSelect_RetDone)
            self.assertEqual(reader.TransferRoots(), 1)
            shape = reader.OneShape()
            self.assertTrue(BRepCheck_Analyzer(shape).IsValid())
            solids = TopExp_Explorer(shape, TopAbs_SOLID)
            found = []
            while solids.More():
                solid = solids.Current()
                bounds = Bnd_Box()
                BRepBndLib.AddOptimal_s(solid, bounds, False, False)
                (a, b, z, c, d, top) = bounds.Get()
                found.append(tuple(round(v, 6) for v in bounds.Get()))
                props = GProp_GProps()
                BRepGProp.VolumeProperties_s(solid, props)
                self.assertAlmostEqual(props.Mass(), ((c-a)*(d-b)-x*y)*(top-z), places=5)
                for dx, dy, status in [(0, 0, TopAbs_OUT), (x/2-.1, 0, TopAbs_OUT),
                                       (x/2+.1, 0, TopAbs_IN), (0, y/2-.1, TopAbs_OUT),
                                       (0, y/2+.1, TopAbs_IN)]:
                    point = gp_Pnt(60+dx, 40+dy, (z+top)/2)
                    self.assertEqual(BRepClass3d_SolidClassifier(solid, point, 1e-7).State(), status)
                solids.Next()
            self.assertEqual(sorted(found), expected if i == 3 else [expected[i]])


if __name__ == "__main__":
    unittest.main()
