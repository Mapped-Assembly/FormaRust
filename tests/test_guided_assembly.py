"""Check actual per-task calls across a process boundary, with a local LLM or CI responses."""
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
BRIEF = (ROOT / "evidence/guided-assembly/brief.txt").read_text().strip()
PARTS = {"base": ("steel", 100, 80, 8), "spacer": ("aluminum", 60, 40, 12), "cap": ("brass", 50, 30, 4)}


def fixture(task: str) -> dict[str, Any]:
    """Supply the same public contract in deterministic CI, never in local inference mode."""
    if task == "select_domains":
        return {"scope": {"physical_structure": True, "mechanical_motion": False,
                          "wiring": False, "electrical_control": False, "fluid_network": False,
                          "biological_experiment": False, "chemical": False, "human": False,
                          "process": False, "thermal": False, "space": False},
                "reasons": [{"domain": "mechanical", "reason": "Assembly"}]}
    if task == "context/mechanical":
        return {"context": {"scope": "mechanical assembly", "geometric_requirements": ["three parts"],
                            "loads": ["unknown"], "manufacturing_constraints": ["unknown"]}}
    material, width, height, thickness = PARTS[task.split("/")[1]]
    return {"material": material, "dimensions_mm": {"width": width, "height": height, "thickness": thickness}}


class AssemblyTest(unittest.TestCase):
    """Hold Rust accountable for every outbound request, including unsuccessful ones."""

    def test_isolated_retry(self) -> None:
        """Corrupt the middle component once, restart Rust and audit the completed assembly."""
        port = os.environ.get("FORMA_TEST_LLAMA_PORT")
        model = os.environ.get("FORMA_TEST_MODEL", "qwen-local" if port else "fixture")
        calls: list[dict[str, Any]] = []
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        path = Path(tmp.name) / "journal.json"

        def read() -> dict[str, Any]:
            """Read the last committed turn."""
            return json.loads(path.read_bytes())

        class Handler(BaseHTTPRequestHandler):
            """Loopback-only transport probe and single-fault injector."""

            def do_POST(self) -> None:
                """Preserve the live model answer in the trace before changing one value."""
                request = self.rfile.read(int(self.headers["Content-Length"]))
                turn = read()
                action = turn["next_action"]
                attempt = turn["continuation"]["state"]["attempts"][-1]
                task = action["task_id"]
                prompt = json.loads(json.loads(request)["messages"][-1]["content"])
                event = {"task": task, "action_id": action["action_id"], "submission": attempt["submission_id"],
                         "feedback": prompt["findings"], "remaining": turn["remaining_attempts"]}
                calls.append(event)
                if port:
                    client = HTTPConnection("127.0.0.1", int(port), timeout=90)
                    try:
                        client.request("POST", self.path, request, {"Content-Type": "application/json"})
                        reply = json.loads(client.getresponse().read())
                    finally:
                        client.close()
                    message = reply["choices"][0]["message"]
                else:
                    message = {"content": json.dumps(fixture(task))}
                event["raw_content"] = message["content"]
                if task == "component/spacer" and sum(c["task"] == task for c in calls) == 1:
                    answer = json.loads(message["content"])
                    answer["dimensions_mm"]["thickness"] = 999
                    event["fault"] = "Injected 999 mm thickness"
                    message["content"] = json.dumps(answer)
                self.send_response(200)
                self.end_headers()
                self.wfile.write(json.dumps({"choices": [{"message": message}]}).encode())

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.addCleanup(server.server_close)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.shutdown)
        run = [str(BINARY), "guided", "run", str(path), str(server.server_port), model, "90"]
        subprocess.run([str(BINARY), "guided", "start", str(path), BRIEF, "2"],
                       check=True, stdout=subprocess.DEVNULL)
        subprocess.run([*run, "4"], check=True, stdout=subprocess.DEVNULL)
        before = read()
        self.assertEqual(before["next_action"]["task_id"], "component/spacer")
        self.assertEqual(before["remaining_attempts"], 1)
        self.assertIn("thickness", before["next_action"]["findings"][0])
        subprocess.run(run, check=True, stdout=subprocess.DEVNULL)
        after = read()
        self.assertEqual(after["status"], "completed")
        self.assertEqual(before["run_id"], after["run_id"])
        self.assertEqual(before["tasks"][:3], after["tasks"][:3])
        self.assertEqual(before["accepted"], after["accepted"][:3])
        self.assertEqual([c["task"] for c in calls], ["select_domains", "context/mechanical",
                         "component/base", "component/spacer", "component/spacer", "component/cap"])
        self.assertEqual(len({c["submission"] for c in calls}), 6)
        self.assertEqual(len({c["action_id"] for c in calls}), 5)
        self.assertEqual(calls[3]["action_id"], calls[4]["action_id"])
        self.assertEqual(calls[4]["feedback"], before["next_action"]["findings"])
        self.assertEqual(calls[5]["feedback"], [])
        self.assertEqual([c["remaining"] for c in calls], [1, 1, 1, 1, 0, 1])
        self.assertEqual(after["blocked"], [])
        artifact = after["result"]["artifact"]
        self.assertEqual([c["object_id"] for c in artifact["components"]], list(PARTS))
        self.assertEqual(len(artifact["parts"]), 3)
        for name, part in zip(PARTS, artifact["parts"]):
            expected = fixture("component/" + name)
            self.assertEqual(part["material"].lower(), expected["material"])
            self.assertEqual(part["dimensions_mm"], expected["dimensions_mm"])
        links = artifact["mechanical"]["spatial_relationships"]
        self.assertEqual([(r["source_ref_des"], r["target_ref_des"]) for r in links],
                         [("spacer", "base"), ("cap", "spacer")])
        subprocess.run(run, check=True, stdout=subprocess.DEVNULL)
        self.assertEqual(len(calls), 6)
        self.assertEqual(read(), after)
        if port and (directory := os.environ.get("FORMA_TEST_EVIDENCE")):
            out = Path(directory)
            out.mkdir(exist_ok=True, parents=True)
            for name, value in (("requests", calls), ("failed", before), ("restored", after)):
                (out / f"{name}.json").write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    unittest.main()
