"""Local-model branch, process recovery and independent STEP import checks."""
from __future__ import annotations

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
SAMPLE = ROOT / "evidence/guided-constraints"


class ConstraintTest(unittest.TestCase):
    """Exercise the solver with a verified four-part housing journal."""

    def test_branch_retry(self) -> None:
        """Move the right panel off the base and resume in a new process."""
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        out = Path(tmp.name)
        source = Path(os.environ.get("FORMA_CONSTRAINT_SOURCE", SAMPLE / "source.json"))
        before = source.read_bytes()
        calls: list[dict[str, Any]] = []
        dispatches: list[list[dict[str, Any]]] = []
        port = os.environ.get("FORMA_TEST_LLAMA_PORT")
        recorded = [] if port else json.loads((SAMPLE / "requests.json").read_bytes())

        class Probe(BaseHTTPRequestHandler):
            """Preserve original replies and inject one geometrically invalid mate."""

            def do_POST(self) -> None:
                """Use llama.cpp when requested, otherwise replay the real responses."""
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
                    content = recorded[len(calls)]["raw_content"]
                call = {"prompt": prompt, "raw_content": content}
                calls.append(call)
                if len(calls) == 3:
                    changed = json.loads(content)
                    changed["mates"]["base"]["offset_mm"] = [999, 0]
                    call["injected"] = changed
                    content = json.dumps(changed)
                self.send_response(200)
                self.end_headers()
                self.wfile.write(json.dumps({"choices": [{"message": {"content": content}}]}).encode())

        server = ThreadingHTTPServer(("127.0.0.1", 0), Probe)
        self.addCleanup(server.server_close)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.shutdown)

        def run(*limits: str) -> dict[str, Any]:
            """Capture both model requests and STEP builds in one process."""
            proc = subprocess.run([BINARY, "guided", "assemble", "constraints", str(source),
                                   str(out), str(server.server_port), "qwen-local", *limits],
                                  text=True, capture_output=True)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            dispatches.append([json.loads(line) for line in proc.stderr.splitlines()])
            state = json.loads(proc.stdout)
            self.assertEqual(state, json.loads((out / "frame.json").read_bytes()))
            return state

        failed = run("3")
        self.assertIn("No solid contact", failed["findings"][0])
        self.assertEqual(failed["next"]["task_id"], "feature/panel")
        prior = {f: (f.stat().st_mtime_ns, f.read_bytes()) for f in out.glob("*.step")}
        self.assertEqual(len(prior), 2)
        restored = run("1")
        self.assertEqual(restored["accepted"][:2], failed["accepted"])
        self.assertEqual(dispatches[1], [
            {"attempt": 2, "dispatch": "solve_component", "task": "feature/panel"},
            {"component": "panel", "dispatch": "generate_step"}])
        self.assertEqual(calls[2]["prompt"]["inputs"], calls[3]["prompt"]["inputs"])
        self.assertEqual(calls[3]["prompt"]["findings"], failed["findings"])
        final = run()
        self.assertTrue(final["complete"])
        self.assertEqual(run(), final)
        self.assertEqual(dispatches[-1], [])
        self.assertEqual([e["prompt"]["inputs"]["component"] for e in calls],
                         ["base", "lid", "panel", "panel", "cover"])
        self.assertEqual(source.read_bytes(), before)
        for path, original in prior.items():
            self.assertEqual((path.stat().st_mtime_ns, path.read_bytes()), original)
        self.assertEqual([p["pose"]["axes"][2] for p in final["accepted"]],
                         [[0, 0, 1], [0, 0, 1], [1, 0, 0], [0, -1, 0]])
        if not port:
            self.assertEqual(calls, recorded)
            self.assertEqual(final, json.loads((SAMPLE / "frame.json").read_bytes()))
            for file in SAMPLE.glob("*.step"):
                self.assertEqual((out / file.name).read_bytes(), file.read_bytes())
        if port and (folder := os.environ.get("FORMA_CONSTRAINT_EVIDENCE")):
            dest = Path(folder)
            dest.mkdir(parents=True, exist_ok=True)
            for path in [*out.glob("*.step"), out / "frame.json"]:
                shutil.copyfile(path, dest / path.name)
            for name, obj in (("requests", calls), ("failed", failed), ("dispatches", dispatches)):
                (dest / f"{name}.json").write_text(json.dumps(obj, indent=2) + "\n", encoding="utf-8")
        panel = out / "003-panel.step"
        panel.unlink()
        self.assertEqual(run(), final)
        self.assertEqual(dispatches[-1], [{"component": "panel", "dispatch": "generate_step"}])
        self.assertEqual(len(calls), 5)


    @unittest.skipUnless(importlib.util.find_spec("OCP"), "optional Open Cascade reader")
    def test_step_bodies(self) -> None:
        """Reconstruct contacts by independently fusing pairs of imported solids."""
        from OCP.Bnd import Bnd_Box
        from OCP.BRepAlgoAPI import BRepAlgoAPI_Fuse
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

        def measure(shape: Any, surface: bool = False) -> float:
            """Return the actual surface area or volume of a translated solid."""
            props = GProp_GProps()
            if surface:
                BRepGProp.SurfaceProperties_s(shape, props)
            else:
                BRepGProp.VolumeProperties_s(shape, props)
            return props.Mass()

        def solids(path: Path) -> list[Any]:
            """Transfer one STEP file and extract its checked solids."""
            reader = STEPControl_Reader()
            self.assertEqual(reader.ReadFile(str(path)), IFSelect_RetDone)
            self.assertEqual(reader.TransferRoots(), 1)
            shape = reader.OneShape()
            self.assertTrue(BRepCheck_Analyzer(shape).IsValid())
            explorer = TopExp_Explorer(shape, TopAbs_SOLID)
            found = []
            while explorer.More():
                found.append(explorer.Current())
                explorer.Next()
            return found

        state = json.loads((SAMPLE / "frame.json").read_bytes())
        expected = [(0, 0, 0, 100, 80, 60), (5, 5, 60, 95, 75, 65),
                    (100, 20, 5, 104, 60, 55), (15, -6, 10, 85, 0, 50)]
        bodies = solids(SAMPLE / "assembly.step")
        self.assertEqual(len(bodies), 4)
        for i, path in enumerate(sorted(SAMPLE.glob("0*.step"))):
            single, = solids(path)
            record = state["accepted"][i]
            for shape in [single, bodies[i]]:
                box = Bnd_Box()
                BRepBndLib.AddOptimal_s(shape, box, False, False)
                self.assertEqual(tuple(round(v, 6) for v in box.Get()), expected[i])
                self.assertAlmostEqual(measure(shape), record["volume_mm3"], places=5)
            for j in range(i):
                fused = BRepAlgoAPI_Fuse(bodies[j], single).Shape()
                self.assertAlmostEqual(measure(fused), measure(bodies[j]) + measure(single), places=5)
                contact = (measure(bodies[j], True) + measure(single, True) - measure(fused, True)) / 2
                self.assertAlmostEqual(contact, record["contact_area_mm2"]["base"] if j == 0 else 0, places=5)
        for i, point, status in [(1, (50, 40, 64.9), TopAbs_OUT), (1, (50, 40, 60.1), TopAbs_IN),
                                 (2, (102, 40, 30), TopAbs_OUT), (3, (50, -5.9, 30), TopAbs_OUT),
                                 (3, (50, -0.1, 30), TopAbs_IN)]:
            self.assertEqual(BRepClass3d_SolidClassifier(bodies[i], gp_Pnt(*point), 1e-7).State(), status)


if __name__ == "__main__":
    unittest.main()
