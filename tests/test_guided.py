"""Kill the native runner during authoring, then exercise automatic retries over HTTP."""
from __future__ import annotations

import json
import os
import subprocess
import tempfile
import threading
import unittest
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(os.environ.get("FORMA_SERVICE_BIN", ROOT / "target/debug/forma-service"))
BRIEF = ("Mechanical design of a single passive steel mounting plate. Dimensions "
         "(width x height x thickness): 60 mm x 40 mm x 3 mm. Loads: unknown. "
         "Manufacturing constraints: unknown.")
DIMENSIONS = {"width": 60, "height": 40, "thickness": 3}


def fixture(kind: str) -> dict[str, Any]:
    """Deterministic answers for CI only. Live mode never calls this function."""
    if kind == "select_domains":
        return {"domain": "mechanical", "reason": "Single passive part"}
    if kind == "provide_context":
        return {"context": {"scope": "mounting plate", "geometric_requirements": ["60 mm"],
                            "loads": ["unknown"], "manufacturing_constraints": ["unknown"]}}
    return {"parts": [{"part_definition_id": "plate", "material": "steel", "dimensions_mm": DIMENSIONS}],
            "components": [{"object_id": "base", "ref_des": "P1", "part_definition_id": "plate"}]}


class GuidedTest(unittest.TestCase):
    """Use the real CLI and a loopback fault injector. Keep the workflow in Rust."""

    def test_resume(self) -> None:
        """Interrupt, lose availability, corrupt an answer and finally allow recovery."""
        port = os.environ.get("FORMA_TEST_LLAMA_PORT")
        model = os.environ.get("FORMA_TEST_MODEL", "qwen-local" if port else "fixture")
        calls: list[dict[str, Any]] = []
        reached, release = threading.Event(), threading.Event()
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        path = Path(tmp.name) / "turn.json"

        def read() -> dict[str, Any]:
            """Read the atomically committed checkpoint."""
            return json.loads(path.read_bytes())

        class Handler(BaseHTTPRequestHandler):
            """Observe requests, hold the first artifact reply and inject two faults."""

            def do_POST(self) -> None:
                """Forward to the actual model when explicitly configured on loopback."""
                data = self.rfile.read(int(self.headers["Content-Length"]))
                request = json.loads(data)
                turn = read()
                action = turn["next_action"]
                kind = action["kind"]
                attempt = turn["continuation"]["state"]["attempts"][-1]
                trace = {"kind": kind, "action_id": action["action_id"],
                         "submission_id": attempt["submission_id"], "status": turn["status"],
                         "findings": json.loads(request["messages"][-1]["content"])["findings"]}
                calls.append(trace)
                number = sum(c["kind"] == "author_artifact" for c in calls)
                if number == 2:
                    trace["fault"] = "injected HTTP 503 before inference"
                    self.send_error(503)
                    return
                if port:
                    client = HTTPConnection("127.0.0.1", int(port), timeout=90)
                    try:
                        client.request("POST", self.path, data, {"Content-Type": "application/json"})
                        reply = json.loads(client.getresponse().read())
                    finally:
                        client.close()
                    message = reply["choices"][0]["message"]
                else:
                    message = {"content": json.dumps(fixture(kind))}
                if number == 1:
                    trace["fault"] = "runner killed before reply delivery"
                    reached.set()
                    release.wait(100)
                    return
                if number == 3:
                    trace["fault"] = "injected broken reference"
                    answer = json.loads(message["content"])
                    answer["components"][0]["part_definition_id"] = "missing-part"
                    message["content"] = json.dumps(answer)
                self.send_response(200)
                self.end_headers()
                self.wfile.write(json.dumps({"choices": [{"message": message}]}).encode())

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.addCleanup(server.server_close)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.shutdown)
        start = [str(BINARY), "guided", "start-v1", str(path), BRIEF, "6"]
        run = [str(BINARY), "guided", "run", str(path), str(server.server_port), model, "90"]
        subprocess.run(start, check=True, stdout=subprocess.DEVNULL)
        with subprocess.Popen(run, stdout=subprocess.DEVNULL) as worker:
            try:
                self.assertTrue(reached.wait(150 if port else 10), calls)
                before = read()
            finally:
                worker.kill()
                worker.wait()
                release.set()

        subprocess.run(run, check=True, stdout=subprocess.DEVNULL, timeout=180 if port else 20)
        after = read()
        self.assertEqual([c["kind"] for c in calls],
                         ["select_domains", "provide_context"] + ["author_artifact"] * 4)
        self.assertTrue(all(c["status"] == "in_flight" for c in calls))
        self.assertEqual(len({c["submission_id"] for c in calls}), 6)
        self.assertEqual({c["action_id"] for c in calls[2:]}, {before["next_action"]["action_id"]})
        self.assertIn("part_definition_id", calls[-1]["findings"][-1])
        self.assertEqual(before["accepted"], after["accepted"][:2])
        self.assertEqual(before["run_id"], after["run_id"])
        self.assertEqual(after["status"], "completed")
        part = after["result"]["artifact"]["parts"][0]
        self.assertEqual(part["dimensions_mm"], DIMENSIONS)
        self.assertEqual(part["material"].lower(), "steel")
        subprocess.run(run, check=True, stdout=subprocess.DEVNULL)
        self.assertEqual(len(calls), 6)
        self.assertEqual(after, read())
        if port and (directory := os.environ.get("FORMA_TEST_EVIDENCE")):
            out = Path(directory)
            out.mkdir(exist_ok=True, parents=True)
            for name, value in (("requests", calls), ("before", before), ("after", after)):
                (out / f"{name}.json").write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    unittest.main()
